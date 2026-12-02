//! `sai learn pr <number>`: turn the review comments of a PR (`CodeRabbit` and
//! humans) into the cheapest durable lever that would have caught them.
//!
//! Nothing leaves the machine: `gh api` reads the PR with the token the user
//! already has, and the classification is keyword based, never a model call.

use crate::{CliError, CliResult};
use chrono::{SecondsFormat, Utc};
use clap::{Args, Subcommand};
use saispace_core::{Db, MemoryKind, SaveMemoryInput, default_db_path};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

#[derive(Subcommand)]
pub enum LearnCommand {
    #[command(about = "Read a PR's reviews and map each finding to a learning rung")]
    Pr(PrArgs),
}

#[derive(Args)]
pub struct PrArgs {
    /// Pull request number.
    pub number: u64,
    #[arg(long, help = "Show the report without writing drafts or events")]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
    #[arg(
        long,
        help = "Write rung 1/2 drafts and rung 4 memory commands under .agents/learn"
    )]
    pub save: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    Link = 1,
    Check = 2,
    Test = 3,
    Memory = 4,
}

impl Rung {
    fn label(self) -> &'static str {
        match self {
            Self::Link => "1 link",
            Self::Check => "2 check",
            Self::Test => "3 test",
            Self::Memory => "4 memory",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Finding {
    pub rung: &'static str,
    pub category: String,
    pub author: String,
    pub file: String,
    pub line: Option<u64>,
    pub excerpt: String,
}

#[derive(Debug, Deserialize)]
struct Comment {
    #[serde(default)]
    body: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    line: Option<u64>,
    #[serde(default)]
    user: User,
}

#[derive(Debug, Default, Deserialize)]
struct User {
    #[serde(default)]
    login: String,
}

pub fn run(command: &LearnCommand) -> CliResult<ExitCode> {
    match command {
        LearnCommand::Pr(args) => pr(args),
    }
}

fn pr(args: &PrArgs) -> CliResult<ExitCode> {
    let root = saispace_rules::find_root(&std::env::current_dir()?);
    let repo = repository(&root)?;
    let mut comments = fetch(
        &repo,
        &format!("repos/{repo}/pulls/{}/comments", args.number),
    )?;
    comments.extend(fetch(
        &repo,
        &format!("repos/{repo}/issues/{}/comments", args.number),
    )?);
    comments.extend(fetch(
        &repo,
        &format!("repos/{repo}/pulls/{}/reviews", args.number),
    )?);
    comments.retain(|comment| !comment.body.trim().is_empty());

    comments.retain(|comment| is_actionable(&comment.body));
    let findings: Vec<Finding> = comments.iter().map(classify).collect();
    let mut by_rung: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut categories: BTreeMap<String, usize> = BTreeMap::new();
    for finding in &findings {
        *by_rung.entry(finding.rung).or_default() += 1;
        *categories.entry(finding.category.clone()).or_default() += 1;
    }

    if args.json {
        crate::out!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "pr": args.number,
                "repo": repo,
                "comments": comments.len(),
                "by_rung": by_rung,
                "categories": categories,
                "findings": findings,
            }))?
        );
    } else {
        crate::out!(
            "PR #{} · {} review comment(s) · {} CodeRabbit",
            args.number,
            comments.len(),
            comments
                .iter()
                .filter(|comment| is_bot(&comment.user.login))
                .count()
        );
        for finding in &findings {
            let location = if finding.file.is_empty() {
                String::from("-")
            } else {
                format!("{}:{}", finding.file, finding.line.unwrap_or_default())
            };
            crate::out!(
                "  {}  {:<18} {:<28} {}",
                finding.rung,
                finding.category,
                location,
                crate::style::dim(&finding.excerpt)
            );
        }
    }

    if args.save && !args.dry_run {
        save(args, &root, &findings, &categories, args.json)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn repository(root: &Path) -> CliResult<String> {
    let output = Command::new("gh")
        .args(["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"])
        .current_dir(root)
        .output()
        .map_err(|err| {
            CliError::Usage(format!(
                "the gh CLI is required for `sai learn pr`: {err} (install it and run `gh auth login`)"
            ))
        })?;
    if !output.status.success() {
        return Err(CliError::Usage(format!(
            "gh is not authenticated: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn fetch(repo: &str, endpoint: &str) -> CliResult<Vec<Comment>> {
    let output = Command::new("gh")
        .args(["api", "--paginate", endpoint])
        .output()
        .map_err(|err| CliError::Usage(format!("cannot run gh: {err}")))?;
    if !output.status.success() {
        return Err(CliError::Usage(format!(
            "gh api {endpoint} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let _ = repo;
    parse_pages(&text).map_err(CliError::Usage)
}

/// `gh api --paginate` concatenates one JSON array per page, separated by
/// newlines. A streaming deserializer reads every page instead of guessing at
/// the separators.
fn parse_pages(text: &str) -> Result<Vec<Comment>, String> {
    let mut comments = Vec::new();
    let stream = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    for value in stream {
        let value = value.map_err(|err| format!("gh returned invalid JSON: {err}"))?;
        match value {
            Value::Array(items) => {
                for item in items {
                    if let Ok(comment) = serde_json::from_value::<Comment>(item) {
                        comments.push(comment);
                    }
                }
            }
            other => {
                if let Ok(comment) = serde_json::from_value::<Comment>(other) {
                    comments.push(comment);
                }
            }
        }
    }
    Ok(comments)
}

fn classify(comment: &Comment) -> Finding {
    let body = comment.body.trim();
    let haystack = format!(
        "{} {}",
        body.to_lowercase(),
        comment.path.as_deref().unwrap_or_default().to_lowercase()
    );
    let (rung, category) = if contains_any(
        &haystack,
        &[
            "version",
            "package.json",
            "cargo.toml",
            "tauri.conf",
            "readme",
            "docs/",
            "documentation",
            "out of sync",
            "changelog",
            "drift",
        ],
    ) {
        (Rung::Link, "docs-or-version-parity")
    } else if contains_any(
        &haystack,
        &[
            "unwrap",
            "expect(",
            "console.log",
            "dbg!",
            "clippy",
            "lint",
            "style",
            "naming",
            "convention",
            "any",
            "raw color",
            "regex",
            "duplicate",
        ],
    ) {
        (Rung::Check, "code-pattern")
    } else if contains_any(
        &haystack,
        &[
            "test",
            "edge case",
            "regression",
            "panic",
            "null",
            "off-by-one",
            "race",
            "bug",
            "fails when",
            "coverage",
        ],
    ) {
        (Rung::Test, "logic-edge-case")
    } else {
        (Rung::Memory, "architecture-convention")
    };
    Finding {
        rung: rung.label(),
        category: category.to_string(),
        author: if comment.user.login.is_empty() {
            "unknown".to_string()
        } else {
            comment.user.login.clone()
        },
        file: comment.path.clone().unwrap_or_default(),
        line: comment.line,
        excerpt: excerpt(body),
    }
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

/// Approval-only bodies and bot summaries are not findings: saving them would
/// turn "LGTM" into an architecture convention.
fn is_actionable(body: &str) -> bool {
    const APPROVAL: [&str; 8] = [
        "lgtm",
        "looks good",
        "approved",
        "approve",
        "ship it",
        "thanks",
        "thank you",
        "+1",
    ];
    let text = strip_html_comments(body).trim().to_lowercase();
    if text.is_empty() {
        return false;
    }
    !APPROVAL.iter().any(|word| {
        if text == *word {
            return true;
        }
        let Some(rest) = text.strip_prefix(word) else {
            return false;
        };
        if !rest.starts_with(['!', '.', ',', ' ', ':']) {
            return false;
        }
        // An approval prefix with a short tail ("thanks for the update")
        // is still approval; a whole sentence after it is a finding.
        rest.trim_matches(['!', '.', ',', ' ', ':'])
            .split_whitespace()
            .count()
            <= 3
    })
}

fn strip_html_comments(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn is_bot(login: &str) -> bool {
    login.contains("coderabbit") || login.ends_with("[bot]")
}

fn excerpt(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("<!--") && !line.starts_with('#'))
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect()
}

fn save(
    args: &PrArgs,
    root: &Path,
    findings: &[Finding],
    categories: &BTreeMap<String, usize>,
    quiet: bool,
) -> CliResult<()> {
    let dir = root.join(format!(".agents/learn/pr-{}", args.number));
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("report.json"),
        serde_json::to_string_pretty(findings)?,
    )?;
    for (index, finding) in findings.iter().enumerate() {
        match finding.rung {
            rung if rung.starts_with('1') || rung.starts_with('2') => {
                let slug = format!("pr{}-{}-{index}", args.number, finding.category);
                let path = dir.join(format!("{slug}.toml"));
                let scaffold = if rung.starts_with('1') {
                    format!(
                        "# draft from PR #{n}: link two files that drift\nid = \"{slug}\"\nkind = \"value\"\nsource = \"TODO::path\"\ntarget = \"TODO::path\"\ndescription = \"{excerpt}\"\n",
                        n = args.number,
                        excerpt = finding.excerpt.replace('"', "'")
                    )
                } else {
                    format!(
                        "# draft from PR #{n}: describe the repeated pattern\nid = \"{slug}\"\ndescription = \"{excerpt}\"\nseverity = \"warn\"\nfiles = [\"**/*\"]\n\n[check]\nkind = \"forbid\"\npattern = 'TODO'\n",
                        n = args.number,
                        excerpt = finding.excerpt.replace('"', "'")
                    )
                };
                fs::write(&path, scaffold)?;
            }
            _ => {}
        }
    }
    let promoted = findings
        .iter()
        .filter(|finding| !finding.rung.starts_with('4'))
        .count();
    let event = serde_json::json!({
        "ts": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        "event": "pr_review",
        "pr": args.number,
        "findings": findings.len(),
        "promoted": promoted,
        "categories": categories.keys().collect::<Vec<_>>(),
    });
    if let Ok(db_path) = saispace_core::default_db_path() {
        let log = saispace_core::kpi_events_path_for(&db_path);
        if let Some(parent) = log.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut line) = fs::OpenOptions::new().create(true).append(true).open(&log) {
            use std::io::Write as _;
            let _ = writeln!(line, "{event}");
        }
    }
    let memories = persist_memories(args.number, findings)?;
    if quiet {
        return Ok(());
    }
    crate::out!(
        "saved {} draft(s) in {} · {} memory(ies) · {} promoted · event recorded for `sai kpi`",
        promoted,
        dir.strip_prefix(root).unwrap_or(&dir).display(),
        memories,
        promoted
    );
    Ok(())
}

/// A stable topic per finding, so two unrelated conventions in the same
/// category do not overwrite each other.
fn topic_key(finding: &Finding) -> String {
    let mut slug = format!(
        "{}-{}",
        finding
            .file
            .trim_start_matches('/')
            .replace(['/', '.'], "-"),
        finding.line.unwrap_or(0)
    );
    if finding.file.is_empty() {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in finding.excerpt.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        slug = format!("{hash:08x}");
    }
    format!("review/{}/{}", finding.category, slug.trim_matches('-'))
}

/// Rung 4 findings are conventions no link, check or test can hold: they are
/// saved as active memories with a stable topic so a later PR updates the note
/// instead of piling duplicates.
fn persist_memories(number: u64, findings: &[Finding]) -> CliResult<usize> {
    let selected: Vec<&Finding> = findings
        .iter()
        .filter(|finding| finding.rung.starts_with('4'))
        .collect();
    if selected.is_empty() {
        return Ok(0);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let db = Db::open(&default_db_path()?).await?;
        let Some(project) = crate::memory::current_project(&db, true).await? else {
            return Ok(0);
        };
        let mut saved = 0;
        for finding in selected {
            let location = if finding.file.is_empty() {
                "a review comment".to_string()
            } else {
                format!("{}:{}", finding.file, finding.line.unwrap_or_default())
            };
            db.save_memory(SaveMemoryInput {
                project_id: Some(project.id),
                project_name: Some(project.name.clone()),
                kind: MemoryKind::Pattern,
                title: format!("PR #{number} review: {}", finding.category),
                content: format!(
                    "{}\n\nFrom the review of PR #{number} by {} at {location}.",
                    finding.excerpt, finding.author
                ),
                topic_key: Some(topic_key(finding)),
            })
            .await?;
            saved += 1;
        }
        Ok(saved)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(body: &str, path: &str) -> Comment {
        Comment {
            body: body.to_string(),
            path: Some(path.to_string()),
            line: Some(10),
            user: User {
                login: "coderabbitai[bot]".to_string(),
            },
        }
    }

    #[test]
    fn classifies_on_the_lowest_rung() {
        let link = classify(&comment("README still says version 0.1.11", "README.md"));
        assert_eq!(link.rung, "1 link");
        let check = classify(&comment(
            "Please avoid unwrap() here",
            "crates/core/src/x.rs",
        ));
        assert_eq!(check.rung, "2 check");
        let test = classify(&comment("This fails when the value is null", "src/x.rs"));
        assert_eq!(test.rung, "3 test");
        let memory = classify(&comment(
            "This module should own the retry policy",
            "src/x.rs",
        ));
        assert_eq!(memory.rung, "4 memory");
    }

    #[test]
    fn parses_every_paginated_page() {
        let text = "[{\"body\":\"avoid unwrap()\",\"path\":\"a.rs\"}]\n[{\"body\":\"add a test\",\"path\":\"b.rs\"}]";
        let comments = parse_pages(text).expect("pages");
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[1].body, "add a test");
    }

    #[test]
    fn approval_bodies_are_not_findings() {
        assert!(!is_actionable("LGTM!"));
        assert!(!is_actionable("Looks good to me"));
        assert!(!is_actionable("<!-- coderabbit-ai-generated:v1 -->"));
        assert!(is_actionable("This panics on an empty list"));
        assert!(is_actionable("<!-- note -->\nThis panics on an empty list"));
        assert!(is_actionable(
            "Thanks for the update. This panics on an empty list."
        ));
        assert!(!is_actionable("Thanks for the update."));
    }

    #[test]
    fn excerpt_skips_html_and_headings() {
        let body = "<!-- review -->\n## Summary\nUse a link for the version.";
        assert!(!excerpt(body).contains("Summary"));
    }
}
