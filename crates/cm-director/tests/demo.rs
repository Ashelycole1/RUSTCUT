//! The demo is the acceptance test: an agent-style tool sequence produces a
//! captioned, graded, beat-cut 9:16 short that passes the critic.

use cm_director::*;
use serde_json::json;

#[test]
fn every_tool_has_a_valid_schema_and_description() {
    let tools = registry();
    assert!(tools.len() >= 60, "only {} tools", tools.len());
    let mut names = std::collections::HashSet::new();
    for t in &tools {
        assert!(names.insert(t.name), "duplicate {}", t.name);
        assert!(
            t.name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "bad name {}",
            t.name
        );
        assert!(t.description.len() > 8);
        let s = (t.schema)();
        assert_eq!(s["type"], "object");
    }
}

#[test]
fn demo_builds_and_exports_a_passing_short() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let st = Studio::new(tmp.path().to_path_buf());
    let r = run_demo(&st, tmp.path(), true).unwrap();
    eprintln!(
        "{}",
        serde_json::to_string_pretty(&r["critic"]["findings"]).unwrap()
    );
    assert!(
        r["critic"]["passed"].as_bool().unwrap(),
        "critic failed: {}",
        r["critic"]
    );
    let f = r["export"]["files"][0]["path"].as_str().unwrap();
    let a = cm_media::probe(std::path::Path::new(f)).unwrap();
    assert_eq!((a.width, a.height), (Some(1080), Some(1920)));
    let d = a.duration.unwrap().as_f64();
    assert!((d - 16.0).abs() < 0.3, "duration {d}");

    // Undo/redo through the tool surface.
    call(&st, "project_undo", &json!({}), "test").unwrap();
    call(&st, "project_redo", &json!({}), "test").unwrap();
    let frame = call(&st, "review_contact_sheet", &json!({}), "test").unwrap();
    assert!(frame.image.unwrap().exists());

    if std::env::var("CINEMIND_KEEP_TEST_OUTPUT").is_ok() {
        let keep = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/demo");
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::copy(f, keep.join("cinemind-demo.mp4")).unwrap();
        let sheet = call(&st, "review_contact_sheet", &json!({}), "test").unwrap();
        std::fs::copy(sheet.image.unwrap(), keep.join("contact-sheet.jpg")).unwrap();
        for t in [0.8, 3.4, 8.5, 14.5] {
            let fr = call(
                &st,
                "review_render_frame",
                &json!({"time": t, "scale": 0.5}),
                "test",
            )
            .unwrap();
            std::fs::copy(fr.image.unwrap(), keep.join(format!("frame-{t}.jpg"))).unwrap();
        }
    }
}
