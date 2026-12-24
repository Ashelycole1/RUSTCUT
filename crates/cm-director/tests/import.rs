//! Importing many files at once: read side by side, reported in order.
use cm_director::{call, Studio};
use serde_json::json;

#[test]
fn a_mixed_batch_keeps_its_order_and_names_every_failure() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let run = |name: &str, args: serde_json::Value| call(&st, name, &args, "test").unwrap();
    run(
        "project_create",
        json!({"name": "i", "aspect": "16:9", "dir": dir.path().join("p").display().to_string()}),
    );
    let mut paths = vec![];
    for i in 0..8 {
        let f = dir.path().join(format!("clip{i}.mp4"));
        match i {
            2 => std::fs::write(&f, "not a video").unwrap(),
            5 => {} // never created
            // Two larger than 720p, which get proxies in the background.
            0 | 7 => {
                cm_media::generate_test_clip(&f, 1.0, 1920, 1080, "gradient", 440).unwrap();
            }
            _ => cm_media::generate_test_clip(&f, 0.5, 160, 90, "testsrc", 440).unwrap(),
        }
        paths.push(f.display().to_string());
    }
    let r = run("assets_import", json!({"paths": paths})).data;
    let names: Vec<&str> = r["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "clip0.mp4",
            "clip1.mp4",
            "clip3.mp4",
            "clip4.mp4",
            "clip6.mp4",
            "clip7.mp4"
        ]
    );
    let errors: Vec<&str> = r["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.as_str().unwrap())
        .collect();
    assert_eq!(errors.len(), 2);
    assert!(errors[0].contains("clip2.mp4") && errors[1].contains("clip5.mp4"));

    st.wait_jobs();
    st.with(|ws| {
        for a in ws.project.assets.values() {
            let thumb = a.analysis["thumbnail"].as_str().unwrap();
            assert!(ws.dir.join(thumb).is_file(), "{}", a.name);
            let large = a.width.unwrap() > 1280;
            assert_eq!(a.proxy.is_some(), large, "{}", a.name);
            assert_eq!(a.analysis.contains_key("scene_scores"), large);
        }
        assert_eq!(
            ws.history.undo.len(),
            6,
            "one undo step per file, as before"
        );
        Ok(())
    })
    .unwrap();
}
