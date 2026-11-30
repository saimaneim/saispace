//! `sai tui`: launches the terminal browser on the default database.

use crate::CliResult;
use saispace_core::default_db_path;

/// # Errors
///
/// Returns an error if the database cannot be read or the terminal fails.
pub fn run() -> CliResult<()> {
    saispace_tui::run(saispace_tui::DoctorTarget {
        db_path: default_db_path()?,
        version: crate::VERSION.to_string(),
        cwd: std::env::current_dir()?,
        home: std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(std::path::PathBuf::from),
    })?;
    Ok(())
}
