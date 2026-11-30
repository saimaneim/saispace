//! `sai setup rules`: copies one rules file into every agent's own global
//! instructions file, inside a marked block. Each tool reads its native file
//! (no imports or symlinks it may not support) and text outside the block is
//! never touched.

use crate::setup_plan::{Action, Step, execute, print_dry_run};
use crate::{CliError, CliResult};
use std::fs;
use std::path::{Path, PathBuf};

const START: &str = "<!-- saispace:rules:start (edita el origen y ejecuta `sai setup rules`) -->";
const END: &str = "<!-- saispace:rules:end -->";
const WORKFLOW_START: &str = "<!-- saispace:workflow:start (lo gestiona `sai setup rules`) -->";
const WORKFLOW_END: &str = "<!-- saispace:workflow:end -->";
/// How agents use saispace (memory, lessons, `sai check`), shared by every tool.
pub const WORKFLOW: &str = include_str!("../../../integrations/agents/workflow.md");
const CURSOR_RULE: &str = ".cursor/rules/saispace.mdc";
/// Agents whose global file also gets the saispace workflow block.
const WORKFLOW_AGENTS: [&str; 2] = ["Codex", "Windsurf"];

/// An agent and where it keeps its global instructions.
pub struct Target {
    pub name: &'static str,
    /// The tool's config dir: only installed tools (dir exists) are written.
    pub dir: PathBuf,
    /// The instructions file, or `None` when the tool keeps rules in its own
    /// settings UI and they must be pasted by hand.
    pub file: Option<PathBuf>,
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Known agents, resolved against `home` (env overrides as each tool does).
#[must_use]
pub fn targets(home: &Path) -> Vec<Target> {
    let claude = env_dir("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
    let xdg = env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
    let codex = env_dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    let windsurf = home.join(".codeium/windsurf");
    let kiro = home.join(".kiro");
    vec![
        Target {
            name: "Claude Code",
            file: Some(claude.join("CLAUDE.md")),
            dir: claude,
        },
        Target {
            name: "OpenCode",
            file: Some(xdg.join("opencode/AGENTS.md")),
            dir: xdg.join("opencode"),
        },
        Target {
            name: "Codex",
            file: Some(codex.join("AGENTS.md")),
            dir: codex,
        },
        Target {
            name: "Gemini CLI y Antigravity",
            file: Some(home.join(".gemini/GEMINI.md")),
            dir: home.join(".gemini"),
        },
        Target {
            name: "Windsurf",
            file: Some(windsurf.join("memories/global_rules.md")),
            dir: windsurf,
        },
        Target {
            name: "Kiro",
            file: Some(kiro.join("steering/saispace-rules.md")),
            dir: kiro,
        },
        Target {
            name: "Cursor",
            file: None,
            dir: home.join(".cursor"),
        },
    ]
}

/// Default rules source: `$XDG_CONFIG_HOME/saispace/rules.md`.
#[must_use]
pub fn default_source(home: &Path) -> PathBuf {
    env_dir("XDG_CONFIG_HOME")
        .unwrap_or_else(|| home.join(".config"))
        .join("saispace/rules.md")
}

/// `text` with the managed block set to `rules` (or removed when `None`).
/// Text outside the block is kept byte for byte; only the blank lines that
/// separate it from the block are normalized.
#[must_use]
pub fn with_block(text: &str, rules: Option<&str>) -> String {
    with_marked_block(text, (START, END), rules)
}

/// `text` with the saispace workflow block set to `workflow` (or removed).
#[must_use]
pub fn with_workflow_block(text: &str, workflow: Option<&str>) -> String {
    with_marked_block(text, (WORKFLOW_START, WORKFLOW_END), workflow)
}

fn with_marked_block(text: &str, (start, end): (&str, &str), body: Option<&str>) -> String {
    let markers = match (text.find(start), text.find(end)) {
        (Some(a), Some(b)) if b > a => Some((a, b)),
        _ => None,
    };
    if let (Some((a, b)), Some(body)) = (markers, body) {
        let (before, after) = (&text[..a], &text[b + end.len()..]);
        return format!("{before}{start}\n{}\n{end}{after}", body.trim());
    }
    let outside = match markers {
        Some((a, b)) => {
            let before = text[..a].trim_end_matches('\n');
            let after = text[b + end.len()..].trim_start_matches('\n');
            match (before.is_empty(), after.is_empty()) {
                (true, _) => after.to_string(),
                (false, true) => format!("{before}\n"),
                (false, false) => format!("{before}\n\n{after}"),
            }
        }
        None => text.to_string(),
    };
    let outside = if outside.is_empty() || outside.ends_with('\n') {
        outside
    } else {
        format!("{outside}\n")
    };
    let Some(body) = body else {
        return outside;
    };
    let block = format!("{start}\n{}\n{end}\n", body.trim());
    if outside.trim().is_empty() {
        block
    } else {
        format!("{block}\n{outside}")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Written,
    Unchanged,
    Removed,
    Manual,
    NotInstalled,
    /// The target is the rules source itself: left untouched.
    IsSource,
    /// The path holds a file saispace did not write: left untouched.
    Foreign,
}

fn read_or_empty(path: &Path) -> CliResult<String> {
    match fs::read_to_string(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => Ok(other?),
    }
}

/// Backs `file` up once, only when `current` holds text of the user's.
fn backed_up(step: Step, file: &Path, current: &str) -> Step {
    let users_text = with_block(&with_workflow_block(current, None), None);
    if users_text.trim().is_empty() {
        step
    } else {
        step.with_backup_of(file)
    }
}

#[cfg(test)]
/// Writes (or with `rules = None` removes) the block in one target's file.
///
/// A symlink pointing at the rules source itself is replaced by a regular
/// file, so the tool never reads a file that contains its own block twice.
/// A target that is the source as a regular file is skipped.
///
/// # Errors
///
/// Returns an error if the file cannot be read or written.
pub fn apply(target: &Target, source: &Path, rules: Option<&str>) -> CliResult<Outcome> {
    let (outcome, steps) = plan(target, source, rules)?;
    execute(&steps)?;
    Ok(outcome)
}

/// The change [`apply`] makes, without touching the disk.
fn plan(target: &Target, source: &Path, rules: Option<&str>) -> CliResult<(Outcome, Vec<Step>)> {
    if !target.dir.is_dir() {
        return Ok((Outcome::NotInstalled, Vec::new()));
    }
    let Some(file) = &target.file else {
        return Ok((Outcome::Manual, Vec::new()));
    };
    let same_file = matches!(
        (fs::canonicalize(file), fs::canonicalize(source)),
        (Ok(a), Ok(b)) if a == b
    );
    let is_link = fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink());
    let points_at_source = same_file && is_link;
    if same_file && !is_link {
        return Ok((Outcome::IsSource, Vec::new()));
    }
    let current = if points_at_source {
        String::new()
    } else {
        read_or_empty(file)?
    };
    let next = with_block(&current, rules);
    if next == current && !points_at_source {
        let outcome = if rules.is_some() {
            Outcome::Unchanged
        } else {
            Outcome::NotInstalled
        };
        return Ok((outcome, Vec::new()));
    }
    let had_block = current.contains(START);
    let step = if next.is_empty() && rules.is_none() {
        Step::remove(file, "solo tenía el bloque de reglas de saispace")
    } else {
        let detail = match (rules.is_some(), had_block) {
            (true, true) => "actualiza el bloque de reglas de saispace",
            (true, false) => "añade el bloque de reglas de saispace",
            (false, _) => "quita el bloque de reglas de saispace",
        };
        Step::write(file, next, detail)
    };
    let is_write = matches!(step.action, Action::Write { .. });
    let step = match (points_at_source, is_write) {
        (true, true) => Step {
            detail: format!("{} (sustituye el enlace al origen)", step.detail),
            ..step.replacing_links()
        },
        (true, false) => Step {
            detail: "enlace al origen de las reglas".to_string(),
            ..step
        },
        (false, _) => backed_up(step, file, &current),
    };
    let outcome = if rules.is_some() {
        Outcome::Written
    } else {
        Outcome::Removed
    };
    Ok((outcome, vec![step]))
}

/// Adds (or with `workflow = None` removes) the workflow block in one
/// target's file, next to the rules block and the user's own text. A step
/// already planned for that file (the rules block) is extended, so both
/// blocks land in a single write.
fn plan_workflow(
    target: &Target,
    source: &Path,
    workflow: Option<&str>,
    steps: &mut Vec<Step>,
) -> CliResult<Outcome> {
    if !target.dir.is_dir() {
        return Ok(Outcome::NotInstalled);
    }
    let Some(file) = &target.file else {
        return Ok(Outcome::Manual);
    };
    let pending = steps.iter().position(|step| step.path == *file);
    let current = match pending.map(|i| &steps[i].action) {
        Some(Action::Write { content, .. }) => content.clone(),
        Some(_) => String::new(),
        None => {
            let links_to_source = fs::read_link(file).is_ok_and(|t| t == source);
            let same_file = matches!(
                (fs::canonicalize(file), fs::canonicalize(source)),
                (Ok(a), Ok(b)) if a == b
            );
            if links_to_source || same_file {
                return Ok(Outcome::IsSource);
            }
            read_or_empty(file)?
        }
    };
    let next = with_workflow_block(&current, workflow);
    if next == current {
        return Ok(if workflow.is_some() {
            Outcome::Unchanged
        } else {
            Outcome::NotInstalled
        });
    }
    let detail = match (workflow.is_some(), current.contains(WORKFLOW_START)) {
        (true, true) => "actualiza el flujo de saispace",
        (true, false) => "añade el flujo de saispace",
        (false, _) => "quita el flujo de saispace",
    };
    let removes = next.is_empty() && workflow.is_none();
    if let Some(i) = pending {
        let step = &mut steps[i];
        let follow_links = match step.action {
            Action::Write { follow_links, .. } => follow_links,
            _ => true,
        };
        step.action = if removes {
            Action::Remove
        } else {
            Action::Write {
                content: next,
                follow_links,
            }
        };
        step.detail = format!("{}; {detail}", step.detail);
    } else {
        let step = if removes {
            Step::remove(file, "solo tenía el flujo de saispace")
        } else {
            Step::write(file, next, detail)
        };
        steps.push(backed_up(step, file, &current));
    }
    Ok(if workflow.is_some() {
        Outcome::Written
    } else {
        Outcome::Removed
    })
}

/// The git repository that contains `dir`, if any.
#[must_use]
pub fn git_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
}

const CURSOR_HEADER: &str = "---\ndescription: Flujo de saispace (memoria, lecciones y sai check)\nalwaysApply: true\n---\n";

#[must_use]
pub fn cursor_rule(workflow: &str) -> String {
    format!(
        "{CURSOR_HEADER}\n{WORKFLOW_START}\n{}\n{WORKFLOW_END}\n",
        workflow.trim()
    )
}

/// The only entry name in `dir`, if it has exactly one.
fn only_entry(dir: &Path) -> Option<std::ffi::OsString> {
    let mut entries = fs::read_dir(dir).ok()?;
    let first = entries.next()?.ok()?.file_name();
    entries.next().is_none().then_some(first)
}

/// The topmost `.cursor` dir that removing the rule leaves empty.
fn emptied_cursor_dir(repo: &Path) -> Option<PathBuf> {
    let cursor = repo.join(".cursor");
    let rules = cursor.join("rules");
    if only_entry(&rules)? != "saispace.mdc" {
        return None;
    }
    Some(if only_entry(&cursor).is_some_and(|name| name == "rules") {
        cursor
    } else {
        rules
    })
}

/// Whether `file` or a directory between it and `repo` is a symlink, so
/// writing there could land outside the checkout.
fn links_out_of_repo(repo: &Path, file: &Path) -> bool {
    file.ancestors()
        .take_while(|path| *path != repo)
        .any(|path| fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()))
}

/// Writes (or with `workflow = None` removes) `.cursor/rules/saispace.mdc`
/// in `repo`. A file there that saispace did not write is left alone, and
/// text the user added around the block survives both install and removal.
fn plan_cursor(repo: &Path, workflow: Option<&str>) -> CliResult<(Outcome, Vec<Step>)> {
    let file = repo.join(CURSOR_RULE);
    if links_out_of_repo(repo, &file) {
        return Ok((Outcome::Foreign, Vec::new()));
    }
    let current = read_or_empty(&file)?;
    let ours = current.contains(WORKFLOW_START);
    if file.exists() && !ours {
        let outcome = if workflow.is_some() {
            Outcome::Foreign
        } else {
            Outcome::NotInstalled
        };
        return Ok((outcome, Vec::new()));
    }
    let Some(workflow) = workflow else {
        if !ours {
            return Ok((Outcome::NotInstalled, Vec::new()));
        }
        let remaining = with_workflow_block(&current, None);
        if remaining.trim() != CURSOR_HEADER.trim() {
            let step = Step::write(&file, remaining, "quita el flujo de saispace");
            return Ok((Outcome::Removed, vec![step]));
        }
        let mut steps = vec![Step::remove(&file, "solo tenía el flujo de saispace")];
        if let Some(dir) = emptied_cursor_dir(repo) {
            steps.push(Step::remove_dir(dir, "queda vacía"));
        }
        return Ok((Outcome::Removed, steps));
    };
    let (next, detail) = if ours {
        (
            with_workflow_block(&current, Some(workflow)),
            "actualiza el flujo de saispace",
        )
    } else {
        (cursor_rule(workflow), "añade el flujo de saispace")
    };
    if next == current {
        return Ok((Outcome::Unchanged, Vec::new()));
    }
    Ok((Outcome::Written, vec![Step::write(&file, next, detail)]))
}

/// # Errors
///
/// Returns an error if `HOME` is unset, `--from` is missing, or a write fails.
pub fn run(from: Option<&Path>, uninstall: bool, dry_run: bool) -> CliResult<()> {
    let home = env_dir("HOME").ok_or_else(|| CliError::Usage("HOME is not set".to_string()))?;
    let cwd = std::env::current_dir()?;
    run_in(&home, &cwd, from, uninstall, dry_run)
}

fn read_source(source: &Path, explicit: bool) -> CliResult<Option<String>> {
    let text = match fs::read_to_string(source) {
        Ok(text) => text,
        Err(err) if !explicit && err.kind() == std::io::ErrorKind::NotFound => {
            crate::out!(
                "Reglas: no existe {}; escribe ahí tus reglas o pasa --from <fichero>",
                source.display()
            );
            return Ok(None);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(CliError::Usage(format!(
                "no existe {}: escribe ahí tus reglas o pasa --from <fichero>",
                source.display()
            )));
        }
        Err(err) => {
            return Err(CliError::Usage(format!(
                "no se puede leer {}: {err}",
                source.display()
            )));
        }
    };
    let markers = [START, END, WORKFLOW_START, WORKFLOW_END];
    if markers.iter().any(|m| text.contains(m)) {
        return Err(CliError::Usage(
            "el origen contiene un bloque de saispace: usa un fichero propio".to_string(),
        ));
    }
    Ok(Some(text))
}

/// What `sai setup rules` does to one agent's global file.
struct AgentPlan {
    target: Target,
    /// `None` when the rules block is not synced (no rules source).
    rules: Option<Outcome>,
    /// `None` for agents that do not get the workflow block.
    workflow: Option<Outcome>,
    steps: Vec<Step>,
}

fn run_in(
    home: &Path,
    cwd: &Path,
    from: Option<&Path>,
    uninstall: bool,
    dry_run: bool,
) -> CliResult<()> {
    let source = from.map_or_else(|| default_source(home), Path::to_path_buf);
    let rules = if uninstall {
        None
    } else {
        read_source(&source, from.is_some())?
    };
    let sync_rules = uninstall || rules.is_some();
    let workflow = (!uninstall).then_some(WORKFLOW);
    for target in targets(home) {
        let (rules_outcome, mut steps) = if sync_rules {
            let (outcome, steps) = plan(&target, &source, rules.as_deref())?;
            (Some(outcome), steps)
        } else {
            (None, Vec::new())
        };
        let workflow_outcome = if WORKFLOW_AGENTS.contains(&target.name) {
            Some(plan_workflow(&target, &source, workflow, &mut steps)?)
        } else {
            None
        };
        let agent = AgentPlan {
            target,
            rules: rules_outcome,
            workflow: workflow_outcome,
            steps,
        };
        if dry_run {
            report_dry_run(&agent, &source, home, rules.is_some());
        } else {
            execute(&agent.steps)?;
            report(&agent, &source, rules.is_some());
        }
    }
    sync_cursor(home, cwd, workflow, dry_run)
}

fn report_dry_run(agent: &AgentPlan, source: &Path, home: &Path, has_rules: bool) {
    let name = agent.target.name;
    match agent.rules {
        Some(Outcome::Manual) if has_rules => crate::out!(
            "{name}: sin fichero global; habría que pegar {} en Settings > Rules",
            source.display()
        ),
        Some(Outcome::IsSource) => crate::out!("{name}: es el origen, se omite"),
        _ => {}
    }
    let changes = [&agent.rules, &agent.workflow].into_iter().any(|outcome| {
        matches!(
            outcome,
            Some(Outcome::Written | Outcome::Unchanged | Outcome::Removed)
        )
    });
    if changes {
        print_dry_run(name, &agent.steps, home);
    }
}

fn report(agent: &AgentPlan, source: &Path, has_rules: bool) {
    let name = agent.target.name;
    let label = agent
        .target
        .file
        .as_ref()
        .map_or_else(String::new, |f| f.display().to_string());
    match agent.rules {
        Some(Outcome::Written) => crate::out!("{name}: actualizado {label}"),
        Some(Outcome::Unchanged) => crate::out!("{name}: al día"),
        Some(Outcome::Removed) => crate::out!("{name}: bloque quitado de {label}"),
        Some(Outcome::Manual) if has_rules => crate::out!(
            "{name}: sin fichero global; pega {} en Settings > Rules",
            source.display()
        ),
        Some(Outcome::IsSource) => crate::out!("{name}: es el origen, se omite"),
        _ => {}
    }
    match agent.workflow {
        Some(Outcome::Written) => crate::out!("{name}: flujo de saispace en {label}"),
        Some(Outcome::Unchanged) => crate::out!("{name}: flujo al día"),
        Some(Outcome::Removed) => crate::out!("{name}: flujo quitado de {label}"),
        _ => {}
    }
}

fn sync_cursor(home: &Path, cwd: &Path, workflow: Option<&str>, dry_run: bool) -> CliResult<()> {
    let Some(repo) = git_root(cwd).filter(|repo| repo != home) else {
        if workflow.is_none() {
            crate::out!(
                "Cursor: ejecuta `sai setup rules --uninstall` en cada repositorio para quitar {CURSOR_RULE}"
            );
        } else if home.join(".cursor").is_dir() {
            crate::out!(
                "Cursor: ejecuta `sai setup rules` dentro de un repositorio git para crear {CURSOR_RULE}"
            );
        }
        return Ok(());
    };
    if workflow.is_some() && !home.join(".cursor").is_dir() && !repo.join(".cursor").is_dir() {
        return Ok(());
    }
    let label = repo.join(CURSOR_RULE).display().to_string();
    let (outcome, steps) = plan_cursor(&repo, workflow)?;
    if outcome == Outcome::Foreign {
        crate::out!("Cursor: {label} no es de saispace, se deja igual");
        return Ok(());
    }
    if dry_run {
        if matches!(
            outcome,
            Outcome::Written | Outcome::Unchanged | Outcome::Removed
        ) {
            print_dry_run("Cursor", &steps, home);
        }
        return Ok(());
    }
    execute(&steps)?;
    match outcome {
        Outcome::Written => crate::out!("Cursor: flujo de saispace en {label}"),
        Outcome::Unchanged => crate::out!("Cursor: flujo al día"),
        Outcome::Removed => crate::out!("Cursor: quitado {label}"),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_replaces_itself_and_keeps_user_text() {
        let first = with_block("Mis reglas propias\n", Some("- regla A"));
        assert!(first.starts_with(START), "{first}");
        assert!(first.ends_with("Mis reglas propias\n"), "{first}");
        let second = with_block(&first, Some("- regla B"));
        assert!(second.contains("- regla B") && !second.contains("- regla A"));
        assert_eq!(second.matches(START).count(), 1);
        assert_eq!(with_block(&second, Some("- regla B")), second, "idempotent");
        assert_eq!(with_block(&second, None), "Mis reglas propias\n");

        let indented = "    código sangrado\n";
        let synced = with_block(&with_block(indented, Some("- r")), Some("- r"));
        assert_eq!(
            with_block(&synced, None),
            indented,
            "outer text kept byte for byte"
        );
    }

    #[test]
    fn the_source_itself_is_never_rewritten() {
        let home = tempfile::tempdir().expect("tempdir");
        let source = home.path().join(".a/AGENTS.md");
        fs::create_dir_all(home.path().join(".a")).expect("dir");
        fs::write(&source, "- mis reglas\n").expect("source");
        let target = Target {
            name: "a",
            dir: home.path().join(".a"),
            file: Some(source.clone()),
        };
        assert_eq!(
            apply(&target, &source, Some("- mis reglas")).expect("apply"),
            Outcome::IsSource
        );
        assert_eq!(fs::read_to_string(&source).expect("read"), "- mis reglas\n");
    }

    #[test]
    fn apply_writes_installed_tools_only_and_unlinks_source_symlinks() {
        let home = tempfile::tempdir().expect("tempdir");
        let source = home.path().join("rules.md");
        fs::write(&source, "- corto").expect("source");
        let installed = Target {
            name: "a",
            dir: home.path().join(".a"),
            file: Some(home.path().join(".a/AGENTS.md")),
        };
        let absent = Target {
            name: "b",
            dir: home.path().join(".b"),
            file: Some(home.path().join(".b/AGENTS.md")),
        };
        fs::create_dir_all(&installed.dir).expect("dir");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&source, installed.file.as_ref().expect("file"))
            .expect("symlink");

        assert_eq!(
            apply(&installed, &source, Some("- corto")).expect("apply"),
            Outcome::Written
        );
        assert_eq!(
            apply(&absent, &source, Some("- corto")).expect("apply"),
            Outcome::NotInstalled
        );
        let file = installed.file.as_ref().expect("file");
        assert!(
            !fs::symlink_metadata(file)
                .expect("meta")
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(&source).expect("source"),
            "- corto",
            "source intact"
        );
        assert_eq!(
            apply(&installed, &source, Some("- corto")).expect("again"),
            Outcome::Unchanged
        );
        assert_eq!(
            apply(&installed, &source, None).expect("remove"),
            Outcome::Removed
        );
        assert!(!file.exists(), "a file that only held the block goes away");
    }

    #[cfg(unix)]
    #[test]
    fn cursor_rules_behind_a_symlink_are_left_alone() {
        let repo = tempfile::tempdir().expect("repo");
        let outside = tempfile::tempdir().expect("outside");
        fs::create_dir_all(repo.path().join(".cursor")).expect("dir");
        std::os::unix::fs::symlink(outside.path(), repo.path().join(".cursor/rules"))
            .expect("symlink");
        let (outcome, steps) = plan_cursor(repo.path(), Some("- flujo")).expect("plan");
        assert_eq!(outcome, Outcome::Foreign);
        assert!(steps.is_empty());
        assert!(!outside.path().join("saispace.mdc").exists());
    }
}
