//! Property tests: every edit is exactly invertible and never leaves
//! overlapping clips on a track.

use cm_core::*;
use proptest::prelude::*;

fn r(s: f64) -> Rational {
    Rational::from_secs_f64(s)
}

fn base_project() -> Project {
    let mut p = Project::new("t", Settings::preset(Aspect::Landscape));
    for i in 0..3 {
        let a = Asset {
            id: format!("a{i}"),
            name: format!("clip{i}.mp4"),
            kind: AssetKind::Video,
            path: format!("clip{i}.mp4"),
            duration: Some(Rational::from_secs(20)),
            width: Some(1920),
            height: Some(1080),
            fps: Some(Rational::from_secs(30)),
            has_audio: true,
            has_video: true,
            proxy: None,
            license: None,
            analysis: Default::default(),
        };
        Operation::AddAsset { asset: a }.apply(&mut p).unwrap();
    }
    let main = p.tracks[0].id.clone();
    for i in 0..3 {
        let c = Clip::media(
            format!("a{i}"),
            Rational::from_secs(1),
            Rational::from_secs(4 * i),
            Rational::from_secs(4),
        );
        Operation::InsertClip {
            track_id: main.clone(),
            clip: c,
        }
        .apply(&mut p)
        .unwrap();
    }
    p
}

fn no_overlaps(p: &Project) -> bool {
    p.tracks
        .iter()
        .all(|t| t.clips.windows(2).all(|w| w[0].end() <= w[1].start))
}

#[derive(Debug, Clone)]
enum Act {
    Split(usize, f64),
    Ripple(usize),
    TrimStart(usize, f64, bool),
    TrimEnd(usize, f64, bool),
    Roll(usize, f64),
    Slide(usize, f64),
    Slip(usize, f64),
    Speed(usize, f64, bool),
    CloseGaps,
    Remove(f64, f64),
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        (0usize..6, 0.0f64..1.0).prop_map(|(i, f)| Act::Split(i, f)),
        (0usize..6).prop_map(Act::Ripple),
        (0usize..6, -1.0f64..2.0, any::<bool>()).prop_map(|(i, d, b)| Act::TrimStart(i, d, b)),
        (0usize..6, -1.0f64..2.0, any::<bool>()).prop_map(|(i, d, b)| Act::TrimEnd(i, d, b)),
        (0usize..6, -1.0f64..1.0).prop_map(|(i, d)| Act::Roll(i, d)),
        (0usize..6, -1.0f64..1.0).prop_map(|(i, d)| Act::Slide(i, d)),
        (0usize..6, -1.0f64..1.0).prop_map(|(i, d)| Act::Slip(i, d)),
        (0usize..6, 0.25f64..4.0, any::<bool>()).prop_map(|(i, s, b)| Act::Speed(i, s, b)),
        Just(Act::CloseGaps),
        (0.0f64..12.0, 0.0f64..2.0).prop_map(|(a, l)| Act::Remove(a, a + l)),
    ]
}

fn build(p: &Project, a: &Act) -> Option<Operation> {
    let clips: Vec<Clip> = p.tracks[0].clips.clone();
    let pick = |i: usize| clips.get(i % clips.len().max(1)).cloned();
    let res = match a {
        Act::Split(i, f) => {
            let c = pick(*i)?;
            edit::split(p, &c.id, c.start + r(c.duration.as_f64() * f)).map(|x| x.0)
        }
        Act::Ripple(i) => edit::ripple_delete(p, &pick(*i)?.id),
        Act::TrimStart(i, d, b) => edit::trim_start(p, &pick(*i)?.id, r(*d), *b),
        Act::TrimEnd(i, d, b) => edit::trim_end(p, &pick(*i)?.id, r(*d), *b),
        Act::Roll(i, d) => edit::roll(p, &pick(*i)?.id, r(*d)),
        Act::Slide(i, d) => edit::slide(p, &pick(*i)?.id, r(*d)),
        Act::Slip(i, d) => edit::slip(p, &pick(*i)?.id, r(*d)),
        Act::Speed(i, s, b) => edit::set_speed(p, &pick(*i)?.id, *s, *b),
        Act::CloseGaps => edit::close_gaps(p, &p.tracks[0].id),
        Act::Remove(a, b) => edit::remove_ranges(p, &[(r(*a), r(*b))]),
    };
    res.ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn edits_are_invertible_and_never_overlap(acts in prop::collection::vec(act(), 1..12)) {
        let mut p = base_project();
        let mut h = History::default();
        let mut snapshots = vec![p.clone()];
        for a in &acts {
            if let Some(op) = build(&p, a) {
                if h.apply(&mut p, op).is_ok() {
                    prop_assert!(no_overlaps(&p), "overlap after {:?}", a);
                    snapshots.push(p.clone());
                }
            }
        }
        // Undo everything: must return to each snapshot exactly.
        for snap in snapshots.iter().rev().skip(1) {
            h.undo(&mut p).unwrap();
            prop_assert_eq!(&p, snap);
        }
        // Redo everything: must reach the final state.
        while h.redo(&mut p).unwrap().is_some() {}
        prop_assert_eq!(&p, snapshots.last().unwrap());
    }
}

#[test]
fn split_keeps_source_continuous() {
    let p = base_project();
    let c = p.tracks[0].clips[0].clone();
    let (op, rid) = edit::split(&p, &c.id, Rational::from_secs(1)).unwrap();
    let mut p2 = p.clone();
    op.apply(&mut p2).unwrap();
    let right = p2.clip(&rid).unwrap();
    assert_eq!(right.source_in(), Rational::from_secs(2));
    assert_eq!(p2.clip(&c.id).unwrap().end(), right.start);
}

#[test]
fn overlap_is_rejected_with_actionable_error() {
    let mut p = base_project();
    let main = p.tracks[0].id.clone();
    let c = Clip::media(
        "a0",
        Rational::ZERO,
        Rational::from_secs(1),
        Rational::from_secs(2),
    );
    let err = Operation::InsertClip {
        track_id: main,
        clip: c,
    }
    .apply(&mut p)
    .unwrap_err();
    assert!(err.to_string().contains("ripple insert"), "{err}");
}

#[test]
fn batch_rolls_back_on_failure() {
    let mut p = base_project();
    let before = p.clone();
    let good = edit::close_gaps(&p, &p.tracks[0].id.clone()).unwrap();
    let bad = Operation::RemoveClip {
        clip_id: "nope".into(),
    };
    let r = Operation::Batch {
        label: "x".into(),
        ops: vec![good, bad],
    }
    .apply(&mut p);
    assert!(r.is_err());
    assert_eq!(p, before);
}

/// Every kind of operation in one failing batch, with nested batches that
/// succeed and that fail: the project must come back exactly, order included.
#[test]
fn a_failed_batch_restores_everything_it_touched() {
    let mut p = base_project();
    let mk = |id: &str| Marker {
        id: id.into(),
        time: Rational::from_secs(1),
        label: id.into(),
        color: None,
    };
    for id in ["m1", "m2", "m3"] {
        Operation::AddMarker { marker: mk(id) }
            .apply(&mut p)
            .unwrap();
    }
    let cap = |id: &str| CaptionTrack {
        id: id.into(),
        name: id.into(),
        words: vec![],
        style: CaptionStyle::default(),
        hidden: false,
    };
    for id in ["c1", "c2"] {
        Operation::SetCaptions { captions: cap(id) }
            .apply(&mut p)
            .unwrap();
    }
    let before = p.clone();
    let mut renamed = p.assets["a0"].clone();
    renamed.name = "renamed".into();
    let mut extra = renamed.clone();
    extra.id = "extra".into();
    let clip = p.tracks[0].clips[0].id.clone();
    let settings = Settings::preset(Aspect::Vertical);
    let bad = Operation::RemoveClip {
        clip_id: "nope".into(),
    };
    let work = vec![
        Operation::UpdateAsset { asset: renamed },
        Operation::AddAsset { asset: extra },
        Operation::RemoveMarker {
            marker_id: "m1".into(),
        },
        Operation::RemoveCaptions {
            captions_id: "c1".into(),
        },
        Operation::SetSettings { settings },
        Operation::SetPlan {
            plan: Some("x".into()),
        },
        Operation::SetName { name: "x".into() },
        Operation::SetMetadata {
            key: "k".into(),
            value: Some("v".into()),
        },
        Operation::RemoveClip { clip_id: clip },
        Operation::RemoveTrack {
            track_id: p.tracks[1].id.clone(),
        },
    ];
    let batch = |ops: Vec<Operation>| Operation::Batch {
        label: "b".into(),
        ops,
    };
    let fail_flat = batch([work.clone(), vec![bad.clone()]].concat());
    let fail_after = batch(vec![batch(work.clone()), bad.clone()]);
    let fail_inside = batch(vec![batch([work.clone(), vec![bad]].concat())]);
    for op in [fail_flat, fail_after, fail_inside] {
        assert!(op.apply(&mut p).is_err());
        assert_eq!(p, before);
    }
    let inv = batch(work).apply(&mut p).unwrap();
    assert_ne!(p, before);
    inv.apply(&mut p).unwrap();
    assert_eq!(p.assets, before.assets);
    assert_eq!(p.tracks, before.tracks);
}

#[test]
fn ripple_insert_inside_a_clip_splits_it_and_pushes_the_rest() {
    let p = base_project();
    let main = p.tracks[0].id.clone();
    for at in [1.0, 2.5, 5.5] {
        let c = Clip::media("a1", Rational::ZERO, r(at), Rational::from_secs(2));
        let id = c.id.clone();
        let mut q = p.clone();
        let inv = edit::ripple_insert(&p, &main, c)
            .and_then(|op| op.apply(&mut q))
            .unwrap();
        assert!(no_overlaps(&q));
        assert_eq!(q.tracks[0].clips.len(), 5);
        assert_eq!(q.tracks[0].end(), Rational::from_secs(14), "insert at {at}");
        assert!(q.clip(&id).is_some());
        inv.apply(&mut q).unwrap();
        assert_eq!(q, p);
    }
    let mut locked = p.clone();
    locked.tracks[0].locked = true;
    let c = Clip::media("a1", Rational::ZERO, r(1.0), Rational::from_secs(2));
    assert_eq!(
        edit::ripple_insert(&locked, &main, c).unwrap_err(),
        OpError::Locked(main)
    );
}

#[test]
fn save_load_roundtrip_identical_hash() {
    let p = base_project();
    let dir = std::env::temp_dir().join(format!("cm-test-{}", p.id));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.cinemind.json");
    save(&p, &f).unwrap();
    let q = load(&f).unwrap();
    assert_eq!(p.content_hash(), q.content_hash());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn hash_ignores_map_insertion_order_and_sees_every_change() {
    let mut a = base_project();
    let mut b = a.clone();
    for (k, v) in [("x", "1"), ("y", "2"), ("z", "3")] {
        a.metadata.insert(k.into(), v.into());
    }
    for (k, v) in [("z", "3"), ("x", "1"), ("y", "2")] {
        b.metadata.insert(k.into(), v.into());
    }
    let an = |p: &mut Project, s: &str| {
        let v = serde_json::from_str(s).unwrap();
        p.assets
            .get_mut("a0")
            .unwrap()
            .analysis
            .insert("k".into(), v);
    };
    an(&mut a, r#"{"one":1,"two":[2.5]}"#);
    an(&mut b, r#"{"two":[2.5],"one":1}"#);
    assert_eq!(a.content_hash(), b.content_hash());
    b.tracks[0].clips[0].opacity = 0.5;
    assert_ne!(a.content_hash(), b.content_hash());
}

#[test]
fn loads_the_indented_files_older_versions_wrote() {
    let p = base_project();
    let dir = std::env::temp_dir().join(format!("cm-test-old-{}", p.id));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.cinemind.json");
    std::fs::write(&f, serde_json::to_string_pretty(&p).unwrap()).unwrap();
    assert_eq!(load(&f).unwrap(), p);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn schema_generates() {
    let s = project_schema();
    assert!(s.to_string().contains("Clip"));
    let o = operation_schema();
    assert!(o.to_string().contains("insert_clip"));
}
