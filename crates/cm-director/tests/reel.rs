//! Sounds, punch-ins, split screen and hidden jump cuts, on made-up media.
//! No network: the sound folder is empty, so the built-in stand-ins are used.
use cm_core::{Rational, TrackKind, Word};
use cm_director::{call, Studio};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

fn run(st: &Studio, tool: &str, args: Value) -> Value {
    call(st, tool, &args, "test")
        .unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
        .data
}

fn fails(st: &Studio, tool: &str, args: Value) -> String {
    match call(st, tool, &args, "test") {
        Ok(_) => panic!("{tool} {args} should fail"),
        Err(e) => e.to_string(),
    }
}

/// A vertical project: one recording cut into three pieces (0-2, 2-4, 4-6),
/// with a second between them removed, and a wide picture source.
fn studio(dir: &Path) -> (Arc<Studio>, Vec<String>, String) {
    std::env::set_var("RUSTCUT_SOUNDS", dir.join("no-sounds"));
    let talk = dir.join("talk.mp4");
    let wide = dir.join("wide.mp4");
    cm_media::generate_test_clip(&talk, 9.0, 270, 480, "testsrc2", 220).unwrap();
    cm_media::generate_test_clip(&wide, 5.0, 480, 270, "smptebars", 440).unwrap();
    let st = Studio::new(dir.to_path_buf());
    run(
        &st,
        "project_create",
        json!({"name": "Reel", "aspect": "9:16", "dir": dir.join("p")}),
    );
    run(&st, "assets_import", json!({"paths": [talk, wide]}));
    let id = |name: &str| {
        st.with(|ws| {
            Ok(ws
                .project
                .assets
                .values()
                .find(|a| a.name.contains(name))
                .unwrap()
                .id
                .clone())
        })
        .unwrap()
    };
    let (talk, wide) = (id("talk"), id("wide"));
    let mut clips = vec![];
    st.with_project(|p| {
        let track_id = p.main_track().unwrap().id.clone();
        for i in 0..3 {
            let c = cm_core::Clip::media(
                talk.clone(),
                Rational::from_secs(i * 3),
                Rational::from_secs(i * 2),
                Rational::from_secs(2),
            );
            clips.push(c.id.clone());
            cm_core::Operation::InsertClip {
                track_id: track_id.clone(),
                clip: c,
            }
            .apply(p)
            .unwrap();
        }
        let said = |text: &str, at: f64| Word {
            text: text.into(),
            start: Rational::from_secs_f64(at),
            end: Rational::from_secs_f64(at + 0.4),
        };
        p.captions = vec![cm_core::CaptionTrack {
            id: "cap".into(),
            name: "Captions".into(),
            words: vec![
                said("Totally", 0.5),
                said("free,", 1.0),
                said("really", 3.0),
                said("FREE!", 3.5),
            ],
            style: Default::default(),
            hidden: false,
        }];
    });
    (st, clips, wide)
}

trait Edit {
    fn with_project(&self, f: impl FnOnce(&mut cm_core::Project));
}
impl Edit for Studio {
    fn with_project(&self, f: impl FnOnce(&mut cm_core::Project)) {
        f(&mut self.ws.lock().unwrap().as_mut().unwrap().project);
    }
}

fn clip(st: &Studio, id: &str) -> cm_core::Clip {
    st.with(|ws| Ok(ws.project.clip(id).unwrap().clone()))
        .unwrap()
}

#[test]
fn a_sound_lands_on_the_word_and_auto_replaces_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _, wide) = studio(dir.path());

    // The loudest moment of a whoosh is in its middle: it starts before the word.
    let r = run(
        &st,
        "audio_add_sfx",
        json!({"sound": "whoosh", "on_word": "free", "nth": 2}),
    );
    let c = clip(&st, r["clip_id"].as_str().unwrap());
    assert!(c.start < Rational::from_secs_f64(3.5) && c.start > Rational::from_secs(3));
    assert_eq!(r["placed"][0]["at"], 3.5);
    assert_eq!(r["placed"][0]["real"], false);

    // Two at once go on two tracks, under a role the mixer knows.
    run(&st, "audio_add_sfx", json!({"sound": "impact", "at": 3.5}));
    let tracks = || {
        st.with(|ws| {
            Ok(ws
                .project
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Audio && t.role.as_deref() == Some("sfx"))
                .map(|t| t.clips.len())
                .collect::<Vec<_>>())
        })
        .unwrap()
    };
    assert_eq!(tracks(), [1, 1]);

    // At the very start there is no room before the cue: begin inside the sound.
    let r = run(&st, "audio_add_sfx", json!({"sound": "riser", "at": 0.5}));
    let c = clip(&st, r["clip_id"].as_str().unwrap());
    assert!(
        c.start.is_zero() && (c.duration.as_f64() - 0.5).abs() < 0.02,
        "{:?}",
        c.duration
    );

    run(
        &st,
        "timeline_split_screen",
        json!({"asset_id": wide, "at": 2.0, "duration": 2}),
    );
    run(&st, "fx_punch_in", json!({"at": 5.0}));
    let count = || {
        st.with(|ws| Ok(ws.project.tracks.iter().flat_map(|t| &t.clips).count()))
            .unwrap()
    };
    let r = run(&st, "audio_add_sfx", json!({"auto": true}));
    let kinds: Vec<_> = r["placed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["sound"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["whoosh", "swish"]);
    let before = count();
    run(&st, "audio_add_sfx", json!({"auto": true}));
    assert_eq!(count(), before, "the second run replaced the first");
    let end = st.with(|ws| Ok(ws.project.duration())).unwrap();
    assert_eq!(end, Rational::from_secs(6), "no tail past the end");

    // One undo takes back the whole pass.
    run(&st, "project_undo", json!({}));
    run(&st, "project_undo", json!({}));
    assert_eq!(count(), before - 2);

    assert!(fails(&st, "audio_add_sfx", json!({"sound": "kazoo", "at": 1})).contains("impact"));
    assert!(
        fails(&st, "audio_add_sfx", json!({"sound": "cash", "at": 1})).contains("audio_get_sounds")
    );
    assert!(fails(
        &st,
        "audio_add_sfx",
        json!({"sound": "pop", "on_word": "banana"})
    )
    .contains("0 time"));
    assert!(fails(&st, "audio_add_sfx", json!({"sound": "pop"})).contains("on_word"));
}

#[test]
fn a_punch_in_lands_on_the_word_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let (st, clips, _) = studio(dir.path());
    run(
        &st,
        "fx_punch_in",
        json!({"on_word": "totally", "zoom": 1.2, "hold": 0.5}),
    );
    let c = clip(&st, &clips[0]);
    let scale: Vec<_> = c
        .keyframes
        .iter()
        .map(|k| (k.time.as_f64(), k.value))
        .collect();
    assert_eq!(scale.len(), 4, "{scale:?}");
    assert!((scale[1].0 - 0.5).abs() < 0.01 && scale[1].1 == 1.2);
    assert!(scale[3].0 < 2.0 && scale[3].1 == 1.0);
    // Again on the same word: replaced, not piled up.
    run(
        &st,
        "fx_punch_in",
        json!({"on_word": "totally", "zoom": 1.3, "hold": 0.5}),
    );
    assert_eq!(clip(&st, &clips[0]).keyframes.len(), 4);
    assert!(fails(&st, "fx_punch_in", json!({"at": 1, "zoom": 5})).contains("zoom"));
    assert!(fails(&st, "fx_punch_in", json!({"at": 60})).contains("no main clip"));
}

#[test]
fn a_split_screen_shows_both_and_puts_the_speaker_back() {
    let dir = tempfile::tempdir().unwrap();
    let (st, clips, wide) = studio(dir.path());
    let r = run(
        &st,
        "timeline_split_screen",
        json!({"asset_id": wide, "at": 1, "duration": 3}),
    );
    let card = clip(&st, r["clip_id"].as_str().unwrap());
    assert!(card.mute && card.transform.y < 0.0);
    // The first piece ends moved, the second starts moved and comes back.
    let y = |id: &str| {
        clip(&st, id)
            .keyframes
            .iter()
            .map(|k| k.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(y(&clips[0]), [0.0, 0.27]);
    assert_eq!(y(&clips[1]), [0.27, 0.27, 0.0][..].to_vec());
    assert!(y(&clips[2]).is_empty());
    assert!(fails(
        &st,
        "timeline_split_screen",
        json!({"asset_id": wide, "at": 1.5})
    )
    .contains("already moves"));
    run(&st, "project_undo", json!({}));
    assert!(y(&clips[0]).is_empty());
}

#[test]
fn jump_cuts_are_found_and_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let (st, clips, wide) = studio(dir.path());
    let r = run(&st, "timeline_hide_jump_cuts", json!({}));
    assert_eq!(r["cuts"], json!([2.0, 4.0]));
    let scales: Vec<_> = clips.iter().map(|c| clip(&st, c).transform.scale).collect();
    assert_eq!(scales, [1.0, 1.12, 1.0], "every other piece is tighter");
    run(&st, "project_undo", json!({}));

    // Pieces that already zoom are left alone, and it says so.
    run(&st, "fx_punch_in", json!({"at": 2.8, "hold": 0.3}));
    run(&st, "fx_punch_in", json!({"at": 4.8, "hold": 0.3}));
    let why = fails(&st, "timeline_hide_jump_cuts", json!({}));
    assert!(why.contains("already zoom"), "{why}");

    let r = run(
        &st,
        "timeline_hide_jump_cuts",
        json!({"cover_asset_ids": [wide]}),
    );
    let ids = r["clip_ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2);
    for (id, cut) in ids.iter().zip([2.0, 4.0]) {
        let c = clip(&st, id.as_str().unwrap());
        assert!(c.mute && c.start.as_f64() < cut && c.end().as_f64() > cut);
    }
    assert!(fails(&st, "timeline_hide_jump_cuts", json!({})).contains("no jump cuts"));
}

#[test]
fn caption_presets_are_checked_and_bring_their_case() {
    let dir = tempfile::tempdir().unwrap();
    let (st, _, _) = studio(dir.path());
    run(&st, "text_style_captions", json!({"preset": "layered"}));
    st.with(|ws| {
        let s = &ws.project.captions[0].style;
        assert_eq!((s.preset.as_str(), s.text.uppercase), ("layered", false));
        Ok(())
    })
    .unwrap();
    assert!(fails(&st, "text_style_captions", json!({"preset": "sparkly"})).contains("typewriter"));
}

/// A playbook that names a tool we don't have sends the agent down a dead end.
#[test]
fn skills_only_name_tools_that_exist() {
    let known: Vec<&str> = cm_director::tools::tools().iter().map(|t| t.name).collect();
    for s in cm_skills::load(None) {
        // Some carry a note in brackets, as in "fx_apply (denoise, zoom)".
        let mut in_note = false;
        for t in &s.tools {
            if !in_note {
                let name = t.split(' ').next().unwrap();
                assert!(known.contains(&name), "{} names '{t}'", s.name);
            }
            in_note = (in_note || t.contains('(')) && !t.contains(')');
        }
    }
}
