//! One decode makes the proxy and finds the shot changes.
#[test]
fn proxy_pass_caps_fps_and_finds_cuts() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("cut.mp4");
    // 2 s of one picture, then a hard cut to another, at 60 fps and above proxy size.
    cm_media::ffmpeg::run(
        &[
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=1280x720:r=60:d=2",
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=1280x720:r=60",
            "-filter_complex",
            "[1:v]trim=duration=2[b];[0:v][b]concat=n=2:v=1:a=0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            src.to_str().unwrap(),
        ]
        .map(String::from),
    )
    .unwrap();
    let proxy = dir.path().join("proxy.mp4");
    let scores = cm_media::make_proxy(&src, &proxy).unwrap();
    let p = cm_media::probe(&proxy).unwrap();
    assert_eq!(p.height, Some(540));
    let fps = p.fps.unwrap().as_f64();
    assert!(fps <= 30.01, "proxy at {fps} fps");
    let cut = scores
        .iter()
        .find(|(_, s)| *s > 0.3)
        .expect("the cut is found");
    assert!((cut.0 - 2.0).abs() < 0.05, "cut at {}", cut.0);
    assert_eq!(cm_media::cuts_from_scores(&scores, 0.3).len(), 1);
}
