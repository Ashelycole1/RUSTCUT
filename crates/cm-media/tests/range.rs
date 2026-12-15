//! Rendering a range deep inside a long clip seeks into it, and shows the same
//! picture as the whole timeline at that moment (effects stay in time).

use cm_core::*;
use cm_media::*;

fn small_gray(path: &std::path::Path) -> Vec<u8> {
    cm_media::ffmpeg::run_stdout(&[
        "-v".into(),
        "error".into(),
        "-i".into(),
        path.to_string_lossy().into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        "scale=32:18,format=gray".into(),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ])
    .unwrap()
}

#[test]
fn a_late_range_matches_the_full_timeline_and_seeks() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("long.mp4");
    generate_test_clip(&src, 20.0, 320, 180, "testsrc", 440).unwrap();
    let mut p = Project::new("range", Settings::preset(Aspect::Landscape));
    p.settings.width = 320;
    p.settings.height = 180;
    let mut a = probe(&src).unwrap();
    a.id = "a".into();
    Operation::AddAsset { asset: a }.apply(&mut p).unwrap();
    let mut c = Clip::media("a", Rational::ZERO, Rational::ZERO, Rational::from_secs(20));
    // A push-in: its zoom at 15 s must be the same in both renders.
    c.effects.push(Effect::Zoom {
        from: 1.0,
        to: 1.5,
        easing: Easing::Linear,
    });
    let main = p.tracks[0].id.clone();
    Operation::InsertClip {
        track_id: main,
        clip: c,
    }
    .apply(&mut p)
    .unwrap();

    let at = 15.0;
    let still = dir.path().join("still.png");
    render_frame(
        &p,
        dir.path(),
        Rational::from_secs_f64(at),
        &still,
        1.0,
        None,
    )
    .unwrap();

    let part = dir.path().join("part.mp4");
    let started = std::time::Instant::now();
    render(
        &p,
        &RenderRequest {
            range: Some((
                Rational::from_secs_f64(at),
                Rational::from_secs_f64(at + 1.0),
            )),
            output: part.clone(),
            kind: Output::Video {
                codec: Codec::H264,
                quality: Quality::Draft,
            },
            scale: 1.0,
            loudnorm: false,
            project_dir: dir.path().to_path_buf(),
            fonts_dir: None,
        },
    )
    .unwrap();
    eprintln!(
        "1 s range at {at} s rendered in {:.2} s",
        started.elapsed().as_secs_f64()
    );

    let (x, y) = (small_gray(&still), small_gray(&part));
    assert_eq!(x.len(), y.len());
    let diff = x
        .iter()
        .zip(&y)
        .map(|(a, b)| (*a as f64 - *b as f64).abs())
        .sum::<f64>()
        / x.len() as f64;
    assert!(
        diff < 6.0,
        "range render differs from the timeline at {at} s: mean diff {diff:.1}"
    );
}
