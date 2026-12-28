//! Tools for talking-head reels: things that happen on a spoken word. A sound,
//! a punch-in, a screen shared with the speaker, and cuts that do not jump.
//!
//! Each tool works out its whole change on a copy of the project and applies it
//! as one operation, so it is one undo step.

use crate::args::*;
use crate::studio::{Studio, Workspace};
use crate::tools::{add_asset, out, read_asset, source_to_timeline, transcript_words, Out};
use cm_core::*;
use cm_media::sfx;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Label of sounds placed by `auto`, so running it again replaces them.
const AUTO: &str = "sfx: auto";

/// A copy of the project that remembers the operations done to it.
struct Draft {
    p: Project,
    ops: Vec<Operation>,
}

impl Draft {
    fn new(ws: &Workspace) -> Self {
        Draft {
            p: ws.project.clone(),
            ops: vec![],
        }
    }
    fn go(&mut self, op: Operation) -> R<()> {
        op.apply(&mut self.p).map_err(|e| e.to_string())?;
        self.ops.push(op);
        Ok(())
    }
    /// A track of `kind` that is free during `[a, b)`, added if there is none.
    fn free_track(&mut self, kind: TrackKind, name: &str, a: Rational, b: Rational) -> R<Id> {
        let role = (kind == TrackKind::Audio).then_some("sfx");
        if let Some(t) = self.p.tracks.iter().find(|t| {
            t.kind == kind
                && !t.locked
                && !t.hidden
                && !t.muted
                && (role.is_none() || t.role.as_deref() == role)
                && t.clips.iter().all(|c| c.end() <= a || c.start >= b)
        }) {
            return Ok(t.id.clone());
        }
        let mut t = Track::new(kind, name);
        if let Some(r) = role {
            t.role = Some(r.into());
        }
        let id = t.id.clone();
        let index = self.p.tracks.len();
        self.go(Operation::AddTrack { track: t, index })?;
        Ok(id)
    }
    fn commit(self, st: &Studio, label: &str) -> R<()> {
        if self.ops.is_empty() {
            return Ok(());
        }
        st.apply(Operation::Batch {
            label: label.into(),
            ops: self.ops,
        })
    }
}

fn plain(w: &str) -> String {
    w.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// When a word (or short phrase) is said, in timeline time. Captions are read
/// first because they may have been corrected, then transcripts.
fn when_said(p: &Project, phrase: &str, nth: usize) -> R<Rational> {
    let want: Vec<String> = phrase
        .split_whitespace()
        .map(plain)
        .filter(|w| !w.is_empty())
        .collect();
    if want.is_empty() {
        return Err("'on_word' is empty".into());
    }
    let mut said: Vec<(Rational, String)> = p
        .captions
        .iter()
        .flat_map(|c| &c.words)
        .map(|w| (w.start, plain(&w.text)))
        .collect();
    if said.is_empty() {
        for a in p.assets.values() {
            for w in transcript_words(a) {
                for (at, _) in source_to_timeline(p, &a.id, w.start, w.end) {
                    said.push((at, plain(&w.text)));
                }
            }
        }
    }
    if said.is_empty() {
        return Err("no words to look in yet: run analyze_transcribe on the speech, or give 'at' in seconds".into());
    }
    said.sort_by_key(|w| w.0);
    let hits: Vec<Rational> = said
        .windows(want.len())
        .filter(|w| w.iter().zip(&want).all(|(a, b)| a.1 == *b))
        .map(|w| w[0].0)
        .collect();
    hits.get(nth.max(1) - 1).copied().ok_or_else(|| {
        format!(
            "\"{phrase}\" is said {} time(s) on the timeline, not {}",
            hits.len(),
            nth.max(1)
        )
    })
}

/// The moment a call is about: `at`, or when `on_word` is said.
fn cue(p: &Project, v: &Value) -> R<Rational> {
    let at = match (t(v, "at")?, s(v, "on_word")) {
        (Some(at), _) => at,
        (None, Some(w)) => when_said(p, w, f(v, "nth").unwrap_or(1.0) as usize)?,
        _ => return Err("give 'at' (seconds) or 'on_word' (a word that is said)".into()),
    };
    if at < Rational::ZERO {
        return Err("'at' can't be before the start".into());
    }
    Ok(at)
}

fn secs(x: f64) -> Rational {
    Rational::from_secs_f64(x)
}

// ---------- sound effects ----------

/// Where downloaded recordings are kept, for every project of this person.
fn library() -> Option<PathBuf> {
    home::var("SOUNDS")
        .map(PathBuf::from)
        .or_else(|| home::user_file("sounds"))
}

/// The recordings of a sound that have been downloaded.
fn recorded(name: &str) -> Vec<(&'static sfx::Recording, PathBuf)> {
    let (Some(dir), Some(snd)) = (library(), sfx::sound(name)) else {
        return vec![];
    };
    snd.recordings
        .iter()
        .map(|r| (r, dir.join(format!("{name}-{}.wav", r.id))))
        .filter(|(_, p)| p.is_file())
        .collect()
}

fn known(name: &str) -> R<&'static sfx::Sound> {
    sfx::sound(name).ok_or_else(|| {
        let all: Vec<_> = sfx::SOUNDS.iter().map(|s| s.name).collect();
        format!("no sound '{name}'. There are: {}", all.join(", "))
    })
}

/// Sounds for people and agents to choose from.
pub(crate) fn sound_list() -> Value {
    sfx::SOUNDS
        .iter()
        .map(|s| {
            json!({"name": s.name, "use": s.usage, "real": recorded(s.name).len(), "of": s.recordings.len()})
        })
        .collect()
}

fn cc0(author: Option<&str>, page: Option<String>, provider: &str) -> License {
    License {
        id: "CC0-1.0".into(),
        source_url: page,
        author: author.map(String::from),
        attribution: None,
        provider: Some(provider.into()),
        fetched_at: None,
        commercial_ok: true,
        requires_attribution: false,
    }
}

pub(crate) fn audio_get_sounds(st: &Studio, v: &Value) -> R<Out> {
    let dir = library().ok_or("no home folder to keep sounds in; set RUSTCUT_SOUNDS")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let names = strs(v, "sounds");
    for n in &names {
        known(n)?;
    }
    let want: Vec<(&sfx::Sound, &sfx::Recording)> = sfx::SOUNDS
        .iter()
        .filter(|s| names.is_empty() || names.iter().any(|n| n == s.name))
        .flat_map(|s| s.recordings.iter().map(move |r| (s, r)))
        .filter(|(s, r)| !dir.join(format!("{}-{}.wav", s.name, r.id)).is_file())
        .collect();
    let got = cm_media::in_parallel(&want, |(s, r)| -> R<()> {
        let mp3 = dir.join(format!("{}-{}.mp3", s.name, r.id));
        cm_assets::download(&r.url(), &mp3)?;
        let wave = sfx::decode(&mp3).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&mp3);
        let cut = sfx::trim(s.name, &wave?).ok_or_else(|| format!("{} is silent", r.title))?;
        let wav = dir.join(format!("{}-{}.wav", s.name, r.id));
        sfx::write_wav(&wav, &cut).map_err(|e| e.to_string())
    });
    let (mut ok, mut errors) = (0, vec![]);
    for ((s, r), g) in want.iter().zip(got) {
        match g {
            Ok(()) => {
                ok += 1;
                cm_assets::record(
                    &dir.join("licenses.json"),
                    &dir.join(format!("{}-{}.wav", s.name, r.id)),
                    r.title,
                    &r.id.to_string(),
                    &cc0(Some(r.author), Some(r.page()), "freesound"),
                )?;
            }
            Err(e) => errors.push(format!("{} ({}): {e}", s.name, r.title)),
        }
    }
    if ok == 0 && !errors.is_empty() {
        return Err(format!(
            "no sounds could be downloaded: {}",
            errors.join("; ")
        ));
    }
    st.changed("sounds");
    out(
        if want.is_empty() {
            "All the real sounds are already here".to_string()
        } else {
            format!(
                "{ok} real sounds downloaded{}",
                if errors.is_empty() {
                    String::new()
                } else {
                    format!(", {} failed", errors.len())
                }
            )
        },
        json!({"downloaded": ok, "errors": errors, "folder": dir, "sounds": sound_list()}),
    )
}

/// The project's copy of a sound, made the first time it is used: a real
/// recording when there is one, else the stand-in. Also: where its loudest
/// moment is, and whether it is real.
fn sound_asset(st: &Studio, name: &str, variant: u32) -> R<(Id, f64, bool)> {
    let snd = known(name)?;
    let real = recorded(name);
    let (cm, dir) = st.with(|ws| Ok((ws.cm_dir(), ws.dir.clone())))?;
    let pick = (!real.is_empty()).then(|| &real[variant as usize % real.len()]);
    let (rel, wave, license) = match pick {
        Some((r, file)) => (
            format!("sfx/{name}-{}.wav", r.id),
            sfx::decode(file).map_err(|e| e.to_string())?,
            cc0(Some(r.author), Some(r.page()), "freesound"),
        ),
        None => (
            format!("sfx/{name}-built-in-{}.wav", variant % sfx::VARIANTS + 1),
            sfx::synth(name, variant).ok_or_else(|| {
                format!(
                    "'{}' exists only as a recording: run audio_get_sounds first",
                    snd.name
                )
            })?,
            cc0(None, None, "RustCut built-in"),
        ),
    };
    let peak = sfx::peak(name, &wave);
    let path = dir.join(&rel);
    if !path.exists() {
        std::fs::create_dir_all(dir.join("sfx")).map_err(|e| e.to_string())?;
        sfx::write_wav(&path, &wave).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some((r, _)) = pick {
            cm_assets::record(
                &dir.join("licenses.json"),
                &path,
                r.title,
                &r.id.to_string(),
                &license,
            )?;
        }
    }
    let have = st.with(|ws| {
        Ok(ws
            .project
            .assets
            .values()
            .find(|a| a.path == rel)
            .map(|a| a.id.clone()))
    })?;
    if let Some(id) = have {
        return Ok((id, peak, pick.is_some()));
    }
    let asset = read_asset(&path, Some(license), &cm, &dir)?;
    let id = asset.id.clone();
    add_asset(st, &path, asset, &cm)?;
    Ok((id, peak, pick.is_some()))
}

struct Hit {
    at: Rational,
    sound: &'static str,
    why: String,
}

/// What is worth a sound in this edit, at most one per moment.
fn events(p: &Project) -> Vec<Hit> {
    let mut v: Vec<Hit> = vec![];
    let end = p.duration();
    let mut texts: Vec<&Clip> = vec![];
    for tr in p.tracks.iter().filter(|t| !t.hidden) {
        for c in &tr.clips {
            if let ClipSource::Text(_) = c.source {
                texts.push(c);
                continue;
            }
            if tr.kind == TrackKind::Audio {
                continue;
            }
            if c.transition_in.as_ref().is_some_and(|x| {
                !matches!(x.kind.as_str(), "dissolve" | "fade_black" | "fade_white")
            }) {
                v.push(Hit {
                    at: c.start,
                    sound: "whoosh",
                    why: "transition".into(),
                });
            } else if tr.kind == TrackKind::Overlay {
                let still = c
                    .asset_id()
                    .and_then(|id| p.assets.get(id))
                    .is_some_and(|a| a.kind == AssetKind::Image);
                let sound = if still { "shutter" } else { "whoosh" };
                v.push(Hit {
                    at: c.start,
                    sound,
                    why: "picture on top".into(),
                });
            }
            // Fast zooms only: a slow push has nothing to hit.
            let mut ks: Vec<_> = c
                .keyframes
                .iter()
                .filter(|k| k.property == "scale")
                .collect();
            ks.sort_by_key(|k| k.time);
            for w in ks.windows(2) {
                if w[1].value - w[0].value >= 0.05 && (w[1].time - w[0].time).as_f64() <= 0.5 {
                    v.push(Hit {
                        at: c.start + w[1].time,
                        sound: "swish",
                        why: "punch-in".into(),
                    });
                }
            }
        }
    }
    texts.sort_by_key(|c| c.start);
    for c in texts {
        let ClipSource::Text(spec) = &c.source else {
            continue;
        };
        let said: Vec<String> = spec.text.split_whitespace().map(plain).collect();
        let asks = ["follow", "comment", "subscribe", "save", "link", "download"]
            .iter()
            .any(|w| said.iter().any(|x| x == w));
        let sound = if c.start.as_f64() < 1.0 {
            "impact"
        } else if spec.text.contains(['$', '€', '£']) && !recorded("cash").is_empty() {
            "cash"
        } else if asks && c.end().as_f64() > end.as_f64() * 0.7 {
            "ding"
        } else if spec.style.animation == TextAnimation::Typewriter {
            "typing"
        } else {
            "pop"
        };
        v.push(Hit {
            at: c.start,
            sound,
            why: format!("text \"{}\"", spec.text),
        });
    }
    // The stronger sound wins when two things happen together, and moments
    // are left silent in between so each one still means something.
    let rank = |s: &str| {
        [
            "impact", "cash", "ding", "typing", "shutter", "whoosh", "swish", "pop",
        ]
        .iter()
        .position(|x| *x == s)
    };
    v.sort_by(|a, b| rank(a.sound).cmp(&rank(b.sound)).then(a.at.cmp(&b.at)));
    let mut keep: Vec<Hit> = vec![];
    for h in v {
        // Small sounds on every zoom or label turn into a tic: give them room.
        let room = |k: &Hit| match h.sound == k.sound && matches!(h.sound, "swish" | "pop") {
            true => 8.0,
            false => 0.6,
        };
        if keep.iter().all(|k| (k.at - h.at).as_f64().abs() >= room(k)) {
            keep.push(h);
        }
    }
    keep.sort_by_key(|h| h.at);
    keep
}

pub(crate) fn audio_add_sfx(st: &Studio, v: &Value) -> R<Out> {
    let auto = b(v, "auto").unwrap_or(false);
    let extra = f(v, "gain_db");
    let hits = if auto {
        st.with(|ws| Ok(events(&ws.project)))?
    } else {
        let name = req_s(v, "sound")?;
        let snd = known(name)?;
        let at = st.with(|ws| cue(&ws.project, v))?;
        vec![Hit {
            at,
            sound: snd.name,
            why: s(v, "on_word").unwrap_or("asked").into(),
        }]
    };
    if hits.is_empty() {
        return Err("nothing to put a sound on: 'auto' looks for titles, moving transitions, punch-ins and pictures on top. Add some, or give 'sound' and 'at'".into());
    }
    let mut used = std::collections::HashMap::new();
    let mut ready = vec![];
    for h in &hits {
        let n = used.entry(h.sound).or_insert(0u32);
        // One by hand: vary with what is already there.
        let start = if auto {
            0
        } else {
            st.with(|ws| {
                Ok(ws
                    .project
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .filter(|c| {
                        c.label.as_deref().is_some_and(|l| l.starts_with("sfx"))
                            && c.asset_id()
                                .and_then(|i| ws.project.assets.get(i))
                                .is_some_and(|a| a.path.starts_with(&format!("sfx/{}-", h.sound)))
                    })
                    .count() as u32)
            })?
        };
        // One recording per kind in a pass, so the edit has one sound of its own.
        ready.push(sound_asset(st, h.sound, if auto { 0 } else { start + *n })?);
        *n += 1;
    }
    let mut d = st.with(|ws| Ok(Draft::new(ws)))?;
    if auto {
        let old: Vec<Id> =
            d.p.tracks
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| c.label.as_deref() == Some(AUTO))
                .map(|c| c.id.clone())
                .collect();
        for clip_id in old {
            d.go(Operation::RemoveClip { clip_id })?;
        }
    }
    let end = d.p.duration();
    let mut placed = vec![];
    for (h, (asset, peak, real)) in hits.iter().zip(ready) {
        let len =
            d.p.assets
                .get(&asset)
                .and_then(|a| a.duration)
                .unwrap_or(secs(0.1));
        // The loudest moment goes on the cue. Near the start, begin inside the sound.
        let first = h.at - secs(peak);
        let (start, skip) = if first < Rational::ZERO {
            (Rational::ZERO, Rational::ZERO - first)
        } else {
            (first, Rational::ZERO)
        };
        let mut dur = len - skip;
        // A tail must not make the video longer.
        if end.is_positive() && start < end {
            dur = dur.min(end - start);
        }
        if !dur.is_positive() {
            continue;
        }
        let mut c = Clip::media(asset, skip, start, dur);
        c.gain_db = extra.unwrap_or_else(|| sfx::sound(h.sound).map_or(-14.0, |s| s.gain_db));
        c.label = Some(if auto {
            AUTO.into()
        } else {
            format!("sfx: {}", h.sound)
        });
        let track_id = d.free_track(TrackKind::Audio, "Sound effects", start, start + dur)?;
        placed.push(json!({"clip_id": c.id, "sound": h.sound, "at": h.at.as_f64(), "for": h.why, "real": real}));
        d.go(Operation::InsertClip { track_id, clip: c })?;
    }
    d.commit(st, "add sound effects")?;
    let mut summary = match (&placed[..], &hits[..]) {
        ([_], [h]) => format!("{} at {:.2}s", h.sound, h.at.as_f64()),
        _ => format!("{} sound effects placed", placed.len()),
    };
    if placed.iter().any(|p| p["real"] == false) {
        summary.push_str(". Run audio_get_sounds once for real recordings");
    }
    let first = placed.first().map(|p| p["clip_id"].clone());
    out(summary, json!({"clip_id": first, "placed": placed}))
}

// ---------- punch-in ----------

pub(crate) fn fx_punch_in(st: &Studio, v: &Value) -> R<Out> {
    let zoom = f(v, "zoom").unwrap_or(1.15);
    if !(1.02..=2.0).contains(&zoom) {
        return Err("'zoom' must be 1.02 to 2.0 (1.1 is gentle, 1.25 is strong; past 2 the picture goes soft)".into());
    }
    let rise = secs(f(v, "rise").unwrap_or(0.2).clamp(0.0, 2.0));
    let hold = secs(f(v, "hold").unwrap_or(1.2).clamp(0.1, 60.0));
    let (clip, at) = st.with(|ws| {
        let p = &ws.project;
        let at = cue(p, v)?;
        let c = match s(v, "clip_id") {
            Some(id) => p.clip(id).ok_or_else(|| format!("no clip '{id}'"))?,
            None => p
                .main_track()
                .and_then(|t| t.clips.iter().find(|c| c.contains(at)))
                .ok_or_else(|| format!("no main clip at {:.2}s", at.as_f64()))?,
        };
        if !c.contains(at) {
            return Err(format!("{:.2}s is outside clip '{}'", at.as_f64(), c.id));
        }
        if c.asset_id().is_none() {
            return Err("punch in on a video or picture clip".into());
        }
        Ok((c.clone(), at))
    })?;
    let mut c = clip;
    let rest = c.transform.scale.max(1.0);
    let land = at - c.start;
    let (from, back) = ((land - rise).max(Rational::ZERO), land + hold);
    let done = back + secs(0.25);
    let key = |time, value, easing| Keyframe {
        property: "scale".into(),
        time,
        value,
        easing,
    };
    c.keyframes
        .retain(|k| k.property != "scale" || k.time < from || k.time > done);
    if land.is_positive() && rise.is_positive() {
        c.keyframes.push(key(from, rest, Easing::Linear));
    }
    c.keyframes.push(key(land, rest * zoom, Easing::EaseOut));
    // Held to the cut when there is no room to come back: the cut resets it.
    if done < c.duration {
        c.keyframes.push(key(back, rest * zoom, Easing::Linear));
        c.keyframes.push(key(done, rest, Easing::EaseInOut));
    }
    c.keyframes
        .sort_by(|a, b| a.property.cmp(&b.property).then(a.time.cmp(&b.time)));
    let id = c.id.clone();
    st.apply(Operation::Batch {
        label: "punch in".into(),
        ops: vec![Operation::UpdateClip { clip: c }],
    })?;
    out(
        format!("Punch-in to {:.0}% at {:.2}s", zoom * 100.0, at.as_f64()),
        json!({"clip_id": id, "at": at.as_f64()}),
    )
}

// ---------- split screen ----------

pub(crate) fn timeline_split_screen(st: &Studio, v: &Value) -> R<Out> {
    let asset_id = req_s(v, "asset_id")?;
    let mut d = st.with(|ws| Ok(Draft::new(ws)))?;
    let asset =
        d.p.assets
            .get(asset_id)
            .cloned()
            .ok_or_else(|| format!("no asset '{asset_id}'"))?;
    if asset.kind == AssetKind::Audio {
        return Err("split screen needs a picture or a video".into());
    }
    if asset
        .license
        .as_ref()
        .is_some_and(|l| l.id == crate::reference::REFERENCE_LICENSE)
    {
        return Err(format!(
            "'{}' is a reference video: study it, but don't put it in the edit",
            asset.name
        ));
    }
    let fps = d.p.settings.fps;
    let a = cue(&d.p, v)?.snap_to_frame(fps);
    let source_in = t(v, "source_in")?.unwrap_or(Rational::ZERO);
    let main = d.p.main_track().cloned().ok_or("no main track")?;
    if main.end() <= a {
        return Err("the speaker's clip must be on the main track at that time".into());
    }
    let mut len = t(v, "duration")?
        .unwrap_or(Rational::from_secs(4))
        .min(main.end() - a);
    if let (AssetKind::Video, Some(have)) = (asset.kind, asset.duration) {
        len = len.min(have - source_in);
    }
    let len = len.snap_to_frame(fps);
    if len.as_f64() < 0.5 {
        return Err("less than half a second would be shown: give a longer 'duration' or an earlier 'source_in'".into());
    }
    let b = a + len;
    let (w, h) = (d.p.settings.width as f64, d.p.settings.height as f64);
    let tall = h > w;
    // Where the picture sits, and how far the speaker moves to make room.
    let (axis, sign, box_w, box_h, shift) = if tall {
        (
            "y",
            if s(v, "speaker") == Some("top") {
                1.0
            } else {
                -1.0
            },
            0.92,
            0.42,
            0.27,
        )
    } else {
        (
            "x",
            if s(v, "speaker") == Some("right") {
                -1.0
            } else {
                1.0
            },
            0.46,
            0.8,
            0.24,
        )
    };
    let (aw, ah) = (
        asset.width.unwrap_or(16) as f64,
        asset.height.unwrap_or(9) as f64,
    );
    // Fit::Fit makes it as large as the frame allows; scale that into the box.
    let fit = (w / aw).min(h / ah);
    let (fw, fh) = (aw * fit / w, ah * fit / h);
    let ramp = secs(0.3).min(secs(len.as_f64() / 4.0));
    let key = |time, value, easing| Keyframe {
        property: axis.into(),
        time,
        value,
        easing,
    };

    let mut moved = 0;
    for c in main.clips.iter().filter(|c| c.start < b && c.end() > a) {
        if c.keyframes.iter().any(|k| k.property == axis) {
            return Err(format!(
                "clip '{}' already moves here; clear its '{axis}' keyframes first",
                c.id
            ));
        }
        let mut c = c.clone();
        let rest = if tall { c.transform.y } else { c.transform.x };
        let away = rest - sign * shift;
        let (s0, e0) = (a - c.start, b - c.start);
        if s0 > Rational::ZERO {
            c.keyframes.push(key(s0, rest, Easing::Linear));
            c.keyframes.push(key(s0 + ramp, away, Easing::EaseOut));
        } else {
            c.keyframes.push(key(Rational::ZERO, away, Easing::Linear));
        }
        if e0 <= c.duration {
            c.keyframes.push(key(e0 - ramp, away, Easing::Linear));
            c.keyframes.push(key(e0, rest, Easing::EaseInOut));
        }
        d.go(Operation::UpdateClip { clip: c })?;
        moved += 1;
    }
    let mut card = Clip::media(asset_id, source_in, a, len);
    card.fit = Fit::Fit;
    card.mute = true;
    card.label = Some("split screen".into());
    card.transform.scale = (box_w / fw).min(box_h / fh);
    let home = sign * if tall { 0.25 } else { 0.24 };
    let off = sign * 0.95;
    if tall {
        card.transform.y = home
    } else {
        card.transform.x = home
    }
    card.keyframes = vec![
        key(Rational::ZERO, off, Easing::Linear),
        key(ramp, home, Easing::EaseOut),
        key(len - ramp, home, Easing::Linear),
        key(len, off, Easing::EaseIn),
    ];
    let id = card.id.clone();
    let track_id = d.free_track(TrackKind::Overlay, "Overlay", a, b)?;
    d.go(Operation::InsertClip {
        track_id: track_id.clone(),
        clip: card,
    })?;
    d.commit(st, "split screen")?;
    out(
        format!(
            "Split screen with {} at {:.2}s for {:.1}s",
            asset.name,
            a.as_f64(),
            len.as_f64()
        ),
        json!({"clip_id": id, "track_id": track_id, "start": a.as_f64(), "duration": len.as_f64(), "speaker_clips": moved}),
    )
}

// ---------- jump cuts ----------

/// Main-track cuts inside one recording: same source on both sides, no
/// transition, and nothing on top hiding them. Returns the incoming clips.
fn jump_cuts(p: &Project) -> Vec<Clip> {
    let Some(main) = p.main_track() else {
        return vec![];
    };
    main.clips
        .windows(2)
        .filter(|w| {
            w[0].asset_id().is_some()
                && w[0].asset_id() == w[1].asset_id()
                && w[0].end() == w[1].start
                && w[1].transition_in.is_none()
                && !p
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Overlay && !t.hidden)
                    .flat_map(|t| &t.clips)
                    .any(|o| {
                        o.label.as_deref() != Some("split screen")
                            && o.start < w[1].start
                            && o.end() > w[1].start
                    })
        })
        .map(|w| w[1].clone())
        .collect()
}

pub(crate) fn timeline_hide_jump_cuts(st: &Studio, v: &Value) -> R<Out> {
    let mut d = st.with(|ws| Ok(Draft::new(ws)))?;
    let only = strs(v, "clip_ids");
    let cuts: Vec<Clip> = jump_cuts(&d.p)
        .into_iter()
        .filter(|c| only.is_empty() || only.contains(&c.id))
        .collect();
    if cuts.is_empty() {
        return Err("no jump cuts found: that is a main-track cut between two parts of the same recording, with nothing covering it".into());
    }
    let cover = strs(v, "cover_asset_ids");
    let mut done = vec![];
    if cover.is_empty() {
        // Change the framing on every other piece, so a cut looks meant.
        let zoom = f(v, "zoom").unwrap_or(1.12);
        if !(1.05..=1.6).contains(&zoom) {
            return Err("'zoom' must be 1.05 to 1.6: less still looks like a mistake".into());
        }
        let main: Vec<Clip> =
            d.p.main_track()
                .map(|t| t.clips.clone())
                .unwrap_or_default();
        let mut tight = false;
        for c in main {
            tight = cuts.iter().any(|x| x.id == c.id) && !tight;
            if !tight
                || c.keyframes.iter().any(|k| k.property == "scale")
                || c.transform.scale > 1.04
            {
                continue;
            }
            let mut c = c;
            // Grow around the focus point (the face, after analyze_reframe).
            let [fx, fy] = c.transform.focus;
            c.transform.scale = zoom;
            c.transform.x += (fx - 0.5) * (1.0 - zoom);
            c.transform.y += (fy - 0.5) * (1.0 - zoom);
            done.push(c.id.clone());
            d.go(Operation::UpdateClip { clip: c })?;
        }
    } else {
        let fps = d.p.settings.fps;
        let end = d.p.duration();
        for (i, c) in cuts.iter().enumerate() {
            let id = &cover[i % cover.len()];
            let asset =
                d.p.assets
                    .get(id)
                    .ok_or_else(|| format!("no asset '{id}'"))?;
            if asset.kind == AssetKind::Audio {
                return Err(format!("'{}' has no picture", asset.name));
            }
            if asset
                .license
                .as_ref()
                .is_some_and(|l| l.id == crate::reference::REFERENCE_LICENSE)
            {
                return Err(format!(
                    "'{}' is a reference video: study it, but don't put it in the edit",
                    asset.name
                ));
            }
            // On screen before the cut and after it, long enough to read.
            let a = (c.start - secs(0.5)).max(Rational::ZERO).snap_to_frame(fps);
            let mut b = (c.start + secs(1.3)).min(end).snap_to_frame(fps);
            if let (AssetKind::Video, Some(x)) = (asset.kind, asset.duration) {
                b = b.min(a + x);
            }
            if b <= c.start
                || done
                    .last()
                    .is_some_and(|e: &String| d.p.clip(e).is_some_and(|k| k.end() > a))
            {
                continue;
            }
            let mut o = Clip::media(id.clone(), Rational::ZERO, a, b - a);
            o.mute = true;
            o.label = Some("covers a cut".into());
            let track_id = d.free_track(TrackKind::Overlay, "Overlay", a, b)?;
            done.push(o.id.clone());
            d.go(Operation::InsertClip { track_id, clip: o })?;
        }
    }
    if done.is_empty() {
        return Err("jump cuts found, but the pieces after them already zoom or are too short to cover. Give cover_asset_ids to lay B-roll over the cuts".into());
    }
    d.commit(st, "hide jump cuts")?;
    out(
        format!(
            "{} jump cut{} found, {} {}",
            cuts.len(),
            if cuts.len() == 1 { "" } else { "s" },
            done.len(),
            if cover.is_empty() {
                "framed tighter"
            } else {
                "covered"
            }
        ),
        json!({"cuts": cuts.iter().map(|c| c.start.as_f64()).collect::<Vec<_>>(), "clip_ids": done}),
    )
}
