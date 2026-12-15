//! # cm-core
//!
//! The Cinemind project model. Time is exact ([`Rational`]), and every change
//! is an invertible [`Operation`], so agents get undo, replay and diffing for
//! free and can never corrupt a project.
#![forbid(unsafe_code)]

pub mod edit;
pub mod model;
pub mod ops;
pub mod time;

pub use model::*;
pub use ops::{History, HistoryEntry, OpError, OpResult, Operation};
pub use time::Rational;

use std::path::Path;

/// Load a `*.cinemind.json` project.
pub fn load(path: &Path) -> Result<Project, String> {
    let s = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let p: Project = serde_json::from_str(&s)
        .map_err(|e| format!("{} is not a valid Cinemind project: {e}", path.display()))?;
    if p.schema_version > SCHEMA_VERSION {
        return Err(format!(
            "project schema v{} is newer than this build (v{SCHEMA_VERSION}); update cinemind",
            p.schema_version
        ));
    }
    Ok(p)
}

/// Save atomically (write temp file, then rename).
pub fn save(project: &Project, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

/// JSON Schema for the project file, for agents and editors.
pub fn project_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Project)).expect("schema serializes")
}

/// JSON Schema for operations.
pub fn operation_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Operation)).expect("schema serializes")
}
