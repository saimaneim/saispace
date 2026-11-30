//! Linux launchers match a window to the `.desktop` file named after its app
//! id, which for this app is the binary name (`WM_CLASS` on X11 too). The
//! installer only drops a bare binary, so the app registers its own entry and
//! icon. Entries are only ever written, never removed: a launcher pinned to
//! the taskbar points at the file name and turns blank if it disappears.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const ICON_PNG: &[u8] = include_bytes!("../icons/icon.png");

/// `$XDG_DATA_HOME`, or `~/.local/share` when it is unset, empty or relative
/// (the XDG spec says to ignore those).
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .map(|home| home.join(".local/share"))
        })
}

/// `path` as one `Exec` argument: quoted, with the characters the Desktop
/// Entry spec reserves escaped.
fn exec_argument(path: &Path) -> String {
    let mut quoted = String::from("\"");
    for c in path.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

pub fn ensure_installed() -> io::Result<()> {
    let Some(data_dir) = data_home() else {
        return Ok(());
    };
    let exe = std::env::current_exe()?;
    // An AppImage runs from a temporary mount; the launcher must start the
    // AppImage file itself.
    let launch = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| exe.clone());
    let exe_name = exe
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("saispace");

    let icon_path = data_dir
        .join("icons/hicolor/512x512/apps")
        .join(format!("{exe_name}.png"));
    write_if_changed(&icon_path, ICON_PNG)?;

    let applications = data_dir.join("applications");
    let entry = format!(
        "[Desktop Entry]\nName=saispace\nComment=Memoria y contexto para agentes\nExec={exe}\nIcon={icon}\nType=Application\nCategories=Development;\nStartupWMClass={exe_name}\n",
        exe = exec_argument(&launch),
        icon = icon_path.display(),
    );
    write_if_changed(
        &applications.join(format!("{exe_name}.desktop")),
        entry.as_bytes(),
    )
}

fn write_if_changed(path: &Path, contents: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|current| current == contents) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use super::exec_argument;
    use std::path::Path;

    #[test]
    fn exec_argument_survives_spaces_and_reserved_characters() {
        assert_eq!(
            exec_argument(Path::new("/home/ana/My Apps/100%/sai$")),
            r#""/home/ana/My Apps/100%%/sai\\$""#
        );
    }
}
