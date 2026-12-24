//! `project_batch`: one round trip, one undo step, all or nothing.
use cm_director::{call, Out, Shared, Studio};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn run(st: &Studio, tool: &str, args: Value) -> Out {
    call(st, tool, &args, "test").unwrap_or_else(|e| panic!("{tool}: {e}"))
}
fn open(dir: &Path) -> (Shared, PathBuf) {
    let st = Studio::new(dir.to_path_buf());
    run(
        &st,
        "project_create",
        json!({"name": "b", "dir": dir.join("b")}),
    );
    let f = st.with(|w| Ok(w.file.clone())).unwrap();
    (st, f)
}
fn hash(st: &Studio) -> String {
    st.with(|w| Ok(w.project.content_hash())).unwrap()
}
fn undo_len(st: &Studio) -> usize {
    st.with(|w| Ok(w.history.undo.len())).unwrap()
}
fn color(start: f64) -> Value {
    json!({"tool": "timeline_add_color", "args": {"color": "#112233", "start": start, "duration": 1}})
}
fn mark(label: &str) -> Value {
    json!({"tool": "timeline_add_marker", "args": {"time": 1, "label": label}})
}

#[test]
fn an_assembly_in_one_call_is_one_undo_step_one_event_and_uses_earlier_results() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path());
    let empty = hash(&st);
    let rx = st.bus.subscribe();
    let o = run(
        &st,
        "project_batch",
        json!({"label": "rough cut", "calls": [
            color(0.0), color(1.0),
            {"tool": "timeline_update_clip", "args": {"clip_id": "$1.clip_id", "patch": {"opacity": 0.5}}},
            {"tool": "timeline_delete", "args": {"clip_ids": ["$0.clip_id"]}},
            {"tool": "timeline_add_text", "args": {"text": "Hi", "start": 0, "duration": 1}},
            {"tool": "project_inspect"}
        ]}),
    );
    let r = &o.data["results"];
    assert_eq!(r.as_array().unwrap().len(), 6);
    assert!(r[5]["data"]["tracks"].is_array(), "reads see the batch");
    let kept = r[1]["data"]["clip_id"].as_str().unwrap();
    st.with(|w| {
        assert_eq!(w.project.clip(kept).unwrap().opacity, 0.5);
        assert_eq!(w.project.main_track().unwrap().clips.len(), 1);
        Ok(())
    })
    .unwrap();
    let events: Vec<String> = rx.try_iter().collect();
    let n = |t: &str| events.iter().filter(|e| e.contains(t)).count();
    assert_eq!(n("\"type\":\"project_changed\""), 1, "{events:?}");
    assert_eq!(n("\"type\":\"activity\""), 1);

    assert_eq!(undo_len(&st), 1);
    let after = hash(&st);
    let u = run(&st, "project_undo", json!({}));
    assert_eq!(u.summary, "Undid: rough cut");
    assert_eq!(hash(&st), empty);
    run(&st, "project_redo", json!({}));
    assert_eq!(hash(&st), after);
    st.flush().unwrap();
    assert_eq!(cm_core::load(&f).unwrap().content_hash(), after);
}

#[test]
fn a_failure_rolls_everything_back_and_names_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path());
    run(&st, "timeline_add_marker", json!({"time": 1, "label": "a"}));
    run(&st, "timeline_add_marker", json!({"time": 1, "label": "b"}));
    run(&st, "project_undo", json!({}));
    let before = hash(&st);
    let calls = json!([color(0.0), color(5.0), color(0.5), color(9.0)]);
    let e = call(&st, "project_batch", &json!({"calls": calls}), "test").unwrap_err();
    assert!(
        e.contains("call 2 (timeline_add_color) failed") && e.contains("overlap"),
        "{e}"
    );
    assert!(e.contains("Nothing was changed"), "{e}");
    assert_eq!(hash(&st), before);
    // Redo still works: the failed batch left no trace in the history.
    assert_eq!(undo_len(&st), 1);
    assert!(run(&st, "project_redo", json!({}))
        .summary
        .starts_with("Redid"));
    st.flush().unwrap();
    assert_eq!(cm_core::load(&f).unwrap().markers.len(), 2);

    // Every failure is reported when asked for, and still nothing is kept.
    let before = hash(&st);
    let calls = json!([color(0.0), color(0.5), color(0.7)]);
    let e = call(
        &st,
        "project_batch",
        &json!({"calls": calls, "stop_on_error": false}),
        "test",
    )
    .unwrap_err();
    assert!(e.contains("call 1 ") && e.contains("call 2 "), "{e}");
    assert_eq!(hash(&st), before);
}

#[test]
fn a_non_atomic_batch_keeps_what_worked() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = open(dir.path());
    let calls = json!([color(0.0), color(0.5), color(3.0)]);
    let o = run(
        &st,
        "project_batch",
        json!({"calls": calls, "atomic": false}),
    );
    assert_eq!(o.data["ok"], false);
    assert!(o.summary.contains("call 1 (timeline_add_color) failed"));
    assert!(
        o.summary.contains("Calls 2..2 did not run"),
        "{}",
        o.summary
    );
    assert_eq!(undo_len(&st), 1);
    let o = run(
        &st,
        "project_batch",
        json!({"calls": calls, "atomic": false, "stop_on_error": false}),
    );
    // Both 0.0 and 0.5 now overlap the first card; 3.0 is free.
    assert!(o.data["results"][2]["data"]["clip_id"].is_string());
    assert_eq!(undo_len(&st), 2);
}

#[test]
fn what_undo_cannot_hold_is_refused_before_anything_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = open(dir.path());
    let before = hash(&st);
    for t in [
        "project_batch",
        "project_undo",
        "ui_click",
        "export_render",
        "project_open",
        "project_create",
        "no_such_tool",
    ] {
        let a = json!({"calls": [mark("x"), {"tool": t, "args": {}}]});
        let e = call(&st, "project_batch", &a, "test").unwrap_err();
        assert!(e.contains("call 1") && e.contains("Nothing was run"), "{e}");
    }
    assert_eq!(hash(&st), before);
    assert_eq!(undo_len(&st), 0);
}

#[test]
fn a_non_atomic_batch_can_create_the_project_it_edits() {
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let o = run(
        &st,
        "project_batch",
        json!({"atomic": false, "calls": [
            {"tool": "project_create", "args": {"name": "New", "dir": dir.path().join("n")}},
            color(0.0), color(1.0)
        ]}),
    );
    assert_eq!(o.data["ok"], true, "{}", o.summary);
    assert_eq!(undo_len(&st), 1);
    run(&st, "project_undo", json!({}));
    assert_eq!(
        st.with(|w| Ok(w.project.main_track().unwrap().clips.len()))
            .unwrap(),
        0
    );
    // The batch is over: normal edits work.
    run(&st, "timeline_add_marker", json!({"time": 1}));
}

/// A person edits while an agent's batches run: their edit waits, then lands
/// whole, outside the batch's undo step.
#[test]
fn a_human_edit_during_batches_is_neither_lost_nor_swallowed() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _) = open(dir.path());
    let human = {
        let st = st.clone();
        std::thread::spawn(move || {
            for i in 0..40 {
                run(
                    &st,
                    "timeline_add_marker",
                    json!({"time": 2, "label": format!("human{i}")}),
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let calls: Vec<Value> = (0..30).map(|_| mark("agent")).collect();
    let bad: Vec<Value> = calls
        .iter()
        .cloned()
        .chain([json!({"tool": "timeline_split", "args": {"clip_id": "x", "at": 1}})])
        .collect();
    for _ in 0..10 {
        run(
            &st,
            "project_batch",
            json!({"label": "agent", "calls": calls}),
        );
        call(&st, "project_batch", &json!({"calls": bad}), "test").unwrap_err();
    }
    human.join().unwrap();
    st.with(|w| {
        let n = |p: &str| {
            w.project
                .markers
                .iter()
                .filter(|m| m.label.starts_with(p))
                .count()
        };
        assert_eq!((n("human"), n("agent")), (40, 300));
        assert_eq!(w.history.undo.len(), 50);
        for e in &w.history.undo {
            if let cm_core::Operation::Batch { ops, .. } = &e.forward {
                assert_eq!(ops.len(), 30, "only the agent's own edits");
            }
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn an_atomic_batch_never_reaches_the_disk_half_done() {
    let dir = tempfile::tempdir().unwrap();
    let (st, f) = open(dir.path());
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = {
        let (st, f, stop) = (st.clone(), f.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                st.flush().unwrap();
                // Reading can meet the rename on Windows; only a parsed file counts.
                if let Ok(p) = cm_core::load(&f) {
                    assert_eq!(p.markers.len() % 25, 0, "{} on disk", p.markers.len());
                }
            }
        })
    };
    let calls: Vec<Value> = (0..25).map(|i| mark(&i.to_string())).collect();
    for _ in 0..20 {
        run(&st, "project_batch", json!({"calls": calls}));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    watcher.join().unwrap();
    st.flush().unwrap();
    assert_eq!(cm_core::load(&f).unwrap().markers.len(), 500);
}
