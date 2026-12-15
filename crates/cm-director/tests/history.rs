//! Undo only undoes edits: cached analysis is not an edit.
#[test]
fn analysis_never_becomes_an_undo_step() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("talk.mp4");
    cm_media::generate_test_clip(&clip, 3.0, 320, 180, "testsrc", 440).unwrap();
    let st = cm_director::Studio::new(dir.path().to_path_buf());
    let call = |n: &str, a: serde_json::Value| cm_director::call(&st, n, &a, "agent").unwrap();
    call(
        "project_create",
        serde_json::json!({"name": "H", "dir": dir.path().join("p").display().to_string()}),
    );
    let id = call(
        "assets_import",
        serde_json::json!({"paths": [clip.display().to_string()]}),
    )
    .data["assets"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let undo_len = || st.with(|ws| Ok(ws.history.undo.len())).unwrap();
    let before = undo_len();
    call("analyze_silence", serde_json::json!({"asset_id": id}));
    call("analyze_scenes", serde_json::json!({"asset_id": id}));
    assert_eq!(undo_len(), before, "analysis added undo steps");
    let has_cache = st
        .with(|ws| {
            Ok(ws.project.assets[&id]
                .analysis
                .keys()
                .any(|k| k.starts_with("scenes")))
        })
        .unwrap();
    assert!(has_cache, "the result is still cached on the asset");
}

#[test]
fn unknown_tools_suggest_by_shared_words() {
    let dir = tempfile::tempdir().unwrap();
    let st = cm_director::Studio::new(dir.path().to_path_buf());
    let e = cm_director::call(&st, "history_undo", &serde_json::json!({}), "agent").unwrap_err();
    assert!(e.contains("project_undo"), "{e}");
}
