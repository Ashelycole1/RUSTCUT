//! Cutting to a song: the edit ends with the song, never after it.

use cm_director::{call, synth_music, Studio};
use serde_json::json;

#[test]
fn a_beat_cut_ends_with_the_song() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let st = Studio::new(t.path().to_path_buf());
    let dir = t.path().join("p");
    call(
        &st,
        "project_create",
        &json!({"name": "p", "dir": dir}),
        "user",
    )
    .unwrap();
    let (song, shot) = (t.path().join("song.mp3"), t.path().join("shot.mp4"));
    synth_music(&song, 12.0).unwrap();
    cm_media::generate_test_clip(&shot, 6.0, 320, 180, "testsrc", 440).unwrap();
    let r = call(
        &st,
        "assets_import",
        &json!({"paths": [song, shot]}),
        "user",
    )
    .unwrap();
    let id = |i: usize| r.data["assets"][i]["id"].clone();
    // Four beats a shot leaves part of a bar at the end; 60 s is longer than the song.
    for extra in [json!({"every_n_beats": 4}), json!({"max_duration": 60})] {
        let mut args = json!({"music_asset_id": id(0), "asset_ids": [id(1)]});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        call(&st, "timeline_cut_to_beats", &args, "user").unwrap();
        let d = st.with(|ws| Ok(ws.project.duration().as_f64())).unwrap();
        assert!(d > 9.0 && d <= 12.1, "{d}");
        call(&st, "project_undo", &json!({}), "user").unwrap();
    }
}
