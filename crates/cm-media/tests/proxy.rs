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

fn have_ffmpeg() -> bool {
    let ok = cm_media::tools().is_ok();
    if !ok {
        eprintln!("skipping: ffmpeg not found");
    }
    ok
}

/// Files in `dir`, to check nothing half-written is left behind.
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// A single take has no shot change at all; it still gets its proxy.
#[test]
fn footage_without_a_cut_still_gets_a_proxy() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("take.mp4");
    cm_media::generate_test_clip(&src, 2.0, 1280, 720, "gradient", 440).unwrap();
    let proxy = dir.path().join("p").join("proxy.mp4");
    let scores = cm_media::make_proxy(&src, &proxy).unwrap();
    assert!(cm_media::cuts_from_scores(&scores, 0.1).is_empty());
    let p = cm_media::probe(&proxy).unwrap();
    assert_eq!((p.height, p.has_audio), (Some(540), true));
    assert!((p.duration.unwrap().as_f64() - 2.0).abs() < 0.2);
    assert_eq!(names(proxy.parent().unwrap()), ["proxy.mp4"]);
}

/// Damaged footage is an error, never a short or empty proxy that looks fine.
#[test]
fn damaged_footage_is_an_error_and_leaves_no_proxy() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.mp4");
    cm_media::ffmpeg::run(
        &[
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=30:d=6",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-movflags",
            "+faststart",
            whole.to_str().unwrap(),
        ]
        .map(String::from),
    )
    .unwrap();
    let bytes = std::fs::read(&whole).unwrap();
    // Index intact, second half of the picture gone; and plain rubbish.
    let cut = dir.path().join("cut.mp4");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    let junk = dir.path().join("junk.mp4");
    std::fs::write(&junk, vec![7u8; 50_000]).unwrap();
    for src in [cut, junk] {
        let out = dir.path().join("out").join("proxy.mp4");
        assert!(cm_media::make_proxy(&src, &out).is_err(), "{src:?}");
        assert!(names(out.parent().unwrap()).is_empty());
    }
}

/// The preview copy of a cut-out keeps what is see-through; H.264 would not.
#[test]
fn transparency_survives_the_preview_copy() {
    if cm_media::ffmpeg::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for (name, args, want) in [
        (
            "cut.mov",
            "-c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le",
            true,
        ),
        ("plain.mp4", "-c:v libx264 -pix_fmt yuv420p", false),
    ] {
        let f = tmp.path().join(name);
        let mut a: Vec<String> = format!("-y -f lavfi -i testsrc=s=64x64:d=0.2 {args}")
            .split(' ')
            .map(String::from)
            .collect();
        a.push(f.to_string_lossy().into());
        cm_media::ffmpeg::run(&a).unwrap();
        assert_eq!(cm_media::see_through(&f), want, "{name}");
        let copy = tmp
            .path()
            .join(format!("copy-{name}.{}", cm_media::proxy_ext(&f)));
        cm_media::make_proxy(&f, &copy).unwrap();
        assert_eq!(cm_media::see_through(&copy), want, "copy of {name}");
    }
}
