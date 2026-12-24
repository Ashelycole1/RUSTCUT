//! # cm-core
//!
//! The RustCut project model. Time is exact ([`Rational`]), and every change
//! is an invertible [`Operation`], so agents get undo, replay and diffing for
//! free and can never corrupt a project.
#![forbid(unsafe_code)]

pub mod edit;
pub mod home;
pub mod model;
pub mod ops;
pub mod time;

pub use model::*;
pub use ops::{History, HistoryEntry, OpError, OpResult, Operation};
pub use time::Rational;

use std::path::Path;

/// Load a `*.rustcut.json` project.
pub fn load(path: &Path) -> Result<Project, String> {
    let s = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let p: Project = serde_json::from_str(&s)
        .map_err(|e| format!("{} is not a valid RustCut project: {e}", path.display()))?;
    if p.schema_version > SCHEMA_VERSION {
        return Err(format!(
            "project schema v{} is newer than this build (v{SCHEMA_VERSION}); update rustcut",
            p.schema_version
        ));
    }
    Ok(p)
}

/// The project file's bytes: compact JSON.
pub fn to_bytes(project: &Project) -> Result<Vec<u8>, String> {
    serde_json::to_vec(project).map_err(|e| e.to_string())
}

/// Save atomically (write temp file, then rename).
pub fn save(project: &Project, path: &Path) -> Result<(), String> {
    write_atomic(path, &to_bytes(project)?)
}

/// Replace `path` with `bytes` through a temp file next to it, so a reader or
/// a crash never sees half a file. On Windows a virus scanner or indexer can
/// hold either file for a moment; that is retried for about half a second.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    retry_busy(|| std::fs::write(&tmp, bytes))
        .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    retry_busy(|| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot replace {}: {e}", path.display())
    })
}

fn retry_busy(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for wait in [2, 5, 10, 20, 40, 80, 160, 200] {
        match f() {
            // Access denied, sharing violation, lock violation.
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(wait))
            }
            r => return r,
        }
    }
    f()
}

/// JSON Schema for the project file, for agents and editors.
pub fn project_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Project)).expect("schema serializes")
}

/// JSON Schema for operations.
pub fn operation_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Operation)).expect("schema serializes")
}
