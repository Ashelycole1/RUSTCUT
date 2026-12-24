//! Edits return before the file is written, and still always reach it.
use cm_director::{call, Shared, Studio};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn open(dir: &Path, name: &str) -> (Shared, PathBuf) {
    let st = Studio::new(dir.to_path_buf());
    create(&st, dir, name);
    let f = st.with(|w| Ok(w.file.clone())).unwrap();
    (st, f)
}
fn create(st: &Studio, dir: &Path, name: &str) {
    run(
        st,
        "project_create",
        json!({"name": name, "dir": dir.join(name)}),
    );
}
fn run(st: &Studio, tool: &str, args: Value) -> cm_director::Out {
    call(st, tool, &args, "test").unwrap()
}
fn marker(st: &Studio, label: &str) {
    run(
        st,
        "timeline_add_marker",
        json!({"time": 1, "label": label}),
    );
}
fn labels(f: &Path) -> Vec<String> {
    let p = cm_core::load(f).unwrap();
    p.markers.into_iter().map(|m| m.label).collect()
}

#[test]
fn a_burst_of_edits_lands_on_disk_soon_without_a_flush() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path(), "a");
    for i in 0..20 {
        marker(&st, &i.to_string());
    }
    let end = Instant::now() + Duration::from_secs(5);
    while labels(&f).len() < 20 {
        assert!(Instant::now() < end, "only {:?} on disk", labels(&f));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn flush_switch_and_drop_each_save_what_is_pending() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path(), "a");
    marker(&st, "flush");
    st.flush().unwrap();
    assert_eq!(labels(&f), ["flush"]);

    marker(&st, "switch");
    create(&st, dir.path(), "b");
    assert_eq!(labels(&f), ["flush", "switch"]);

    // Opening the file that is already open reads the edit just made.
    run(&st, "project_open", json!({"path": f}));
    marker(&st, "reopen");
    run(&st, "project_open", json!({"path": f}));
    assert_eq!(st.with(|w| Ok(w.project.markers.len())).unwrap(), 3);

    marker(&st, "drop");
    drop(st);
    assert_eq!(labels(&f).len(), 4);
}

#[test]
fn undo_and_versions_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path(), "a");
    marker(&st, "one");
    run(&st, "project_save_version", json!({"label": "v"}));
    assert_eq!(labels(&f), ["one"], "saving a version flushes");
    run(&st, "project_undo", json!({}));
    st.flush().unwrap();
    assert!(labels(&f).is_empty());
}

#[test]
fn a_failed_save_is_reported_and_retried() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path(), "a");
    let rx = st.bus.subscribe();
    // A folder where the temp file goes makes every write fail.
    let block = f.with_extension("json.tmp");
    std::fs::create_dir(&block).unwrap();
    marker(&st, "kept");
    assert!(st.flush().is_err());
    let r = run(&st, "project_history", json!({}));
    assert!(r.summary.contains("saving fails"), "{}", r.summary);
    assert!(rx.try_iter().any(|e| e.contains("save_failed")));

    std::fs::remove_dir(&block).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while labels(&f) != ["kept"] || st.save_error().is_some() {
        assert!(Instant::now() < end, "never retried");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_cached_hash_follows_every_kind_of_change() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = open(dir.path(), "a");
    let check = || {
        st.with(|w| {
            let fresh = cm_core::Project::clone(&w.project).content_hash();
            assert_eq!(w.project.content_hash(), fresh);
            Ok(fresh)
        })
        .unwrap()
    };
    let h0 = check();
    marker(&st, "x");
    let h1 = check();
    run(&st, "project_undo", json!({}));
    assert_eq!(check(), h0);
    run(&st, "project_redo", json!({}));
    assert_eq!(check(), h1);
    st.apply_untracked(cm_core::Operation::SetName { name: "n".into() })
        .unwrap();
    assert_ne!(check(), h1);
}
