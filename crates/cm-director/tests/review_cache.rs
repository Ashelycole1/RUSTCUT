//! Looking at the same thing twice costs nothing, and an edit is always seen.
use cm_director::{call, Studio};
use serde_json::json;

#[test]
fn review_tools_reuse_renders_until_the_edit_changes() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let run = |name: &str, args: serde_json::Value| {
        call(&st, name, &args, "test").unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    run(
        "project_create",
        json!({"name": "c", "aspect": "1:1", "dir": dir.path().join("p").display().to_string()}),
    );
    let add = |start: i32| {
        let c = json!({"color": "#204060", "start": start, "duration": 1});
        run("timeline_add_color", c).data["clip_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (_first, last) = (add(0), add(1));
    let look = || {
        [
            run("review_render_frame", json!({"time": 0.5, "scale": 0.2})),
            run("review_contact_sheet", json!({})),
            run("review_render_preview", json!({"scale": 0.2})),
        ]
        .map(|o| o.data["path"].as_str().unwrap().to_string())
    };
    let critic = || {
        run("review_run_critic", json!({"render": true}));
        std::fs::read_dir(cm_media::cache::dir(&dir.path().join("p")))
            .unwrap()
            .count()
    };
    let (a, n) = (look(), critic());
    let written = |f: &String| std::fs::metadata(f).unwrap().modified().unwrap();
    let times = a.each_ref().map(written);
    assert_eq!(look(), a);
    assert_eq!(critic(), n);
    assert_eq!(
        a.each_ref().map(written),
        times,
        "nothing was rendered again"
    );
    assert_eq!(
        run("review_render_preview", json!({"scale": 0.2})).data["cached"],
        true
    );

    run(
        "timeline_update_clip",
        json!({"clip_id": last, "patch": {"opacity": 0.4}}),
    );
    let b = look();
    assert_eq!(b[0], a[0], "the frame at 0.5 s does not show the last clip");
    assert_ne!(b[1], a[1]);
    assert_ne!(b[2], a[2]);
}
