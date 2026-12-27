//! Show an exported file in the system file manager (Explorer, Finder, ...),
//! so a person gets their video on the device instead of a browser tab.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Only finished exports are revealed: media and the credits sheet.
const ALLOWED: &[&str] = &[
    "mp4", "mov", "webm", "mkv", "gif", "m4a", "mp3", "wav", "md",
];

/// The file to reveal, if it exists and is an export-type file.
pub fn check(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED.contains(&ext.as_str()) {
        return Err(format!(
            "only exported files can be shown (.{}); got '{path}'",
            ALLOWED.join(", .")
        ));
    }
    if !p.is_file() {
        return Err(format!("no file at '{path}'"));
    }
    Ok(p)
}

/// Program and arguments that open the file manager with `p` selected.
pub fn command_for(os: &str, p: &Path) -> (String, Vec<String>) {
    match os {
        "windows" => (
            "explorer".into(),
            vec![format!(
                "/select,{}",
                p.display().to_string().replace('/', "\\")
            )],
        ),
        "macos" => ("open".into(), vec!["-R".into(), p.display().to_string()]),
        _ => (
            "xdg-open".into(),
            vec![p
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .display()
                .to_string()],
        ),
    }
}

/// Open the file manager on `path`. Does not wait (Explorer exits non-zero even on success).
pub fn reveal(path: &str) -> Result<PathBuf, String> {
    let p = check(path)?;
    let (prog, args) = command_for(std::env::consts::OS, &p);
    Command::new(&prog)
        .args(&args)
        .spawn()
        .map_err(|e| format!("could not start {prog}: {e}"))?;
    Ok(p)
}

/// Open a folder of RustCut's own in the file manager.
pub fn open_folder(dir: &Path) -> Result<(), String> {
    let prog = match std::env::consts::OS {
        "windows" => "explorer",
        "macos" => "open",
        _ => "xdg-open",
    };
    Command::new(prog)
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start {prog}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_selects_the_file_with_backslashes() {
        let (prog, args) = command_for("windows", Path::new("D:/rustcut/out.mp4"));
        assert_eq!(prog, "explorer");
        assert_eq!(args, vec!["/select,D:\\rustcut\\out.mp4".to_string()]);
    }

    #[test]
    fn macos_reveals_and_linux_opens_the_folder() {
        assert_eq!(
            command_for("macos", Path::new("/v/out.mp4")),
            ("open".into(), vec!["-R".into(), "/v/out.mp4".into()])
        );
        assert_eq!(
            command_for("linux", Path::new("/v/out.mp4")),
            ("xdg-open".into(), vec!["/v".into()])
        );
    }

    #[test]
    fn refuses_non_exports_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("tool.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert!(check(exe.to_str().unwrap()).is_err());
        let missing = dir.path().join("gone.mp4");
        assert!(check(missing.to_str().unwrap()).is_err());
        let ok = dir.path().join("Out.MP4");
        std::fs::write(&ok, b"x").unwrap();
        assert_eq!(check(ok.to_str().unwrap()).unwrap(), ok);
    }
}
