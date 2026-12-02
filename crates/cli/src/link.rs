use crate::CliResult;
use clap::Subcommand;
use saispace_rules::{LinkFinding, evaluate, find_root, fix, load_links};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Subcommand)]
pub enum LinkCommand {
    #[command(about = "List the links in .agents/links")]
    List {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Check value and set links (read-only)")]
    Check {
        #[arg(long)]
        json: bool,
        #[arg(help = "Fail on warnings too")]
        #[arg(long)]
        strict: bool,
    },
    #[command(about = "Rewrite every autofix target deterministically")]
    Sync,
}

fn root() -> CliResult<PathBuf> {
    Ok(find_root(&std::env::current_dir()?))
}

pub fn run(cmd: &LinkCommand) -> CliResult<ExitCode> {
    let root = root()?;
    let links = load_links(&root)?;
    match cmd {
        LinkCommand::List { json } => {
            if *json {
                let listed: Vec<serde_json::Value> = links
                    .iter()
                    .map(|link| {
                        serde_json::json!({
                            "id": link.id,
                            "kind": link.kind,
                            "source": link.source,
                            "target": link.target,
                            "autofix": link.autofix,
                            "description": link.description,
                        })
                    })
                    .collect();
                crate::out!("{}", serde_json::to_string_pretty(&listed)?);
            } else if links.is_empty() {
                crate::out!("no links in {}", saispace_rules::links_dir(&root).display());
            } else {
                for link in &links {
                    let autofix = if link.autofix { " · autofix" } else { "" };
                    crate::out!(
                        "{:<28} {:<5} {} -> {}{autofix}",
                        link.id,
                        link.kind,
                        link.source,
                        link.target
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        LinkCommand::Check { json, strict } => {
            let findings = evaluate(&root, &links);
            if *json {
                crate::out!("{}", serde_json::to_string_pretty(&findings)?);
            } else {
                print_findings(&findings);
            }
            if !*json && findings.is_empty() {
                crate::out!(
                    "{}: {} links in step",
                    crate::style::green("ok"),
                    links.len()
                );
            }
            let failed = findings.iter().any(|finding| {
                finding.severity == "error" || (*strict && finding.severity == "warn")
            });
            Ok(if failed {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
        LinkCommand::Sync => {
            let fixed = fix(&root, &links)?;
            for id in &fixed {
                crate::out!("updated {id}");
            }
            if fixed.is_empty() {
                crate::out!("nothing to sync");
            }
            let findings = evaluate(&root, &links);
            print_findings(&findings);
            Ok(if findings.iter().any(|f| f.severity == "error") {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
    }
}

/// Shared renderer for `sai link` and `sai check`.
pub fn print_findings(findings: &[LinkFinding]) {
    for finding in findings {
        let severity = if finding.severity == "error" {
            crate::style::red("error")
        } else {
            crate::style::yellow("warn")
        };
        crate::out!(
            "{}:{}  {}  [link:{}] {}",
            crate::style::dim(&finding.path),
            finding.line,
            severity,
            finding.link,
            finding.message
        );
    }
}

/// Fail when a link reports an error, used by `sai check` and hooks.
pub fn failed(findings: &[LinkFinding], strict: bool) -> bool {
    findings
        .iter()
        .any(|finding| finding.severity == "error" || (strict && finding.severity == "warn"))
}
