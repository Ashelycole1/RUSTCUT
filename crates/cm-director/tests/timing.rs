//! Clips placed on a musical beat grid must butt against each other exactly.
//! Beat times rarely fall on frame boundaries; rounding start and duration
//! separately used to leave one-frame black gaps between neighbours.
use cm_director::{tools, Studio};
use serde_json::json;

#[test]
fn beat_grid_clips_leave_no_gaps() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let call = |name: &str, args: serde_json::Value| {
        tools::call(&st, name, &args, "user").unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    call(
        "project_create",
        json!({"name": "grid", "aspect": "16:9", "fps": 30, "dir": dir.path().join("p").display().to_string()}),
    );
    let clip = dir.path().join("src.mp4");
    cm_media::generate_test_clip(&clip, 12.0, 320, 180, "testsrc", 440).unwrap();
    let imported = call(
        "assets_import",
        json!({"paths": [clip.display().to_string()]}),
    );
    let asset = imported.data["assets"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 99.4 BPM with a 46 ms offset: none of these land on a 30 fps frame.
    let beat = 60.0 / 99.4;
    let g = |k: f64| 0.0464 + k * beat;
    let mut k = 0.0;
    for beats in [4.0, 3.0, 4.0, 2.0, 1.0, 1.0, 3.0] {
        let start = if k == 0.0 { 0.0 } else { g(k) };
        let duration = g(k + beats) - start;
        call(
            "timeline_add_clip",
            json!({"asset_id": asset, "start": start, "duration": duration, "source_in": 0.5}),
        );
        k += beats;
    }
    // A title card on black right after the montage, also on the beat.
    call(
        "timeline_add_color",
        json!({"color": "#000000", "start": g(k), "duration": g(k + 4.0) - g(k)}),
    );

    let clips = st
        .with(|ws| {
            Ok(ws
                .project
                .tracks
                .iter()
                .find(|t| !t.clips.is_empty())
                .unwrap()
                .clips
                .clone())
        })
        .unwrap();
    assert_eq!(clips.len(), 8);
    for pair in clips.windows(2) {
        assert_eq!(
            pair[0].end(),
            pair[1].start,
            "gap or overlap between {} and {}",
            pair[0].id,
            pair[1].id
        );
    }
}
