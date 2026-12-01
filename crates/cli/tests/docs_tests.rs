//! The docs must keep up with the CLI: every command and every agent that
//! `sai` knows is named in `README.md` or `docs/`, so a new one cannot ship
//! undocumented.

use std::path::Path;
use std::process::Command;

fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_sai"))
        .args(args)
        .arg("--help")
        .output()
        .expect("run sai --help");
    assert!(out.status.success(), "sai {args:?} --help failed");
    String::from_utf8(out.stdout).expect("utf8 help")
}

/// Names under the `Commands:` heading of a clap help text.
fn subcommands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_string)
        .collect()
}

/// `README.md` plus every Markdown file under `docs/`, in one string.
fn readme() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut text = std::fs::read_to_string(root.join("README.md")).expect("read README.md");
    let docs = root.join("docs");
    let mut entries: Vec<_> = std::fs::read_dir(&docs)
        .expect("read docs/")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    entries.sort();
    for path in entries {
        let body = std::fs::read_to_string(&path).expect("read doc");
        text.push('\n');
        text.push_str(&body);
    }
    text
}

#[test]
fn readme_names_every_command() {
    let readme = readme();
    let missing: Vec<String> = subcommands(&help(&[]))
        .into_iter()
        .filter(|name| !readme.contains(&format!("sai {name}")))
        .collect();
    assert!(
        missing.is_empty(),
        "README.md or docs/ does not mention these commands, add them (e.g. to docs/cli.md): {missing:?}"
    );
}

#[test]
fn readme_names_every_agent_of_sai_setup() {
    let readme = readme();
    let missing: Vec<String> = subcommands(&help(&["setup"]))
        .into_iter()
        .filter(|name| !readme.contains(name.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "README.md or docs/ does not mention these `sai setup` targets: {missing:?}"
    );
}

#[test]
fn readme_names_every_import_source() {
    let readme = readme();
    let missing: Vec<String> = subcommands(&help(&["import"]))
        .into_iter()
        .filter(|name| !readme.contains(&format!("sai import {name}")))
        .collect();
    assert!(
        missing.is_empty(),
        "README.md does not mention: {missing:?}"
    );
}
