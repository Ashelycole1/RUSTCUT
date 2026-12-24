//! Where RustCut keeps its files and reads its settings.
//!
//! The program was called Cinemind before version 1.1. Settings, projects and
//! environment variables under the old name keep working: the new name is
//! looked at first, then the old one. Nothing under the old name is changed or
//! deleted, except that a project already using a `.cinemind` work folder goes
//! on using it.

use std::path::{Path, PathBuf};

const NEW: &str = ".rustcut";
const OLD: &str = ".cinemind";

/// The setting `RUSTCUT_<name>`, or `CINEMIND_<name>`. Blank counts as unset.
pub fn var(name: &str) -> Option<String> {
    ["RUSTCUT_", "CINEMIND_"]
        .iter()
        .find_map(|p| std::env::var(format!("{p}{name}")).ok())
        .filter(|v| !v.trim().is_empty())
}

/// The person's home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Where to write `name` in `~/.rustcut`.
pub fn user_file(name: &str) -> Option<PathBuf> {
    home().map(|h| h.join(NEW).join(name))
}

/// Where to read `name`: `~/.rustcut`, or `~/.cinemind` when only that has it.
pub fn find_user_file(name: &str) -> Option<PathBuf> {
    home().map(|h| find_in(&h, name))
}

fn find_in(home: &Path, name: &str) -> PathBuf {
    let new = home.join(NEW).join(name);
    let old = home.join(OLD).join(name);
    if !new.exists() && old.exists() {
        old
    } else {
        new
    }
}

/// The name of a project's work folder (proxies, thumbnails, caches, chat).
pub fn work_name(project_dir: &Path) -> &'static str {
    if !project_dir.join(NEW).exists() && project_dir.join(OLD).is_dir() {
        OLD
    } else {
        NEW
    }
}

/// A project's work folder.
pub fn work_dir(project_dir: &Path) -> PathBuf {
    project_dir.join(work_name(project_dir))
}

/// Whether a path is named like a project file.
pub fn is_project(path: &Path) -> bool {
    let p = path.to_string_lossy();
    p.ends_with(".rustcut.json") || p.ends_with(".cinemind.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_under_the_old_name_are_still_found() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        assert_eq!(find_in(h, "config.json"), h.join(".rustcut/config.json"));
        std::fs::create_dir_all(h.join(OLD)).unwrap();
        std::fs::write(h.join(OLD).join("config.json"), "{}").unwrap();
        assert_eq!(find_in(h, "config.json"), h.join(".cinemind/config.json"));
        std::fs::create_dir_all(h.join(NEW)).unwrap();
        std::fs::write(h.join(NEW).join("config.json"), "{}").unwrap();
        assert_eq!(find_in(h, "config.json"), h.join(".rustcut/config.json"));
    }

    #[test]
    fn an_old_project_keeps_its_work_folder() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(work_name(t.path()), NEW);
        std::fs::create_dir(t.path().join(OLD)).unwrap();
        assert_eq!(work_name(t.path()), OLD);
        assert!(is_project(Path::new("a/b.cinemind.json")));
        assert!(is_project(Path::new("a/b.rustcut.json")));
        assert!(!is_project(Path::new("a/b.json")));
    }
}
