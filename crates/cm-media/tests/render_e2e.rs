//! End-to-end render tests with real FFmpeg. Skipped when FFmpeg is missing.

use cm_core::*;
use cm_media::*;
use std::path::Path;

fn r(s: f64) -> Rational {
    Rational::from_secs_f64(s)
}

fn setup(dir: &Path) -> Project {
    let pats = ["testsrc", "mandelbrot", "gradient"];
    let mut p = Project::new("e2e", Settings::preset(Aspect::Vertical));
    p.settings.width = 540;
    p.settings.height = 960;
    for (i, pat) in pats.iter().enumerate() {
        let f = dir.join(format!("c{i}.mp4"));
        generate_test_clip(&f, 4.0, 640, 360, pat, 300 + 100 * i as u32).unwrap();
        let mut a = probe(&f).unwrap();
        a.id = format!("a{i}");
        Operation::AddAsset { asset: a }.apply(&mut p).unwrap();
    }
    let music = dir.join("music.mp4");
    generate_test_clip(&music, 10.0, 64, 64, "testsrc", 110).unwrap();
    let mut m = probe(&music).unwrap();
    m.id = "music".into();
    m.kind = AssetKind::Audio;
    Operation::AddAsset { asset: m }.apply(&mut p).unwrap();

    let main = p.tracks[0].id.clone();
    let mut c0 = Clip::media("a0", r(0.5), r(0.0), r(3.0));
    c0.effects.push(Effect::Look {
        name: "teal_orange".into(),
        strength: 1.0,
    });
    c0.effects.push(Effect::Zoom {
        from: 1.0,
        to: 1.2,
        easing: Easing::EaseInOut,
    });
    let mut c1 = Clip::media("a1", r(0.0), r(3.0), r(3.0));
    c1.transition_in = Some(Transition {
        kind: "whip_left".into(),
        duration: r(0.5),
    });
    c1.fit = Fit::BlurFill;
    let mut c2 = Clip::media("a2", r(0.0), r(6.0), r(2.0));
    c2.speed = 1.5;
    c2.transition_in = Some(Transition {
        kind: "dissolve".into(),
        duration: r(0.4),
    });
    for c in [c0, c1, c2] {
        Operation::InsertClip {
            track_id: main.clone(),
            clip: c,
        }
        .apply(&mut p)
        .unwrap();
    }
    let titles = p.tracks[1].id.clone();
    let title = Clip::with_source(
        ClipSource::Text(TextSpec {
            text: "Cinemind".into(),
            style: TextStyle {
                animation: TextAnimation::Pop,
                ..Default::default()
            },
        }),
        r(0.2),
        r(2.0),
    );
    Operation::InsertClip {
        track_id: titles,
        clip: title,
    }
    .apply(&mut p)
    .unwrap();
    let music_t = p.tracks[2].id.clone();
    let mut mc = Clip::media("music", r(0.0), r(0.0), r(8.0));
    mc.gain_db = -6.0;
    mc.fade_out = r(1.0);
    Operation::InsertClip {
        track_id: music_t,
        clip: mc,
    }
    .apply(&mut p)
    .unwrap();
    let words = ["agents", "edit", "like", "directors"]
        .iter()
        .enumerate()
        .map(|(i, t)| Word {
            text: t.to_string(),
            start: r(3.2 + i as f64 * 0.4),
            end: r(3.55 + i as f64 * 0.4),
        })
        .collect();
    Operation::SetCaptions {
        captions: CaptionTrack {
            id: "cap".into(),
            name: "auto".into(),
            words,
            style: CaptionStyle::default(),
            hidden: false,
        },
    }
    .apply(&mut p)
    .unwrap();
    p
}

#[test]
fn renders_full_timeline_and_frames() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let p = setup(dir.path());
    assert_eq!(p.duration(), r(8.0));

    let out = dir.path().join("out.mp4");
    let res = render(
        &p,
        &RenderRequest {
            range: None,
            output: out.clone(),
            kind: Output::Video {
                codec: Codec::H264,
                quality: Quality::Draft,
            },
            scale: 1.0,
            loudnorm: true,
            project_dir: dir.path().into(),
            fonts_dir: None,
        },
    )
    .unwrap();
    let a = probe(&out).unwrap();
    let d = a.duration.unwrap().as_f64();
    assert!((d - 8.0).abs() < 0.15, "duration {d}");
    assert_eq!((a.width, a.height), (Some(540), Some(960)));
    assert!(a.has_audio);
    eprintln!("rendered 8s in {:.2}s", res.seconds_taken);

    // Range render (preview) in the middle of a transition.
    let part = dir.path().join("part.mp4");
    render(
        &p,
        &RenderRequest {
            range: Some((r(2.5), r(4.0))),
            output: part.clone(),
            kind: Output::Video {
                codec: Codec::H264,
                quality: Quality::Draft,
            },
            scale: 0.5,
            loudnorm: false,
            project_dir: dir.path().into(),
            fonts_dir: None,
        },
    )
    .unwrap();
    let pa = probe(&part).unwrap();
    assert!((pa.duration.unwrap().as_f64() - 1.5).abs() < 0.15);

    // Frame grabs at several points, incl. inside a transition.
    for t in [0.0, 1.0, 2.9, 3.5, 5.9, 7.9] {
        let f = dir.path().join(format!("f{t}.png"));
        render_frame(&p, dir.path(), r(t), &f, 0.5, None).unwrap();
        assert!(std::fs::metadata(&f).unwrap().len() > 1000);
    }
    let sheet = contact_sheet(
        &p,
        dir.path(),
        &p.cut_points(),
        &dir.path().join("sheet.jpg"),
        None,
    )
    .unwrap();
    assert!(sheet.exists());

    if std::env::var("CINEMIND_KEEP_TEST_OUTPUT").is_ok() {
        let keep = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e");
        std::fs::create_dir_all(&keep).unwrap();
        for f in ["out.mp4", "sheet.jpg", "f3.5.png", "f0.png", "f1.png"] {
            let _ = std::fs::copy(dir.path().join(f), keep.join(f));
        }
    }
}

/// Regression guard: a cut run mixing zoom, transition, punch-in and shake must
/// concat. Real phone footage left one clip with SAR 2937:2936 after its effects
/// and concat refused the mismatch; every clip stream now ends in setsar=1.
#[test]
fn a_shaken_scaled_clip_in_a_cut_sequence_renders() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("sar", Settings::preset(Aspect::Vertical));
    p.settings.width = 1080;
    p.settings.height = 1920;
    let f = dir.path().join("src.mp4");
    generate_test_clip(&f, 4.0, 464, 832, "testsrc", 300).unwrap();
    let mut a = probe(&f).unwrap();
    a.id = "a".into();
    Operation::AddAsset { asset: a }.apply(&mut p).unwrap();
    let main = p.tracks[0].id.clone();
    let c0 = Clip::media("a", r(0.0), r(0.0), r(1.0));
    let mut c1 = Clip::media("a", r(1.0), r(1.0), r(1.0));
    c1.transition_in = Some(Transition {
        kind: "zoom_in".into(),
        duration: r(0.3),
    });
    c1.effects.push(Effect::Zoom {
        from: 1.0,
        to: 1.1,
        easing: Easing::EaseOut,
    });
    let mut c2 = Clip::media("a", r(2.0), r(2.0), r(1.0));
    c2.transform.scale = 1.2;
    c2.effects.push(Effect::Shake { intensity: 0.25 });
    for c in [c0, c1, c2] {
        Operation::InsertClip {
            track_id: main.clone(),
            clip: c,
        }
        .apply(&mut p)
        .unwrap();
    }
    let out = dir.path().join("out.mp4");
    render(
        &p,
        &RenderRequest {
            range: None,
            output: out.clone(),
            kind: Output::Video {
                codec: Codec::H264,
                quality: Quality::High,
            },
            scale: 1.0,
            loudnorm: false,
            project_dir: dir.path().into(),
            fonts_dir: None,
        },
    )
    .unwrap();
    let d = probe(&out).unwrap().duration.unwrap().as_f64();
    assert!((d - 3.0).abs() < 0.15, "duration {d}");
}
