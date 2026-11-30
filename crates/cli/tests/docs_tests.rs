//! The README must keep up with the CLI: every command and every agent that
//! `sai` knows is named in it, so a new one cannot ship undocumented.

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

fn readme() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    std::fs::read_to_string(path).expect("read README.md")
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
        "README.md does not mention these commands, add them (e.g. to the CLI section): {missing:?}"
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
        "README.md does not mention these `sai setup` targets, add them to the Quickstart: {missing:?}"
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
