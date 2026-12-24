//! What agents read is small; what the editor reads (`summary_of`) is unchanged.
use cm_director::{call, tools::summary_of, Studio};
use serde_json::{json, Value};

#[test]
fn inspect_is_narrow_on_request_and_never_hides_silently() {
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let run = |t: &str, a: Value| call(&st, t, &a, "test").unwrap().data;
    run(
        "project_create",
        json!({"name": "i", "dir": dir.path().join("i")}),
    );
    let calls: Vec<Value> = (0..20)
        .map(|_| json!({"tool": "timeline_add_color", "args": {"duration": 1}}))
        .chain([json!({"tool": "timeline_update_clip", "args": {"clip_id": "$3.clip_id", "patch": {"speed": 2.0, "gain_db": -3}}})])
        .collect();
    run("project_batch", json!({"calls": calls}));

    let full = run("project_inspect", json!({}));
    let clips = full["tracks"][0]["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 20);
    assert_eq!(
        clips[0].as_object().unwrap().keys().collect::<Vec<_>>(),
        ["duration", "end", "id", "source", "start"],
        "defaults are left out"
    );
    assert_eq!(clips[3]["speed"], 2.0);
    assert_eq!(clips[3]["gain_db"], -3.0);
    assert!(full["tracks"][1]["clips"].is_array(), "empty tracks stay");

    let part = run(
        "project_inspect",
        json!({"clips_from": 5, "clips_to": 7, "fields": "brief"}),
    );
    let t = &part["tracks"][0];
    assert_eq!(t["clips"].as_array().unwrap().len(), 2);
    assert_eq!(t["clips"][0]["start"], 5.0);
    assert_eq!(t["clips_hidden"], 18);
    assert!(t["clips"][0].get("duration").is_none());

    let text = full["tracks"][1]["id"].as_str().unwrap();
    let other = run("project_inspect", json!({"track_id": text}));
    assert_eq!(other["tracks"][0]["clips_hidden"], 20);
    for bad in [json!({"track_id": "nope"}), json!({"fields": "tiny"})] {
        assert!(call(&st, "project_inspect", &bad, "test").is_err());
    }

    // The editor's summary keeps every field.
    let ui = st.with(|w| Ok(summary_of(&w.project))).unwrap();
    let c = ui["tracks"][0]["clips"][0].as_object().unwrap();
    for k in [
        "speed",
        "fit",
        "effects",
        "transition_in",
        "transform",
        "keyframes",
        "gain_db",
        "mute",
        "label",
    ] {
        assert!(c.contains_key(k), "the editor needs {k}");
    }
}
