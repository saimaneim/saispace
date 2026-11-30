//! `sai tui`: launches the terminal browser on the default database.

use crate::{CliError, CliResult};
use saispace_core::default_db_path;
use saispace_tui::app::Lang;

/// Options of `sai tui`.
#[derive(Debug, clap::Args)]
pub struct TuiArgs {
    #[arg(
        long,
        value_name = "en|es",
        help = "Interface language (English by default; SAISPACE_LANG also works)"
    )]
    lang: Option<String>,
}

impl TuiArgs {
    fn language(&self) -> CliResult<Lang> {
        let raw = self
            .lang
            .clone()
            .or_else(|| std::env::var("SAISPACE_LANG").ok());
        match raw.as_deref() {
            None => Ok(Lang::En),
            Some(value) => Lang::parse(value).ok_or_else(|| {
                CliError::Usage(format!("unknown language {value:?}; use en or es"))
            }),
        }
    }
}

/// # Errors
///
/// Returns an error if the language is unknown, the database cannot be read
/// or the terminal fails.
pub fn run(args: &TuiArgs) -> CliResult<()> {
    let lang = args.language()?;
    saispace_tui::run_with_lang(
        saispace_tui::DoctorTarget {
            db_path: default_db_path()?,
            version: crate::VERSION.to_string(),
            cwd: std::env::current_dir()?,
            home: std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(std::path::PathBuf::from),
        },
        lang,
    )?;
    Ok(())
}
