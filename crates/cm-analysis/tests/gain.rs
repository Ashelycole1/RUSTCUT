//! Exports are brought to their loudness target by a measured gain pass.
use cm_analysis::loudness;

#[test]
fn gain_pass_moves_loudness_by_the_requested_amount() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("tone.mp4");
    cm_media::generate_test_clip(&f, 6.0, 160, 90, "testsrc", 440).unwrap();
    let before = loudness(&f).unwrap().integrated;
    cm_media::apply_audio_gain(&f, -6.0).unwrap();
    let after = loudness(&f).unwrap().integrated;
    assert!(
        (before - after - 6.0).abs() < 0.5,
        "expected 6 LU quieter: {before:.1} -> {after:.1}"
    );
    // Video survives the pass untouched.
    let a = cm_media::probe(&f).unwrap();
    assert!(a.has_video && a.has_audio);
}
