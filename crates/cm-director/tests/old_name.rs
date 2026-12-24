//! Projects made when the program was called Cinemind open and save as before.

use cm_director::Studio;
use serde_json::json;

#[test]
fn a_cinemind_project_opens_edits_and_saves_in_place() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("p");
    std::fs::create_dir_all(dir.join(".cinemind")).unwrap();
    let file = dir.join("p.cinemind.json");
    let p = cm_core::Project::new("p", cm_core::Settings::preset(cm_core::Aspect::Landscape));
    cm_core::save(&p, &file).unwrap();

    let st = Studio::new(t.path().to_path_buf());
    st.open(&dir).unwrap();
    assert!(st
        .with(|ws| Ok(ws.cm_dir()))
        .unwrap()
        .ends_with(".cinemind"));
    cm_director::call(
        &st,
        "timeline_add_text",
        &json!({"text": "hi", "start": 0, "duration": 1}),
        "user",
    )
    .unwrap();
    st.flush().unwrap();
    assert_ne!(
        std::fs::read(&file).unwrap(),
        cm_core::to_bytes(&p).unwrap()
    );
    assert!(!dir.join(".rustcut").exists() && !dir.join("p.rustcut.json").exists());
}

#[test]
fn a_new_project_uses_the_new_name() {
    let t = tempfile::tempdir().unwrap();
    let st = Studio::new(t.path().to_path_buf());
    let dir = t.path().join("n");
    st.create("n", cm_core::Aspect::Landscape, None, Some(dir.clone()))
        .unwrap();
    assert!(dir.join("n.rustcut.json").is_file());
}
