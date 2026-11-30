//! Linux launchers match a window to its `.desktop` file by app id (Wayland,
//! the bundle identifier) or `WM_CLASS` (X11, the binary name). The installer
//! only drops a bare binary, so the app registers its own entry and icon.

use std::fs;
use std::io;
use std::path::Path;

const ICON_PNG: &[u8] = include_bytes!("../icons/icon.png");
const LEGACY_ENTRY: &str = "saispace.desktop";

pub fn ensure_installed(identifier: &str) -> io::Result<()> {
    let Some(data_dir) = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))
    else {
        return Ok(());
    };
    let exe = std::env::current_exe()?;
    let exe_name = exe
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("saispace");

    let icon_path = data_dir
        .join("icons/hicolor/512x512/apps")
        .join(format!("{identifier}.png"));
    write_if_changed(&icon_path, ICON_PNG)?;

    let applications = data_dir.join("applications");
    let entry = format!(
        "[Desktop Entry]\nName=saispace\nComment=Memoria y contexto para agentes\nExec={exe}\nIcon={icon}\nType=Application\nCategories=Development;\nStartupWMClass={exe_name}\n",
        exe = exe.display(),
        icon = icon_path.display(),
    );
    write_if_changed(
        &applications.join(format!("{identifier}.desktop")),
        entry.as_bytes(),
    )?;
    remove_legacy_entry(&applications.join(LEGACY_ENTRY), &exe)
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

fn remove_legacy_entry(path: &Path, exe: &Path) -> io::Result<()> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Ok(());
    };
    let launches_this_app = contents
        .lines()
        .any(|line| line.strip_prefix("Exec=") == Some(&exe.display().to_string()));
    if launches_this_app {
        fs::remove_file(path)?;
    }
    Ok(())
}
