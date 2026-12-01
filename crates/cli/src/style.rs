//! Terminal styling: bold headings and colored statuses when `sai` writes to a
//! terminal. Piped output, `NO_COLOR` and `TERM=dumb` stay plain, so tests and
//! agents parsing `--json` or text keep seeing the same bytes.

use std::fmt::Display;
use std::io::IsTerminal;
use std::sync::OnceLock;

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let no_color = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
        let term_ok = std::env::var("TERM").map_or(true, |t| t != "dumb");
        no_color && term_ok && std::io::stdout().is_terminal()
    })
}

fn paint(code: &str, value: &dyn Display) -> String {
    if enabled() {
        format!("\x1b[{code}m{value}\x1b[0m")
    } else {
        value.to_string()
    }
}

pub fn bold(value: impl Display) -> String {
    paint("1", &value)
}

pub fn dim(value: impl Display) -> String {
    paint("2", &value)
}

pub fn green(value: impl Display) -> String {
    paint("32", &value)
}

pub fn yellow(value: impl Display) -> String {
    paint("33", &value)
}

pub fn red(value: impl Display) -> String {
    paint("31", &value)
}

pub fn cyan(value: impl Display) -> String {
    paint("36", &value)
}

/// `ok` for a healthy check, `FAIL` otherwise, colored when possible.
pub fn status(healthy: bool) -> String {
    if healthy { green("ok") } else { red("FAIL") }
}

/// A section heading: bold, never a different color, so it reads in any theme.
pub fn heading(value: impl Display) -> String {
    bold(value)
}

/// A command the reader can copy, colored like a link in a shell.
pub fn command(value: impl Display) -> String {
    cyan(value)
}
