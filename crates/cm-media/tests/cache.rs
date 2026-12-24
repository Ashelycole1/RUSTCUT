//! The render cache must never show a stale picture: every input the renderer
//! reads changes the key, and nothing else does.

use cm_core::*;
use cm_media::*;
use std::path::Path;

fn r(s: f64) -> Rational {
    Rational::from_secs_f64(s)
}

fn asset(dir: &Path, id: &str, kind: AssetKind) -> Asset {
    let f = dir.join(format!("{id}.mp4"));
    std::fs::write(&f, id).unwrap();
    Asset {
        id: id.into(),
        name: id.into(),
        kind,
        path: format!("{id}.mp4"),
        duration: Some(r(60.0)),
        width: Some(1920),
        height: Some(1080),
        fps: Some(r(30.0)),
        has_audio: true,
        has_video: kind == AssetKind::Video,
        proxy: None,
        license: None,
        analysis: Default::default(),
    }
}

/// Two shots joined by a dissolve at 4 s, a title, captions and music over
/// them, and another shot far away at 40 s.
fn project(dir: &Path) -> Project {
    let mut p = Project::new("key", Settings::preset(Aspect::Landscape));
    for (id, kind) in [
        ("a", AssetKind::Video),
        ("b", AssetKind::Video),
        ("far", AssetKind::Video),
        ("music", AssetKind::Audio),
    ] {
        p.assets.insert(id.into(), asset(dir, id, kind));
    }
    std::fs::write(dir.join("look.cube"), "LUT_3D_SIZE 2").unwrap();
    let mut a = Clip::media("a", r(1.0), r(0.0), r(4.0));
    a.effects.push(Effect::Lut {
        path: dir.join("look.cube").display().to_string(),
    });
    a.keyframes.push(Keyframe {
        property: "x".into(),
        time: r(1.0),
        value: 0.1,
        easing: Easing::Linear,
    });
    a.fade_out = r(0.5);
    let mut b = Clip::media("b", r(1.0), r(4.0), r(4.0));
    b.transition_in = Some(Transition {
        kind: "dissolve".into(),
        duration: r(1.0),
    });
    p.tracks[0].clips = vec![a, b, Clip::media("far", r(0.0), r(40.0), r(4.0))];
    let title = TextSpec {
        text: "Title".into(),
        style: TextStyle::default(),
    };
    p.tracks[1].clips = vec![Clip::with_source(ClipSource::Text(title), r(1.0), r(6.0))];
    p.tracks[2].clips = vec![Clip::media("music", r(0.0), r(0.0), r(8.0))];
    p.captions.push(CaptionTrack {
        id: "cap".into(),
        name: "auto".into(),
        words: [("near", 2.0), ("word", 2.5), ("distant", 41.0)]
            .map(|(t, s)| Word {
                text: t.into(),
                start: r(s),
                end: r(s + 0.4),
            })
            .into(),
        style: CaptionStyle::default(),
        hidden: false,
    });
    p
}

fn request(dir: &Path, a: f64, b: f64) -> RenderRequest {
    RenderRequest {
        range: Some((r(a), r(b))),
        output: "unused.mp4".into(),
        kind: Output::Video {
            codec: Codec::H264,
            quality: Quality::Draft,
        },
        scale: 0.5,
        loudnorm: true,
        project_dir: dir.into(),
        fonts_dir: Some(dir.join("fonts")),
    }
}

#[test]
fn every_input_changes_the_key_and_far_edits_do_not() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::create_dir_all(dir.join("fonts")).unwrap();
    std::fs::write(dir.join("fonts/one.ttf"), "one").unwrap();
    let p = project(dir);
    let near = request(dir, 0.0, 6.0);
    let far = request(dir, 40.0, 43.0);
    let key = |p: &Project, q: &RenderRequest| render_key(p, q).unwrap();
    let (kn, kf) = (key(&p, &near), key(&p, &far));
    assert_eq!(key(&p, &near), kn);
    assert_eq!(kn.len(), 32);

    // Edits in 0..6 s: that stretch changes, 40..43 s does not.
    type Edit = (&'static str, fn(&mut Project));
    let near_edits: &[Edit] = &[
        ("opacity", |p| p.tracks[0].clips[0].opacity = 0.5),
        ("position", |p| p.tracks[0].clips[0].transform.y = 0.2),
        ("crop", |p| p.tracks[0].clips[0].transform.crop[0] = 0.2),
        ("flip", |p| p.tracks[0].clips[0].transform.flip_h = true),
        ("focus", |p| p.tracks[0].clips[0].transform.focus[0] = 0.1),
        ("speed", |p| p.tracks[0].clips[0].speed = 1.5),
        ("reverse", |p| p.tracks[0].clips[0].reverse = true),
        ("fit", |p| p.tracks[0].clips[0].fit = Fit::BlurFill),
        ("source in", |p| {
            p.tracks[0].clips[0].source = ClipSource::Media {
                asset_id: "a".into(),
                source_in: r(2.0),
            }
        }),
        ("effect", |p| {
            p.tracks[0].clips[1]
                .effects
                .push(Effect::Blur { radius: 3.0 })
        }),
        ("keyframe value", |p| {
            p.tracks[0].clips[0].keyframes[0].value = 0.3
        }),
        ("fade out", |p| p.tracks[0].clips[0].fade_out = r(1.0)),
        ("fade in", |p| p.tracks[0].clips[0].fade_in = r(1.0)),
        ("transition kind", |p| {
            p.tracks[0].clips[1].transition_in.as_mut().unwrap().kind = "wipe_left".into()
        }),
        ("transition length", |p| {
            p.tracks[0].clips[1]
                .transition_in
                .as_mut()
                .unwrap()
                .duration = r(0.5)
        }),
        ("title text", |p| {
            if let ClipSource::Text(t) = &mut p.tracks[1].clips[0].source {
                t.text = "Other".into()
            }
        }),
        ("title time", |p| p.tracks[1].clips[0].start = r(1.5)),
        ("caption word", |p| {
            p.captions[0].words[0].text = "new".into()
        }),
        ("clip gain", |p| p.tracks[2].clips[0].gain_db = -3.0),
        ("clip mute", |p| p.tracks[0].clips[0].mute = true),
        ("track mute", |p| p.tracks[2].muted = true),
        ("track gain", |p| p.tracks[2].gain_db = 2.0),
        ("track role", |p| p.tracks[2].role = Some("sfx".into())),
        ("ducking", |p| {
            p.metadata.insert("ducking".into(), "off".into());
        }),
        // Shows through the faded, shifted shot here; the far one covers it.
        ("background", |p| p.settings.background = "#336699".into()),
        ("title track hidden", |p| p.tracks[1].hidden = true),
        ("proxy recorded", |p| {
            p.assets.get_mut("a").unwrap().proxy = Some("proxy.mp4".into())
        }),
    ];
    std::fs::write(dir.join("proxy.mp4"), "proxy").unwrap();
    for (what, edit) in near_edits {
        let mut q = p.clone();
        edit(&mut q);
        assert_ne!(key(&q, &near), kn, "{what} left the key alone");
        assert_eq!(key(&q, &far), kf, "{what} at 0-8 s changed 40-43 s");
    }

    // Project-wide switches change both stretches.
    let global: &[Edit] = &[
        ("picture track hidden", |p| p.tracks[0].hidden = true),
        ("captions hidden", |p| p.captions[0].hidden = true),
        ("caption look", |p| p.captions[0].style.text.size *= 1.5),
        ("frame size", |p| p.settings.height = 1920),
        ("frame rate", |p| p.settings.fps = r(25.0)),
        ("loudness target", |p| p.settings.loudness_target = -20.0),
    ];
    for (what, edit) in global {
        let mut q = p.clone();
        edit(&mut q);
        assert_ne!(key(&q, &near), kn, "{what}");
        assert_ne!(key(&q, &far), kf, "{what}");
    }

    // Edits at 40 s, and things the picture does not depend on.
    let elsewhere: &[Edit] = &[
        ("far clip", |p| p.tracks[0].clips[2].opacity = 0.4),
        ("far caption", |p| p.captions[0].words[2].text = "x".into()),
        ("clip label", |p| {
            p.tracks[0].clips[0].label = Some("hook".into())
        }),
        ("plan", |p| p.plan = Some("a plan".into())),
        ("project name", |p| p.name = "renamed".into()),
        ("analysis", |p| {
            p.assets
                .get_mut("a")
                .unwrap()
                .analysis
                .insert("beats".into(), 1.into());
        }),
    ];
    for (what, edit) in elsewhere {
        let mut q = p.clone();
        edit(&mut q);
        assert_eq!(key(&q, &near), kn, "{what} changed the key");
    }

    // The request itself.
    for q in [
        request(dir, 0.0, 5.0),
        request(dir, 0.5, 6.0),
        RenderRequest {
            scale: 0.4,
            ..near.clone()
        },
        RenderRequest {
            loudnorm: false,
            ..near.clone()
        },
        RenderRequest {
            fonts_dir: None,
            ..near.clone()
        },
        RenderRequest {
            kind: Output::Frame,
            ..near.clone()
        },
        RenderRequest {
            kind: Output::Video {
                codec: Codec::H264,
                quality: Quality::High,
            },
            ..near.clone()
        },
    ] {
        assert_ne!(key(&p, &q), kn, "{q:?}");
    }

    // Files replaced on disk.
    for f in ["a.mp4", "b.mp4", "music.mp4", "look.cube", "fonts/one.ttf"] {
        let before = key(&p, &near);
        std::fs::write(dir.join(f), "different content").unwrap();
        assert_ne!(key(&p, &near), before, "{f} was replaced");
    }
    let before = key(&p, &near);
    std::fs::write(dir.join("far.mp4"), "different content").unwrap();
    assert_eq!(key(&p, &near), before);
    let mut q = p.clone();
    q.assets.get_mut("a").unwrap().proxy = Some("proxy.mp4".into());
    let with_proxy = key(&q, &near);
    std::fs::write(dir.join("proxy.mp4"), "remade proxy").unwrap();
    assert_ne!(key(&q, &near), with_proxy);
    // A proxy that is recorded but gone means the original is read.
    std::fs::remove_file(dir.join("proxy.mp4")).unwrap();
    assert_eq!(key(&q, &near), key(&p, &near));
    // Same size, other time.
    let f = std::fs::File::options()
        .write(true)
        .open(dir.join("a.mp4"))
        .unwrap();
    let before = key(&p, &near);
    f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000))
        .unwrap();
    assert_ne!(key(&p, &near), before);
}

/// Inside a transition both shots are on screen, so an edit to either counts,
/// whichever side of the cut the frame is on.
#[test]
fn a_frame_in_a_transition_depends_on_both_neighbours() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path());
    let still = |p: &Project, t: f64| {
        let mut q = request(tmp.path(), t, t);
        q.kind = Output::Frame;
        render_key(p, &q).unwrap()
    };
    for i in [0, 1] {
        let mut q = p.clone();
        q.tracks[0].clips[i]
            .effects
            .push(Effect::Blur { radius: 2.0 });
        for t in [3.7, 4.3] {
            assert_ne!(still(&q, t), still(&p, t), "clip {i} at {t}");
        }
    }
    let mut q = p.clone();
    q.tracks[0].clips[1].opacity = 0.2;
    assert_eq!(still(&q, 1.0), still(&p, 1.0), "outside the transition");
}

/// Mean absolute difference between two pictures, 0-255.
fn difference(a: &Path, b: &Path) -> f64 {
    let raw = |f: &Path| {
        ffmpeg::run_stdout(
            &[
                "-v",
                "error",
                "-i",
                f.to_str().unwrap(),
                "-vf",
                "scale=160:90,format=rgb24",
                "-f",
                "rawvideo",
                "-",
            ]
            .map(String::from),
        )
        .unwrap()
    };
    let (x, y) = (raw(a), raw(b));
    assert_eq!(x.len(), y.len());
    x.iter()
        .zip(&y)
        .map(|(a, b)| a.abs_diff(*b) as f64)
        .sum::<f64>()
        / x.len() as f64
}

#[test]
fn frames_and_sheets_are_reused_until_what_they_show_changes() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut p = Project::new("reuse", Settings::preset(Aspect::Landscape));
    p.settings.width = 640;
    p.settings.height = 360;
    let f = dir.join("src.mp4");
    generate_test_clip(&f, 8.0, 640, 360, "testsrc", 440).unwrap();
    let mut a = probe(&f).unwrap();
    a.id = "a".into();
    p.assets.insert("a".into(), a);
    for i in 0..7 {
        let s = i as f64;
        p.tracks[0].clips.push(Clip::media("a", r(s), r(s), r(1.0)));
    }
    let times: Vec<Rational> = (0..7).map(|i| r(i as f64 + 0.5)).collect();
    let frames = || {
        std::fs::read_dir(cache::dir(dir))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("frame-"))
            .count()
    };

    let one = cached_frame(&p, dir, r(2.5), 1.0, None).unwrap();
    assert!(!one.hit);
    assert!(cached_frame(&p, dir, r(2.5), 1.0, None).unwrap().hit);
    // The same moment written as a rounded decimal, and a time inside the frame.
    for t in [2.4996, 2.51, 2.5333 - 0.002] {
        assert_eq!(
            cached_frame(&p, dir, r(t), 1.0, None).unwrap().path,
            one.path
        );
    }
    assert_ne!(
        cached_frame(&p, dir, r(2.5333), 1.0, None).unwrap().path,
        one.path
    );

    let before = frames();
    let sheet = cached_sheet(&p, dir, &times, None).unwrap();
    assert!(!sheet.hit);
    assert_eq!(frames(), before + 7);
    assert!(cached_sheet(&p, dir, &times, None).unwrap().hit);
    // Frames made many at a time are the frames made one at a time.
    let cells = cached_frames(&p, dir, &times, 0.5625, None).unwrap();
    assert!(cells.iter().all(|c| c.hit));
    for (c, t) in cells.iter().zip(&times) {
        let alone = dir.join("alone.jpg");
        render_frame(&p, dir, *t, &alone, 0.5625, None).unwrap();
        let d = difference(&c.path, &alone);
        assert!(d < 0.5, "at {}: {d}", t.as_f64());
    }

    // One clip changes: its frame is new and different, the others are reused.
    let mut q = p.clone();
    q.tracks[0].clips[2].opacity = 0.3;
    let edited = cached_frame(&q, dir, r(2.5), 1.0, None).unwrap();
    assert!(!edited.hit);
    assert!(difference(&edited.path, &one.path) > 10.0);
    let before = frames();
    assert!(!cached_sheet(&q, dir, &times, None).unwrap().hit);
    assert_eq!(frames(), before + 1);
    // Undone: everything is still there.
    assert!(cached_frame(&p, dir, r(2.5), 1.0, None).unwrap().hit);
    assert!(cached_sheet(&p, dir, &times, None).unwrap().hit);

    // The source file is replaced: nothing old is served.
    generate_test_clip(&f, 8.0, 640, 360, "gradient", 440).unwrap();
    let fresh = cached_frame(&p, dir, r(2.5), 1.0, None).unwrap();
    assert!(!fresh.hit);
    assert!(difference(&fresh.path, &one.path) > 10.0);
    // Nothing temporary is left behind.
    for d in [cache::dir(dir), dir.join(".cinemind/tmp")] {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            assert!(
                cache::dir(dir).join(&n).exists() && !n.contains("part"),
                "{n}"
            );
        }
    }
}

/// One unreadable shot fails its own frame, not a half-made sheet.
#[test]
fn a_missing_source_is_reported_and_not_cached() {
    if tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Project::new("gone", Settings::preset(Aspect::Landscape));
    for i in 0..5i64 {
        let c = ClipSource::Color {
            color: format!("#2040{i}0"),
        };
        p.tracks[0].clips.push(Clip::with_source(
            c,
            Rational::from_secs(i),
            Rational::from_secs(1),
        ));
    }
    let mut a = asset(tmp.path(), "a", AssetKind::Video);
    a.path = "gone.mp4".into();
    p.assets.insert("a".into(), a);
    p.tracks[0]
        .clips
        .push(Clip::media("a", r(0.0), r(5.0), r(1.0)));
    let times: Vec<Rational> = (0..6).map(|i| r(i as f64 + 0.5)).collect();
    let e = cached_sheet(&p, tmp.path(), &times, None).unwrap_err();
    assert!(e.to_string().contains("gone.mp4"), "{e}");
    // The good frames were kept, so the retry has only the bad one left.
    let kept = cached_frames(&p, tmp.path(), &times[..5], 0.1875, None).unwrap();
    assert!(kept.iter().all(|c| c.hit));
}
