//! The director tool set: ~65 high-level, typed tools over the engine. This is
//! the only surface agents (MCP, in-app agent, CLI `call`) and the UI use.

use crate::args::*;
use crate::studio::{Studio, Workspace};
use cm_core::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Tool output: data for machines, a one-line summary for people, and an
/// optional image the agent should look at (frames, contact sheets).
#[derive(Debug, Clone)]
pub struct Out {
    pub summary: String,
    pub data: Value,
    pub image: Option<PathBuf>,
}

pub(crate) fn out(summary: impl Into<String>, data: Value) -> R<Out> {
    Ok(Out {
        summary: summary.into(),
        data,
        image: None,
    })
}

type Handler = fn(&Studio, &Value) -> R<Out>;

#[derive(Clone, Copy)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    pub run: Handler,
}

fn ms(t: Rational) -> f64 {
    (t.as_f64() * 1000.0).round() / 1000.0
}

// ---------- helpers ----------

fn track_for(ws: &Workspace, kind: TrackKind, explicit: Option<&str>) -> R<String> {
    if let Some(id) = explicit {
        return ws
            .project
            .track(id)
            .map(|t| t.id.clone())
            .ok_or_else(|| format!("no track '{id}'"));
    }
    ws.project
        .first_track_of(kind)
        .map(|t| t.id.clone())
        .ok_or_else(|| format!("no {kind:?} track; add one with timeline_add_track"))
}

fn ensure_track(st: &Studio, kind: TrackKind, name: &str) -> R<String> {
    if let Ok(id) = st.with(|ws| track_for(ws, kind, None)) {
        return Ok(id);
    }
    let t = Track::new(kind, name);
    let id = t.id.clone();
    let idx = st.with(|ws| Ok(ws.project.tracks.len()))?;
    st.apply(Operation::AddTrack {
        track: t,
        index: idx,
    })?;
    Ok(id)
}

/// Place a clip on `track` without overlap: ripple-insert or a fresh overlay track.
fn place_clip(st: &Studio, track_id: &str, clip: Clip, ripple: bool) -> R<String> {
    let cid = clip.id.clone();
    let op = st.with(|ws| {
        if ripple {
            edit::ripple_insert(&ws.project, track_id, clip.clone()).map_err(|e| e.to_string())
        } else {
            Ok(Operation::InsertClip {
                track_id: track_id.into(),
                clip: clip.clone(),
            })
        }
    })?;
    st.apply(op)?;
    Ok(cid)
}

/// Compact, UI- and agent-friendly view of a project (times in seconds).
pub fn summary_of(p: &Project) -> Value {
    let tracks: Vec<Value> = p
        .tracks
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "name": t.name, "kind": t.kind, "muted": t.muted, "locked": t.locked, "hidden": t.hidden, "gain_db": t.gain_db, "role": t.role,
                "clips": t.clips.iter().map(|c| {
                    let src = match &c.source {
                        ClipSource::Media { asset_id, source_in } => json!({"asset": asset_id, "name": p.assets.get(asset_id).map(|a| a.name.clone()), "in": ms(*source_in)}),
                        ClipSource::Text(tx) => json!({"text": tx.text, "position": tx.style.position, "animation": tx.style.animation}),
                        ClipSource::Color { color } => json!({"color": color}),
                    };
                    json!({
                        "id": c.id, "start": ms(c.start), "end": ms(c.end()), "duration": ms(c.duration), "source": src,
                        "speed": c.speed, "label": c.label, "fit": c.fit,
                        "effects": c.effects.iter().map(|e| serde_json::to_value(e).ok().and_then(|v| v.get("type").cloned())).collect::<Vec<_>>(),
                        "transition_in": c.transition_in.as_ref().map(|t| json!({"kind": t.kind, "duration": ms(t.duration)})),
                        "transform": if c.transform == Transform::default() { Value::Null } else { serde_json::to_value(&c.transform).unwrap() },
                        "keyframes": c.keyframes.len(),
                        "gain_db": c.gain_db, "mute": c.mute,
                    })
                }).collect::<Vec<_>>()
            })
        })
        .collect();
    json!({
        "name": p.name,
        "settings": {"width": p.settings.width, "height": p.settings.height, "fps": p.settings.fps.to_string(), "loudness_target": p.settings.loudness_target, "background": p.settings.background},
        "duration": ms(p.duration()),
        "brief": p.brief,
        "has_plan": p.plan.is_some(),
        "tracks": tracks,
        "captions": p.captions.iter().map(|c| json!({"id": c.id, "name": c.name, "words": c.words.len(), "preset": c.style.preset, "hidden": c.hidden})).collect::<Vec<_>>(),
        "markers": p.markers.iter().map(|m| json!({"time": ms(m.time), "label": m.label})).collect::<Vec<_>>(),
        "assets": p.assets.values().map(|a| json!({"id": a.id, "name": a.name, "kind": a.kind, "duration": a.duration.map(ms), "size": a.width.zip(a.height).map(|(w,h)| format!("{w}x{h}")), "has_audio": a.has_audio, "license": a.license.as_ref().map(|l| l.id.clone()), "path": a.path, "thumbnail": a.analysis.get("thumbnail"), "analysis": a.analysis.keys().collect::<Vec<_>>()})).collect::<Vec<_>>(),
    })
}

fn text_preset(name: &str, vertical: bool) -> TextStyle {
    let base = TextStyle::default();
    match name {
        "hook" => TextStyle {
            size: if vertical { 0.075 } else { 0.08 },
            uppercase: true,
            animation: TextAnimation::Pop,
            position: TextPosition::Top,
            outline: 4.0,
            highlight_color: Some("#FFD84D".into()),
            ..base
        },
        "title" => TextStyle {
            size: 0.085,
            uppercase: true,
            tracking: 6.0,
            animation: TextAnimation::Blur,
            position: TextPosition::Center,
            outline: 0.0,
            shadow: 2.0,
            ..base
        },
        "subtitle" => TextStyle {
            size: 0.045,
            bold: false,
            animation: TextAnimation::Fade,
            position: TextPosition::Bottom,
            ..base
        },
        "lower_third" => TextStyle {
            size: 0.042,
            animation: TextAnimation::SlideUp,
            position: TextPosition::LowerThird,
            outline: 0.0,
            box_color: Some("#0B0B0FCC".into()),
            ..base
        },
        "quote" => TextStyle {
            size: 0.055,
            italic: true,
            bold: false,
            animation: TextAnimation::Typewriter,
            position: TextPosition::Center,
            ..base
        },
        "cta" => TextStyle {
            size: 0.06,
            uppercase: true,
            animation: TextAnimation::Pop,
            position: TextPosition::Center,
            box_color: Some("#FF4D2ECC".into()),
            outline: 0.0,
            ..base
        },
        "chapter" => TextStyle {
            size: 0.05,
            uppercase: true,
            tracking: 10.0,
            bold: false,
            animation: TextAnimation::Fade,
            position: TextPosition::Center,
            outline: 0.0,
            ..base
        },
        "boxed" => TextStyle {
            size: 0.05,
            animation: TextAnimation::Pop,
            position: TextPosition::Center,
            box_color: Some("#000000B3".into()),
            outline: 0.0,
            ..base
        },
        _ => base,
    }
}

const TEXT_PRESETS: &[&str] = &[
    "hook",
    "title",
    "subtitle",
    "lower_third",
    "quote",
    "cta",
    "chapter",
    "boxed",
    "plain",
];

const CAPTION_PRESETS: &[&str] = &[
    "karaoke",
    "pop",
    "phrase",
    "bold_box",
    "keyword",
    "layered",
    "typewriter",
    "flip",
    "burst",
];

/// Switch captions to a preset, with the look it is drawn for.
fn set_caption_preset(style: &mut CaptionStyle, name: &str) -> R<()> {
    if !CAPTION_PRESETS.contains(&name) {
        return Err(format!(
            "no caption preset '{name}'. There are: {}",
            CAPTION_PRESETS.join(", ")
        ));
    }
    if matches!(name, "keyword" | "layered" | "typewriter") {
        style.text.uppercase = false;
    }
    if matches!(name, "flip" | "burst") {
        style.text.uppercase = true;
    }
    style.preset = name.into();
    Ok(())
}

fn apply_text_overrides(style: &mut TextStyle, v: &Value) -> R<()> {
    if let Some(p) = v.get("position") {
        style.position = match p {
            Value::String(s) => serde_json::from_value(json!(s)).map_err(|_| format!("position must be one of top, center, bottom, lower_third, caption_safe, or {{\"custom\":{{\"x\":0.5,\"y\":0.2}}}}; got {s}"))?,
            other => serde_json::from_value(other.clone()).map_err(|e| e.to_string())?,
        };
    }
    if let Some(a) = s(v, "animation") {
        style.animation = serde_json::from_value(json!(a))
            .map_err(|_| "animation: none, fade, pop, slide_up, typewriter, blur".to_string())?;
    }
    if let Some(c) = s(v, "color") {
        style.color = c.into();
    }
    if let Some(c) = s(v, "highlight_color") {
        style.highlight_color = Some(c.into());
    }
    if let Some(c) = s(v, "box_color") {
        style.box_color = Some(c.into());
    }
    if let Some(fnt) = s(v, "font") {
        style.font = fnt.into();
    }
    if let Some(x) = f(v, "size") {
        style.size = x.clamp(0.01, 0.3);
    }
    if let Some(x) = b(v, "uppercase") {
        style.uppercase = x;
    }
    if let Some(x) = f(v, "outline") {
        style.outline = x;
    }
    Ok(())
}

/// Timeline placements of an asset: (clip start, source_in, source_out, speed).
fn placements(p: &Project, asset_id: &str) -> Vec<(Rational, Rational, Rational, f64)> {
    p.tracks
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
        .filter(|c| c.asset_id() == Some(asset_id) && !c.reverse)
        .map(|c| (c.start, c.source_in(), c.source_out(), c.speed))
        .collect()
}

/// Map a source-time range of an asset to timeline ranges (via every clip that uses it).
pub(crate) fn source_to_timeline(
    p: &Project,
    asset_id: &str,
    a: f64,
    b: f64,
) -> Vec<(Rational, Rational)> {
    let mut v = vec![];
    for (start, si, so, sp) in placements(p, asset_id) {
        let lo = a.max(si.as_f64());
        let hi = b.min(so.as_f64());
        if hi > lo {
            let t0 = start.as_f64() + (lo - si.as_f64()) / sp;
            let t1 = start.as_f64() + (hi - si.as_f64()) / sp;
            v.push((Rational::from_secs_f64(t0), Rational::from_secs_f64(t1)));
        }
    }
    v
}

pub(crate) fn transcript_words(a: &Asset) -> Vec<cm_analysis::transcribe::TWord> {
    a.analysis
        .get("transcript")
        .and_then(|t| t.get("words"))
        .and_then(|w| serde_json::from_value(w.clone()).ok())
        .unwrap_or_default()
}

fn update_asset_analysis(st: &Studio, asset_id: &str, key: &str, value: Value) -> R<()> {
    let mut a = st.with(|ws| {
        ws.project
            .assets
            .get(asset_id)
            .cloned()
            .ok_or_else(|| format!("no asset '{asset_id}'"))
    })?;
    a.analysis.insert(key.into(), value);
    st.apply_untracked(Operation::UpdateAsset { asset: a })
}

/// Snap a clip's two edges to frames, not its start and length separately, so
/// neighbours placed on a non-frame grid (musical beats) share their boundary
/// frame exactly. Never shorter than one frame.
fn frame_span(start: Rational, duration: Rational, fps: Rational) -> (Rational, Rational) {
    let first = start.snap_to_frame(fps);
    let last = (start + duration).snap_to_frame(fps);
    let one = Rational::from_frames(1, fps);
    (first, if last > first { last - first } else { one })
}

/// A path from an agent or a shell. On Windows, MSYS and Git Bash spell `C:\x`
/// as `/c/x`; taken literally that becomes `C:\c\x`, so translate it.
pub fn native_path(p: &str) -> PathBuf {
    if cfg!(windows) {
        let b = p.as_bytes();
        if b.len() >= 2
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && (b.len() == 2 || b[2] == b'/')
        {
            return PathBuf::from(format!(
                "{}:/{}",
                (b[1] as char).to_ascii_uppercase(),
                p.get(3..).unwrap_or("")
            ));
        }
    }
    PathBuf::from(p)
}

fn cached_or<T: serde::Serialize + serde::de::DeserializeOwned>(
    st: &Studio,
    asset_id: &str,
    key: &str,
    compute: impl FnOnce(&Path) -> R<T>,
) -> R<T> {
    let (cached, path) = st.with(|ws| {
        let a = ws
            .project
            .assets
            .get(asset_id)
            .ok_or_else(|| format!("no asset '{asset_id}'. Call assets_list."))?;
        Ok((a.analysis.get(key).cloned(), ws.resolve(&a.path)))
    })?;
    if let Some(c) = cached {
        if let Ok(v) = serde_json::from_value(c) {
            return Ok(v);
        }
    }
    let v = compute(&path)?;
    update_asset_analysis(
        st,
        asset_id,
        key,
        serde_json::to_value(&v).map_err(|e| e.to_string())?,
    )?;
    Ok(v)
}

fn media_err(e: cm_media::MediaError) -> String {
    e.to_string()
}

// ---------- project ----------

fn project_create(st: &Studio, v: &Value) -> R<Out> {
    let name = s(v, "name").unwrap_or("Untitled");
    let aspect = Aspect::parse(s(v, "aspect").unwrap_or("9:16"))
        .ok_or("aspect must be one of 9:16, 1:1, 4:5, 16:9, 2.39:1")?;
    let fps = t(v, "fps")?;
    let dir = st.create(name, aspect, fps, s(v, "dir").map(native_path))?;
    out(
        format!("Created '{name}' ({}) at {}", aspect.label(), dir.display()),
        json!({"dir": dir, "aspect": aspect.label()}),
    )
}

fn project_open(st: &Studio, v: &Value) -> R<Out> {
    let p = native_path(req_s(v, "path")?);
    st.open(&p)?;
    let sum = st.with(|ws| Ok(summary_of(&ws.project)))?;
    out(format!("Opened {}", p.display()), sum)
}

/// What an agent asked to see of the project.
struct Look<'a> {
    from: Option<Rational>,
    to: Option<Rational>,
    track: Option<&'a str>,
    brief: bool,
}

/// [`summary_of`] for agents, who pay for every character: only the clips asked
/// for, and no field that still has its default.
fn agent_view(p: &Project, look: &Look) -> R<Value> {
    let mut sum = summary_of(p);
    if let Some(id) = look.track {
        if p.track(id).is_none() {
            return Err(format!("no track '{id}'"));
        }
    }
    let brief_clip: &[&str] = &["id", "start", "end", "source", "label"];
    let brief_asset: &[&str] = &["id", "name", "kind", "duration"];
    let tracks = p.tracks.iter().zip(sum["tracks"].as_array_mut().unwrap());
    for (t, out) in tracks {
        let wanted = look.track.unwrap_or(&t.id) == t.id;
        let clips = std::mem::take(out["clips"].as_array_mut().unwrap());
        let total = clips.len();
        let kept: Vec<Value> = t
            .clips
            .iter()
            .zip(clips)
            .filter(|(c, _)| {
                wanted
                    && c.end() > look.from.unwrap_or(Rational::ZERO)
                    && c.start < look.to.unwrap_or(c.end())
            })
            .map(|(_, mut v)| {
                slim(&mut v, look.brief.then_some(brief_clip));
                if let Some(src) = v.get_mut("source") {
                    slim(src, None);
                }
                v
            })
            .collect();
        slim(out, None);
        if kept.len() < total {
            // Say what was left out, so a filtered view is not read as the whole.
            out["clips_hidden"] = json!(total - kept.len());
        }
        out["clips"] = json!(kept);
    }
    for a in sum["assets"].as_array_mut().unwrap() {
        a.as_object_mut().unwrap().remove("thumbnail");
        slim(a, look.brief.then_some(brief_asset));
    }
    slim(&mut sum, None);
    Ok(sum)
}

/// Drop the fields of an object that say nothing: null, empty, false and the
/// known defaults. With `only`, drop every other field too.
fn slim(v: &mut Value, only: Option<&[&str]>) {
    let Some(o) = v.as_object_mut() else { return };
    o.retain(|k, x| {
        if only.is_some_and(|f| !f.contains(&k.as_str())) {
            return false;
        }
        match (k.as_str(), &*x) {
            // Never drop what the rest of the tools need to be told.
            ("clips" | "tracks" | "assets", _) => true,
            (_, Value::Null | Value::Bool(false)) => k == "has_audio",
            (_, Value::Array(a)) => !a.is_empty(),
            ("gain_db" | "keyframes", n) => n.as_f64() != Some(0.0),
            ("speed", n) => n.as_f64() != Some(1.0),
            ("fit", f) => f != "fill",
            _ => true,
        }
    });
}

fn project_inspect(st: &Studio, v: &Value) -> R<Out> {
    let look = Look {
        from: t(v, "clips_from")?,
        to: t(v, "clips_to")?,
        track: s(v, "track_id"),
        brief: match s(v, "fields") {
            None | Some("full") => false,
            Some("brief") => true,
            Some(o) => return Err(format!("fields: brief or full; got '{o}'")),
        },
    };
    let (sum, head) = st.with(|ws| {
        let p = &ws.project;
        let n: usize = p.tracks.iter().map(|t| t.clips.len()).sum();
        let head = format!("{} — {:.1}s, {n} clips", p.name, p.duration().as_f64());
        Ok((agent_view(p, &look)?, head))
    })?;
    out(head, sum)
}

fn project_get_json(st: &Studio, _v: &Value) -> R<Out> {
    let p = st.with(|ws| Ok(serde_json::to_value(&ws.project).unwrap()))?;
    out("Full project JSON", p)
}

fn project_set_settings(st: &Studio, v: &Value) -> R<Out> {
    let mut sset = st.with(|ws| Ok(ws.project.settings.clone()))?;
    if let Some(a) = s(v, "aspect") {
        let asp = Aspect::parse(a).ok_or("aspect must be one of 9:16, 1:1, 4:5, 16:9, 2.39:1")?;
        let (w, h) = asp.resolution();
        sset.width = w;
        sset.height = h;
    }
    if let Some(w) = f(v, "width") {
        sset.width = w as u32;
    }
    if let Some(h) = f(v, "height") {
        sset.height = h as u32;
    }
    if let Some(fp) = t(v, "fps")? {
        sset.fps = fp;
    }
    if let Some(l) = f(v, "loudness_target") {
        sset.loudness_target = l;
    }
    if let Some(bg) = s(v, "background") {
        sset.background = bg.into();
    }
    st.apply(Operation::SetSettings {
        settings: sset.clone(),
    })?;
    out(
        format!(
            "Settings: {}x{} @ {} fps, {} LUFS",
            sset.width, sset.height, sset.fps, sset.loudness_target
        ),
        serde_json::to_value(&sset).unwrap(),
    )
}

fn project_set_brief(st: &Studio, v: &Value) -> R<Out> {
    let brief = Brief {
        goal: req_s(v, "goal")?.into(),
        platform: s(v, "platform").map(String::from),
        target_duration: t(v, "target_duration")?,
        tone: s(v, "tone").map(String::from),
        audience: s(v, "audience").map(String::from),
    };
    st.apply(Operation::SetBrief {
        brief: Some(brief.clone()),
    })?;
    let rec = cm_skills::recommend(
        &st.skills(),
        &format!(
            "{} {} {}",
            brief.goal,
            brief.platform.clone().unwrap_or_default(),
            brief.tone.clone().unwrap_or_default()
        ),
    );
    out(
        "Brief saved. Read the recommended skills, then write the plan.",
        json!({"brief": brief, "recommended_skills": rec.skills, "plan_skeleton": rec.plan_skeleton}),
    )
}

fn project_write_plan(st: &Studio, v: &Value) -> R<Out> {
    let md = req_s(v, "markdown")?.to_string();
    st.apply(Operation::SetPlan {
        plan: Some(md.clone()),
    })?;
    st.with(|ws| std::fs::write(ws.dir.join("edit_plan.md"), &md).map_err(|e| e.to_string()))?;
    out("Edit plan saved (edit_plan.md)", json!({"chars": md.len()}))
}

fn project_set_metadata(st: &Studio, v: &Value) -> R<Out> {
    let k = req_s(v, "key")?;
    st.apply(Operation::SetMetadata {
        key: k.into(),
        value: s(v, "value").map(String::from),
    })?;
    out(format!("metadata {k} set"), json!({}))
}

fn project_undo(st: &Studio, _v: &Value) -> R<Out> {
    let l = st.with(|ws| ws.history.undo(&mut ws.project).map_err(|e| e.to_string()))?;
    st.changed("undo");
    out(
        l.map(|l| format!("Undid: {l}"))
            .unwrap_or("Nothing to undo".into()),
        json!({}),
    )
}

fn project_redo(st: &Studio, _v: &Value) -> R<Out> {
    let l = st.with(|ws| ws.history.redo(&mut ws.project).map_err(|e| e.to_string()))?;
    st.changed("redo");
    out(
        l.map(|l| format!("Redid: {l}"))
            .unwrap_or("Nothing to redo".into()),
        json!({}),
    )
}

fn project_history(st: &Studio, _v: &Value) -> R<Out> {
    let h = st.with(|ws| Ok(json!({"undo": ws.history.undo.iter().rev().take(50).map(|e| json!({"label": e.label, "at": e.at})).collect::<Vec<_>>(), "redo": ws.history.redo.len()})))?;
    out("History (newest first)", h)
}

fn project_apply_ops(st: &Studio, v: &Value) -> R<Out> {
    let ops: Vec<Operation> = serde_json::from_value(v.get("ops").cloned().unwrap_or(json!([])))
        .map_err(|e| format!("ops do not match the Operation schema: {e}"))?;
    let n = ops.len();
    st.apply(Operation::Batch {
        label: s(v, "label").unwrap_or("raw ops").into(),
        ops,
    })?;
    out(format!("Applied {n} operations atomically"), json!({}))
}

fn project_save_version(st: &Studio, v: &Value) -> R<Out> {
    let label = s(v, "label").unwrap_or("version").to_string();
    st.flush()?;
    let (id, path) = st.with(|ws| {
        let d = ws.versions_dir();
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        let n = std::fs::read_dir(&d).map(|r| r.count()).unwrap_or(0) + 1;
        let safe: String = label
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let id = format!("v{n:03}-{safe}");
        let path = d.join(format!("{id}.json"));
        save(&ws.project, &path)?;
        Ok((id, path))
    })?;
    st.bus.emit(json!({"type": "version_saved", "id": id}));
    out(
        format!("Saved version {id}"),
        json!({"id": id, "path": path}),
    )
}

fn list_versions(ws: &Workspace) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(ws.versions_dir())
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                .map(|p| (p.file_stem().unwrap().to_string_lossy().to_string(), p))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn project_list_versions(st: &Studio, _v: &Value) -> R<Out> {
    let v = st.with(|ws| {
        Ok(list_versions(ws)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>())
    })?;
    out(format!("{} versions", v.len()), json!(v))
}

fn find_version(ws: &Workspace, id: &str) -> R<Project> {
    let (_, p) = list_versions(ws)
        .into_iter()
        .find(|(v, _)| v == id || v.starts_with(id))
        .ok_or_else(|| format!("no version '{id}'. Call project_list_versions."))?;
    load(&p)
}

fn project_restore_version(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "version")?;
    let target = st.with(|ws| find_version(ws, id))?;
    // Restore as one undoable batch: replace settings, tracks, captions, plan.
    let ops = st.with(|ws| {
        let mut ops = vec![];
        for t in ws.project.tracks.clone() {
            ops.push(Operation::RemoveTrack { track_id: t.id });
        }
        for a in target.assets.values() {
            if !ws.project.assets.contains_key(&a.id) {
                ops.push(Operation::AddAsset { asset: a.clone() });
            }
        }
        for (i, t) in target.tracks.iter().enumerate() {
            ops.push(Operation::AddTrack {
                track: t.clone(),
                index: i,
            });
        }
        for c in ws.project.captions.clone() {
            ops.push(Operation::RemoveCaptions { captions_id: c.id });
        }
        for c in &target.captions {
            ops.push(Operation::SetCaptions {
                captions: c.clone(),
            });
        }
        ops.push(Operation::SetSettings {
            settings: target.settings.clone(),
        });
        ops.push(Operation::SetPlan {
            plan: target.plan.clone(),
        });
        Ok(ops)
    })?;
    st.apply(Operation::Batch {
        label: format!("restore {id}"),
        ops,
    })?;
    st.flush()?;
    out(format!("Restored {id} (undo to go back)"), json!({}))
}

fn clip_map(p: &Project) -> std::collections::BTreeMap<String, Clip> {
    p.tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| (c.id.clone(), c.clone())))
        .collect()
}

fn project_diff_versions(st: &Studio, v: &Value) -> R<Out> {
    let a_id = req_s(v, "a")?;
    let (a, b) = st.with(|ws| {
        let a = find_version(ws, a_id)?;
        let b = match s(v, "b") {
            Some(bid) => find_version(ws, bid)?,
            None => ws.project.clone(),
        };
        Ok((a, b))
    })?;
    let (ma, mb) = (clip_map(&a), clip_map(&b));
    let added: Vec<&String> = mb.keys().filter(|k| !ma.contains_key(*k)).collect();
    let removed: Vec<&String> = ma.keys().filter(|k| !mb.contains_key(*k)).collect();
    let changed: Vec<Value> = mb
        .iter()
        .filter_map(|(k, cb)| {
            let ca = ma.get(k)?;
            if ca == cb {
                return None;
            }
            let (va, vb) = (
                serde_json::to_value(ca).unwrap(),
                serde_json::to_value(cb).unwrap(),
            );
            let fields: Vec<String> = vb
                .as_object()
                .unwrap()
                .iter()
                .filter(|(f, x)| va.get(*f) != Some(x))
                .map(|(f, _)| f.clone())
                .collect();
            Some(json!({"clip": k, "fields": fields}))
        })
        .collect();
    let d = json!({"duration": [ms(a.duration()), ms(b.duration())], "added": added, "removed": removed, "changed": changed, "captions": [a.captions.len(), b.captions.len()], "plan_changed": a.plan != b.plan});
    out(
        format!(
            "{} added, {} removed, {} changed clips",
            added.len(),
            removed.len(),
            changed.len()
        ),
        d,
    )
}

// ---------- assets ----------

fn import_one(st: &Studio, path: &Path, license: Option<License>) -> R<Value> {
    let (cm, dir) = st.with(|ws| Ok((ws.cm_dir(), ws.dir.clone())))?;
    let asset = read_asset(path, license, &cm, &dir)?;
    add_asset(st, path, asset, &cm)
}

/// Look at a file on its way in: what it is, and a thumbnail. Touches no shared
/// state, so many files can be read at once.
pub(crate) fn read_asset(path: &Path, license: Option<License>, cm: &Path, dir: &Path) -> R<Asset> {
    let mut a = cm_media::probe(path).map_err(media_err)?;
    a.license = license.or(Some(License {
        id: "Own".into(),
        source_url: None,
        author: None,
        attribution: None,
        provider: None,
        fetched_at: None,
        commercial_ok: true,
        requires_attribution: false,
    }));
    if let Ok(rel) = path.strip_prefix(dir) {
        a.path = rel.to_string_lossy().replace('\\', "/");
    }
    if a.kind != AssetKind::Audio {
        let th = cm.join("thumbs").join(format!("{}.jpg", a.id));
        let at = a
            .duration
            .map(|d| (d.as_f64() * 0.3).min(2.0))
            .unwrap_or(0.0);
        if cm_media::thumbnail(path, at, &th, 320).is_ok() {
            a.analysis.insert(
                "thumbnail".into(),
                json!(format!(
                    "{}/thumbs/{}.jpg",
                    cm_core::home::work_name(dir),
                    a.id
                )),
            );
        }
    }
    Ok(a)
}

/// Put a file that was read into the project, and start its proxy in the
/// background if it is a large video.
pub(crate) fn add_asset(st: &Studio, path: &Path, a: Asset, cm: &Path) -> R<Value> {
    let info = json!({"id": a.id, "name": a.name, "kind": a.kind, "duration": a.duration.map(ms), "size": a.width.zip(a.height).map(|(w,h)| format!("{w}x{h}")), "has_audio": a.has_audio});
    let id = a.id.clone();
    let needs_proxy =
        a.kind == AssetKind::Video && a.width.unwrap_or(0).max(a.height.unwrap_or(0)) > 1280;
    st.apply(Operation::AddAsset { asset: a })?;
    if needs_proxy {
        // Decoding a large video is the slow part of import; do it once, off the
        // request, for both the proxy and the shot-change scores.
        let src = path.to_path_buf();
        let ext = cm_media::proxy_ext(path);
        let proxy = cm.join("proxies").join(format!("{id}.{ext}"));
        let job_id = id.clone();
        let work = cm
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        st.spawn_job(&id, move |st| {
            let t0 = std::time::Instant::now();
            match cm_media::make_proxy(&src, &proxy) {
                Ok(scores) => {
                    if let Ok(mut asset) = st.with(|ws| {
                        ws.project
                            .assets
                            .get(&job_id)
                            .cloned()
                            .ok_or_else(|| "gone".to_string())
                    }) {
                        asset.proxy = Some(format!("{work}/proxies/{job_id}.{ext}"));
                        asset.analysis.insert("scene_scores".into(), json!(scores));
                        let _ = st.apply_untracked(Operation::UpdateAsset { asset });
                        st.changed("proxy ready");
                    }
                    st.bus.emit(json!({"type": "proxy_ready", "asset_id": job_id, "seconds": t0.elapsed().as_secs_f64()}));
                }
                Err(e) => st.bus.emit(json!({"type": "proxy_failed", "asset_id": job_id, "error": e.to_string()})),
            }
        });
    }
    Ok(info)
}

/// Extensions taken as media.
pub const MEDIA_EXT: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus",
    "png", "jpg", "jpeg", "webp", "gif",
];

fn assets_import(st: &Studio, v: &Value) -> R<Out> {
    let mut files = vec![];
    for p in strs(v, "paths")
        .into_iter()
        .chain(s(v, "path").map(String::from))
    {
        let pb = native_path(&p);
        if pb.is_dir() {
            let mut fs: Vec<PathBuf> = std::fs::read_dir(&pb)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .filter(|f| {
                    f.extension()
                        .map(|e| MEDIA_EXT.contains(&e.to_string_lossy().to_lowercase().as_str()))
                        .unwrap_or(false)
                })
                .collect();
            fs.sort();
            files.extend(fs);
        } else {
            files.push(pb);
        }
    }
    if files.is_empty() {
        return Err("give 'paths' (files or folders) to import".into());
    }
    let (cm, dir) = st.with(|ws| Ok((ws.cm_dir(), ws.dir.clone())))?;
    // Read them all before adding any: proxies start as assets are added, and
    // would take the processor from the files still waiting to be read.
    let read = cm_media::in_parallel(&files, |f| read_asset(f, None, &cm, &dir));
    let mut ok = vec![];
    let mut errs = vec![];
    for (f, asset) in files.iter().zip(read) {
        match asset.and_then(|a| add_asset(st, f, a, &cm)) {
            Ok(i) => ok.push(i),
            Err(e) => errs.push(format!("{}: {e}", f.display())),
        }
    }
    out(
        format!(
            "Imported {} assets{}",
            ok.len(),
            if errs.is_empty() {
                String::new()
            } else {
                format!(", {} failed", errs.len())
            }
        ),
        json!({"assets": ok, "errors": errs}),
    )
}

fn assets_list(st: &Studio, _v: &Value) -> R<Out> {
    let a = st.with(|ws| Ok(summary_of(&ws.project)["assets"].clone()))?;
    out(
        format!("{} assets", a.as_array().map(|x| x.len()).unwrap_or(0)),
        a,
    )
}

fn assets_providers(_st: &Studio, _v: &Value) -> R<Out> {
    let v: Vec<Value> = cm_assets::PROVIDERS.iter().map(|p| json!({"name": p.name, "kinds": p.kinds, "ready": p.key_env.map(|k| cm_assets::key(k).is_some()).unwrap_or(true), "key": p.key_env, "notes": p.notes})).collect();
    out("Asset providers", json!(v))
}

fn assets_search(st: &Studio, v: &Value) -> R<Out> {
    let orientation = s(v, "orientation").map(String::from).or_else(|| {
        st.with(|ws| {
            Ok(if ws.project.settings.height > ws.project.settings.width {
                "portrait"
            } else {
                "landscape"
            }
            .to_string())
        })
        .ok()
    });
    let q = cm_assets::Query {
        query: req_s(v, "query")?.into(),
        kind: s(v, "kind").unwrap_or("video").into(),
        orientation,
        limit: f(v, "limit").unwrap_or(8.0) as u32,
        provider: s(v, "provider").map(String::from),
    };
    let (hits, errors) = cm_assets::search(&q);
    let mut cache = st.hits.lock().unwrap();
    for h in &hits {
        cache.insert(format!("{}:{}", h.provider, h.id), h.clone());
    }
    let list: Vec<Value> = hits.iter().map(|h| json!({"ref": format!("{}:{}", h.provider, h.id), "title": h.title, "kind": h.kind, "duration": h.duration, "size": h.width.zip(h.height).map(|(w,h)| format!("{w}x{h}")), "thumbnail": h.thumbnail, "license": h.license.id, "commercial_ok": h.license.commercial_ok, "author": h.author})).collect();
    out(
        format!(
            "{} hits{}",
            list.len(),
            if errors.is_empty() {
                String::new()
            } else {
                format!(" ({})", errors.join("; "))
            }
        ),
        json!({"hits": list, "errors": errors}),
    )
}

fn assets_set_license(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let mut l = cm_assets::license_from_id(
        req_s(v, "license")?,
        s(v, "author").map(String::from),
        s(v, "source_url").map(String::from),
    )?;
    let mut a = st.with(|ws| {
        ws.project
            .assets
            .get(id)
            .cloned()
            .ok_or_else(|| format!("no asset '{id}'. Call assets_list."))
    })?;
    if let Some(title) = s(v, "title") {
        a.name = title.to_string();
    }
    if let Some(attr) = s(v, "attribution") {
        l.attribution = Some(attr.to_string());
    }
    let summary = format!(
        "{} is {}{}",
        a.name,
        l.id,
        if l.requires_attribution {
            " (credit required)"
        } else {
            ""
        }
    );
    a.license = Some(l);
    st.apply(Operation::UpdateAsset { asset: a })?;
    out(summary, json!({"asset_id": id}))
}

fn assets_fetch(st: &Studio, v: &Value) -> R<Out> {
    let refs = strs(v, "refs")
        .into_iter()
        .chain(s(v, "ref").map(String::from))
        .collect::<Vec<_>>();
    if refs.is_empty() {
        return Err("give 'refs' from assets_search (e.g. \"pexels:12345\")".into());
    }
    let (dir, ledger) = st.with(|ws| {
        Ok((
            ws.dir.join("assets").join("stock"),
            ws.dir.join("licenses.json"),
        ))
    })?;
    let mut ok = vec![];
    let mut errs = vec![];
    for r in refs {
        let hit = st.hits.lock().unwrap().get(&r).cloned();
        let Some(hit) = hit else {
            errs.push(format!("{r}: unknown ref; run assets_search first"));
            continue;
        };
        if !hit.license.commercial_ok && !b(v, "allow_non_commercial").unwrap_or(false) {
            errs.push(format!(
                "{r}: license {} is non-commercial; skipped",
                hit.license.id
            ));
            continue;
        }
        match cm_assets::fetch(&hit, &dir, &ledger)
            .and_then(|p| import_one(st, &p, Some(hit.license.clone())))
        {
            Ok(i) => ok.push(i),
            Err(e) => errs.push(format!("{r}: {e}")),
        }
    }
    out(
        format!("Fetched {} assets", ok.len()),
        json!({"assets": ok, "errors": errs}),
    )
}

// ---------- analysis ----------

fn analyze_transcribe(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let (path, work) = st.with(|ws| {
        Ok((
            ws.asset_path(id)?,
            ws.cm_dir().join("tmp").join(format!("asr-{id}")),
        ))
    })?;
    let tr = match (f(v, "start"), f(v, "end")) {
        // A section: transcribe just that and merge it into what we have.
        (Some(a), Some(b)) if b > a => {
            let sec =
                cm_analysis::transcribe::transcribe_range(&path, a, b, s(v, "language"), &work)
                    .map_err(media_err)?;
            let old = st.with(|ws| {
                Ok(ws
                    .project
                    .assets
                    .get(id)
                    .and_then(|x| x.analysis.get("transcript").cloned()))
            })?;
            cm_analysis::transcribe::merge_section(
                old.and_then(|o| serde_json::from_value(o).ok()),
                sec,
                a,
                b,
            )
        }
        _ => cm_analysis::transcribe::transcribe(&path, s(v, "language"), &work)
            .map_err(media_err)?,
    };
    let n = tr.words.len();
    let preview: String = tr.text.chars().take(400).collect();
    update_asset_analysis(st, id, "transcript", serde_json::to_value(&tr).unwrap())?;
    out(
        format!("Transcribed {n} words via {}", tr.backend),
        json!({"words": n, "backend": tr.backend, "text": preview, "fillers": cm_analysis::filler_ranges(&tr.words).len(), "note": transcript_note(&tr.backend)}),
    )
}

/// What to be careful about with this transcript, for the agent to act on.
fn transcript_note(backend: &str) -> String {
    let mut n = String::from("Names and unusual words are often misheard. Read the text; where something makes no sense, ask the user what was said and correct it with text_set_words replace, before captions go out.");
    let model = cm_analysis::transcribe::find_model()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    if backend != "openai" && (model.contains("base") || model.contains("tiny")) {
        n.push_str(" The small speech model is in use: `rustcut setup whisper small` installs a more accurate one.");
    }
    if backend != "openai" && model.ends_with(".en") {
        n.push_str(" It knows only English; other languages come out wrong or missing.");
    }
    n
}

fn analyze_silence(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let th = f(v, "threshold_db").unwrap_or(-35.0);
    let md = f(v, "min_duration").unwrap_or(0.4);
    let r = cached_or(st, id, &format!("silence_{th}_{md}"), |p| {
        cm_analysis::silence(p, th, md)
            .map(|v| {
                v.into_iter()
                    .map(|r| (r.start, if r.end.is_finite() { r.end } else { 1e9 }))
                    .collect::<Vec<(f64, f64)>>()
            })
            .map_err(media_err)
    })?;
    let total: f64 = r.iter().map(|(a, b)| (b.min(1e6) - a).max(0.0)).sum();
    out(
        format!("{} silent ranges, {total:.1}s total", r.len()),
        json!({"ranges": r}),
    )
}

fn analyze_scenes(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let th = f(v, "threshold").unwrap_or(0.35);
    // The import's proxy pass scores every frame; wait for it rather than decode twice.
    if st.job_running(id) {
        st.wait_job(id);
    }
    let (scores, proxy) = st.with(|ws| {
        let a = ws
            .project
            .assets
            .get(id)
            .ok_or_else(|| format!("no asset '{id}'. Call assets_list."))?;
        Ok((
            a.analysis.get("scene_scores").cloned(),
            a.proxy.as_ref().map(|p| ws.resolve(p)),
        ))
    })?;
    let cuts = match scores.and_then(|s| serde_json::from_value::<Vec<(f64, f64)>>(s).ok()) {
        Some(sc) if th >= 0.1 => cm_media::cuts_from_scores(&sc, th),
        _ => {
            let key = format!("scenes@{th}");
            cached_or(st, id, &key, |p| {
                // A proxy decodes several times faster than a large original.
                let src = proxy.as_deref().filter(|q| q.is_file()).unwrap_or(p);
                cm_analysis::scenes(src, th).map_err(media_err)
            })?
        }
    };
    out(
        format!("{} shot changes", cuts.len()),
        json!({"cuts": cuts}),
    )
}

fn analyze_beats(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let r = cached_or(st, id, "beats", |p| {
        cm_analysis::beats(p)
            .map(|b| serde_json::to_value(b).unwrap())
            .map_err(media_err)
    })?;
    let beats = r["beats"].as_array().map(|a| a.len()).unwrap_or(0);
    out(
        format!(
            "{} BPM, {beats} beats, {} drops",
            r["bpm"],
            r["drops"].as_array().map(|a| a.len()).unwrap_or(0)
        ),
        json!({"bpm": r["bpm"], "beats": beats, "downbeats": r["downbeats"], "drops": r["drops"], "first_beats": r["beats"].as_array().map(|a| a.iter().take(16).cloned().collect::<Vec<_>>())}),
    )
}

fn analyze_loudness(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let path = st.with(|ws| ws.asset_path(id))?;
    let l = cm_analysis::loudness(&path).map_err(media_err)?;
    out(
        format!("{:.1} LUFS, peak {:.1} dBTP", l.integrated, l.true_peak),
        serde_json::to_value(l).unwrap(),
    )
}

fn analyze_reframe(st: &Studio, v: &Value) -> R<Out> {
    let only = s(v, "clip_id").map(String::from);
    let jobs = st.with(|ws| {
        Ok(ws
            .project
            .tracks
            .iter()
            .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Overlay))
            .flat_map(|t| t.clips.iter())
            .filter(|c| only.as_deref().map(|o| o == c.id).unwrap_or(true))
            .filter_map(|c| {
                let a = ws.project.assets.get(c.asset_id()?)?;
                if a.kind == AssetKind::Audio {
                    return None;
                }
                let mid = (c.source_in() + c.source_out()).as_f64() / 2.0;
                Some((
                    c.clone(),
                    ws.resolve(&a.path),
                    if a.kind == AssetKind::Image { 0.0 } else { mid },
                ))
            })
            .collect::<Vec<_>>())
    })?;
    let mut ops = vec![];
    let mut res = vec![];
    for (c, path, at) in jobs {
        if let Ok((fx, fy)) = cm_analysis::interest_point(&path, at) {
            let mut n = c.clone();
            n.transform.focus = [(fx * 100.0).round() / 100.0, (fy * 100.0).round() / 100.0];
            res.push(json!({"clip": c.id, "focus": n.transform.focus}));
            ops.push(Operation::UpdateClip { clip: n });
        }
    }
    let n = ops.len();
    st.apply(Operation::Batch {
        label: "auto reframe".into(),
        ops,
    })?;
    out(format!("Set reframe focus on {n} clips"), json!(res))
}

// ---------- timeline ----------

fn timeline_add_clip(st: &Studio, v: &Value) -> R<Out> {
    let asset_id = req_s(v, "asset_id")?;
    let (kind, dur) = st.with(|ws| {
        let a =
            ws.project.assets.get(asset_id).ok_or_else(|| {
                format!("no asset '{asset_id}'. Call assets_list or assets_import.")
            })?;
        if a
            .license
            .as_ref()
            .is_some_and(|l| l.id == crate::reference::REFERENCE_LICENSE)
        {
            return Err(format!("'{}' is a reference video: study it (reference_list, review_compare_reference) but don't put it in the edit. Use your own or licensed footage.", a.name));
        }
        Ok((a.kind, a.duration))
    })?;
    let track_kind = match (kind, s(v, "track_kind")) {
        (_, Some("overlay")) => TrackKind::Overlay,
        (AssetKind::Audio, _) => TrackKind::Audio,
        _ => TrackKind::Video,
    };
    let track_id = match s(v, "track_id") {
        Some(t) => t.to_string(),
        None => ensure_track(
            st,
            track_kind,
            if track_kind == TrackKind::Overlay {
                "Overlay"
            } else if track_kind == TrackKind::Audio {
                "Audio"
            } else {
                "Main"
            },
        )?,
    };
    let source_in = t(v, "source_in")?.unwrap_or(Rational::ZERO);
    let speed = f(v, "speed").unwrap_or(1.0);
    let duration = match t(v, "duration")? {
        Some(d) => d,
        None => match dur {
            Some(d) => (d - source_in) * speed_rational(speed).recip(),
            None => Rational::from_secs(3),
        },
    };
    let fps = st.with(|ws| Ok(ws.project.settings.fps))?;
    let start = match t(v, "start")? {
        Some(s0) => s0,
        None => st.with(|ws| {
            Ok(ws
                .project
                .track(&track_id)
                .map(|t| t.end())
                .unwrap_or(Rational::ZERO))
        })?,
    };
    let (first, length) = frame_span(start, duration, fps);
    let mut c = Clip::media(asset_id, source_in, first, length);
    c.speed = speed;
    c.label = s(v, "label").map(String::from);
    if let Some(fit) = s(v, "fit") {
        c.fit =
            serde_json::from_value(json!(fit)).map_err(|_| "fit: fill, fit, blur_fill, stretch")?;
    }
    if track_kind == TrackKind::Overlay {
        if let Some(sc) = f(v, "scale") {
            c.transform.scale = sc;
        }
    }
    let id = place_clip(st, &track_id, c, b(v, "ripple").unwrap_or(false))?;
    out(
        format!(
            "Added clip {id} at {:.2}s for {:.2}s",
            start.as_f64(),
            duration.as_f64()
        ),
        json!({"clip_id": id, "track_id": track_id, "start": ms(start), "duration": ms(duration)}),
    )
}

fn timeline_add_text(st: &Studio, v: &Value) -> R<Out> {
    let text = req_s(v, "text")?;
    let vertical = st.with(|ws| Ok(ws.project.settings.height > ws.project.settings.width))?;
    let mut style = text_preset(s(v, "preset").unwrap_or("plain"), vertical);
    apply_text_overrides(&mut style, v)?;
    let start = t(v, "start")?.unwrap_or(Rational::ZERO);
    let words = text.split_whitespace().count() as f64;
    let duration =
        t(v, "duration")?.unwrap_or(Rational::from_secs_f64((1.2 + words * 0.32).max(1.5)));
    let track = match s(v, "track_id") {
        Some(id) => id.to_string(),
        None => {
            // First text track free at that time, else a new one.
            let free = st.with(|ws| {
                Ok(ws
                    .project
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Text)
                    .find(|t| {
                        t.clips
                            .iter()
                            .all(|c| c.end() <= start || c.start >= start + duration)
                    })
                    .map(|t| t.id.clone()))
            })?;
            match free {
                Some(id) => id,
                None => {
                    let t = Track::new(TrackKind::Text, "Text");
                    let id = t.id.clone();
                    let n = st.with(|ws| Ok(ws.project.tracks.len()))?;
                    st.apply(Operation::AddTrack { track: t, index: n })?;
                    id
                }
            }
        }
    };
    let clip = Clip::with_source(
        ClipSource::Text(TextSpec {
            text: text.into(),
            style,
        }),
        start,
        duration,
    );
    let id = place_clip(st, &track, clip, false)?;
    out(
        format!(
            "Text '{text}' at {:.2}s for {:.2}s",
            start.as_f64(),
            duration.as_f64()
        ),
        json!({"clip_id": id, "track_id": track}),
    )
}

fn timeline_add_color(st: &Studio, v: &Value) -> R<Out> {
    let color = s(v, "color").unwrap_or("#000000");
    let track = match s(v, "track_id") {
        Some(t) => t.to_string(),
        None => ensure_track(st, TrackKind::Video, "Main")?,
    };
    let duration = t(v, "duration")?.unwrap_or(Rational::from_secs(2));
    let start = match t(v, "start")? {
        Some(x) => x,
        None => st.with(|ws| {
            Ok(ws
                .project
                .track(&track)
                .map(|t| t.end())
                .unwrap_or(Rational::ZERO))
        })?,
    };
    let fps = st.with(|ws| Ok(ws.project.settings.fps))?;
    let (start, duration) = frame_span(start, duration, fps);
    let clip = Clip::with_source(
        ClipSource::Color {
            color: color.into(),
        },
        start,
        duration,
    );
    let id = place_clip(st, &track, clip, b(v, "ripple").unwrap_or(false))?;
    out(
        format!("Color card {color} at {:.2}s", start.as_f64()),
        json!({"clip_id": id}),
    )
}

fn timeline_add_track(st: &Studio, v: &Value) -> R<Out> {
    let kind: TrackKind = serde_json::from_value(json!(req_s(v, "kind")?))
        .map_err(|_| "kind: video, audio, text, overlay")?;
    let mut t = Track::new(
        kind,
        s(v, "name").unwrap_or(match kind {
            TrackKind::Video => "Video",
            TrackKind::Audio => "Audio",
            TrackKind::Text => "Text",
            TrackKind::Overlay => "Overlay",
        }),
    );
    if let Some(r) = s(v, "role") {
        t.role = Some(r.into());
    }
    let id = t.id.clone();
    let n = st.with(|ws| Ok(ws.project.tracks.len()))?;
    st.apply(Operation::AddTrack {
        track: t,
        index: f(v, "index").map(|i| i as usize).unwrap_or(n),
    })?;
    out(
        format!("Added {kind:?} track {id}"),
        json!({"track_id": id}),
    )
}

fn timeline_set_track(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "track_id")?;
    let mut t = st.with(|ws| {
        ws.project
            .track(id)
            .cloned()
            .ok_or_else(|| format!("no track '{id}'"))
    })?;
    if let Some(x) = b(v, "muted") {
        t.muted = x;
    }
    if let Some(x) = b(v, "locked") {
        t.locked = x;
    }
    if let Some(x) = b(v, "hidden") {
        t.hidden = x;
    }
    if let Some(x) = f(v, "gain_db") {
        t.gain_db = x;
    }
    if let Some(x) = s(v, "role") {
        t.role = Some(x.into());
    }
    if let Some(x) = s(v, "name") {
        t.name = x.into();
    }
    t.clips = vec![];
    st.apply(Operation::UpdateTrack { track: t })?;
    out(format!("Track {id} updated"), json!({}))
}

fn timeline_split(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let at = req_t(v, "at")?;
    let (op, right) = st.with(|ws| edit::split(&ws.project, id, at).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(
        format!("Split {id} at {:.2}s → {right}", at.as_f64()),
        json!({"left": id, "right": right}),
    )
}

fn timeline_trim(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let edge = s(v, "edge").unwrap_or("end");
    let ripple = b(v, "ripple").unwrap_or(true);
    let delta = match (t(v, "delta")?, t(v, "to")?) {
        (Some(d), _) => d,
        (None, Some(to)) => {
            let c = st.with(|ws| {
                ws.project
                    .clip(id)
                    .cloned()
                    .ok_or_else(|| format!("no clip '{id}'"))
            })?;
            if edge == "start" {
                to - c.start
            } else {
                c.end() - to
            }
        }
        _ => {
            return Err(
                "give 'delta' (seconds to remove; negative extends) or 'to' (new edge time)".into(),
            )
        }
    };
    let op = st.with(|ws| {
        if edge == "start" {
            edit::trim_start(&ws.project, id, delta, ripple)
        } else {
            edit::trim_end(&ws.project, id, delta, ripple)
        }
        .map_err(|e| e.to_string())
    })?;
    st.apply(op)?;
    out(
        format!("Trimmed {edge} of {id} by {:.2}s", delta.as_f64()),
        json!({}),
    )
}

fn timeline_move(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let start = req_t(v, "start")?;
    let track = match s(v, "track_id") {
        Some(t) => t.to_string(),
        None => st.with(|ws| {
            ws.project
                .find_clip(id)
                .map(|(ti, _)| ws.project.tracks[ti].id.clone())
                .ok_or_else(|| format!("no clip '{id}'"))
        })?,
    };
    st.apply(Operation::MoveClip {
        clip_id: id.into(),
        track_id: track,
        start,
    })?;
    out(format!("Moved {id} to {:.2}s", start.as_f64()), json!({}))
}

fn timeline_delete(st: &Studio, v: &Value) -> R<Out> {
    let ids = strs(v, "clip_ids")
        .into_iter()
        .chain(s(v, "clip_id").map(String::from))
        .collect::<Vec<_>>();
    let ripple = b(v, "ripple").unwrap_or(true);
    for id in &ids {
        let op = st.with(|ws| {
            if ripple {
                edit::ripple_delete(&ws.project, id).map_err(|e| e.to_string())
            } else {
                Ok(Operation::RemoveClip {
                    clip_id: id.clone(),
                })
            }
        })?;
        st.apply(op)?;
    }
    out(
        format!(
            "Deleted {} clips{}",
            ids.len(),
            if ripple { " (rippled)" } else { "" }
        ),
        json!({}),
    )
}

fn timeline_roll(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let d = req_t(v, "delta")?;
    let op = st.with(|ws| edit::roll(&ws.project, id, d).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(
        format!("Rolled cut after {id} by {:.2}s", d.as_f64()),
        json!({}),
    )
}

fn timeline_slip(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let d = req_t(v, "delta")?;
    let op = st.with(|ws| edit::slip(&ws.project, id, d).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(format!("Slipped {id} by {:.2}s", d.as_f64()), json!({}))
}

fn timeline_slide(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let d = req_t(v, "delta")?;
    let op = st.with(|ws| edit::slide(&ws.project, id, d).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(format!("Slid {id} by {:.2}s", d.as_f64()), json!({}))
}

fn timeline_set_speed(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let sp = f(v, "speed").ok_or("missing 'speed' (e.g. 0.5 slow motion, 2 fast)")?;
    let op = st.with(|ws| {
        edit::set_speed(&ws.project, id, sp, b(v, "ripple").unwrap_or(true))
            .map_err(|e| e.to_string())
    })?;
    st.apply(op)?;
    out(format!("Speed of {id} = {sp}x"), json!({}))
}

fn timeline_update_clip(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?;
    let clip = st.with(|ws| {
        ws.project
            .clip(id)
            .cloned()
            .ok_or_else(|| format!("no clip '{id}'"))
    })?;
    let mut cv = serde_json::to_value(&clip).unwrap();
    let patch = v.get("patch").cloned().unwrap_or_else(|| {
        let mut p = v.clone();
        p.as_object_mut().map(|o| o.remove("clip_id"));
        p
    });
    fn merge(a: &mut Value, b: &Value) {
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                for (k, v) in b {
                    merge(a.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
            (a, b) => *a = b.clone(),
        }
    }
    merge(&mut cv, &patch);
    cv["id"] = json!(id);
    let n: Clip = serde_json::from_value(cv)
        .map_err(|e| format!("patch does not fit the Clip schema: {e}"))?;
    st.apply(Operation::UpdateClip { clip: n })?;
    out(format!("Updated {id}"), json!({"changed": patch}))
}

fn timeline_close_gaps(st: &Studio, v: &Value) -> R<Out> {
    let track = match s(v, "track_id") {
        Some(t) => t.to_string(),
        None => st.with(|ws| track_for(ws, TrackKind::Video, None))?,
    };
    let op = st.with(|ws| edit::close_gaps(&ws.project, &track).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out("Closed gaps", json!({}))
}

fn ranges_arg(v: &Value) -> R<Vec<(Rational, Rational)>> {
    let a = v
        .get("ranges")
        .and_then(|r| r.as_array())
        .ok_or("give 'ranges': [{\"start\":1.0,\"end\":2.5}]")?;
    a.iter()
        .map(|r| Ok((req_t(r, "start")?, req_t(r, "end")?)))
        .collect()
}

fn timeline_remove_ranges(st: &Studio, v: &Value) -> R<Out> {
    let rs = ranges_arg(v)?;
    let total: f64 = rs.iter().map(|(a, b)| (*b - *a).as_f64()).sum();
    let op = st.with(|ws| edit::remove_ranges(&ws.project, &rs).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(
        format!("Removed {} ranges ({total:.2}s)", rs.len()),
        json!({}),
    )
}

fn timeline_remove_silence(st: &Studio, v: &Value) -> R<Out> {
    let th = f(v, "threshold_db").unwrap_or(-35.0);
    let md = f(v, "min_duration").unwrap_or(0.35);
    let pad = f(v, "padding").unwrap_or(0.12);
    let assets: Vec<String> = match s(v, "asset_id") {
        Some(a) => vec![a.into()],
        None => st.with(|ws| {
            let mut ids: Vec<String> = ws
                .project
                .main_track()
                .map(|t| {
                    t.clips
                        .iter()
                        .filter_map(|c| c.asset_id().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            ids.retain(|i| {
                ws.project
                    .assets
                    .get(i)
                    .map(|a| a.has_audio)
                    .unwrap_or(false)
            });
            ids.sort();
            ids.dedup();
            Ok(ids)
        })?,
    };
    let mut ranges = vec![];
    for a in &assets {
        let sil: Vec<(f64, f64)> = cached_or(st, a, &format!("silence_{th}_{md}"), |p| {
            cm_analysis::silence(p, th, md)
                .map(|v| {
                    v.into_iter()
                        .map(|r| (r.start, if r.end.is_finite() { r.end } else { 1e9 }))
                        .collect()
                })
                .map_err(media_err)
        })?;
        for (s1, e1) in cm_analysis::pause_cuts(&sil, pad) {
            ranges.extend(st.with(|ws| Ok(source_to_timeline(&ws.project, a, s1, e1)))?);
        }
    }
    if ranges.is_empty() {
        return out("No silences to remove", json!({}));
    }
    let total: f64 = ranges.iter().map(|(a, b)| (*b - *a).as_f64()).sum();
    let op = st.with(|ws| edit::remove_ranges(&ws.project, &ranges).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(
        format!("Removed {} silences ({total:.1}s)", ranges.len()),
        json!({"removed_seconds": total}),
    )
}

fn timeline_remove_fillers(st: &Studio, _v: &Value) -> R<Out> {
    let found: Vec<_> = st.with(|ws| {
        let all = ws.project.assets.values();
        Ok(all
            .map(|a| {
                (
                    a.id.clone(),
                    cm_analysis::filler_ranges(&transcript_words(a)),
                )
            })
            .filter(|(_, r)| !r.is_empty())
            .collect())
    })?;
    let mut ranges = vec![];
    for (id, fillers) in found {
        let path = st.with(|ws| ws.asset_path(&id))?;
        let sr = 16000;
        let pcm = cm_analysis::pcm_mono(&path, sr).unwrap_or_default();
        for fr in fillers {
            let (a, b) = cm_analysis::quiet_edges(&pcm, sr, fr.start, fr.end);
            ranges.extend(st.with(|ws| Ok(source_to_timeline(&ws.project, &id, a, b)))?);
        }
    }
    if ranges.is_empty() {
        return out(
            "No filler words found (transcribe speech first with analyze_transcribe)",
            json!({}),
        );
    }
    let op = st.with(|ws| edit::remove_ranges(&ws.project, &ranges).map_err(|e| e.to_string()))?;
    st.apply(op)?;
    out(format!("Removed {} filler words", ranges.len()), json!({}))
}

fn timeline_cut_to_beats(st: &Studio, v: &Value) -> R<Out> {
    let music = req_s(v, "music_asset_id")?;
    let shots = strs(v, "asset_ids");
    if shots.is_empty() {
        return Err(
            "give 'asset_ids': the shots to cut, in order (they repeat if the music is longer)"
                .into(),
        );
    }
    let every = f(v, "every_n_beats").unwrap_or(2.0).max(1.0) as usize;
    let max_dur = f(v, "max_duration");
    let beats = cached_or(st, music, "beats", |p| {
        cm_analysis::beats(p)
            .map(|b| serde_json::to_value(b).unwrap())
            .map_err(media_err)
    })?;
    let grid: Vec<f64> = beats["beats"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|x| x.as_f64())
        .collect();
    let drops: Vec<f64> = beats["drops"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|x| x.as_f64())
        .collect();
    if grid.len() < 4 {
        return Err("could not find a beat grid in that music; pick a track with a clear rhythm or use timeline_add_clip".into());
    }
    let first = grid[0];
    let mut cuts: Vec<f64> = vec![0.0];
    let mut i = every;
    while i < grid.len() {
        let t = grid[i] - first;
        // Double the cut rate for 8 beats after each drop.
        let near_drop = drops.iter().any(|d| {
            t >= d - first && t < d - first + 8.0 * 60.0 / beats["bpm"].as_f64().unwrap_or(120.0)
        });
        if max_dur.map(|m| t > m).unwrap_or(false) {
            break;
        }
        cuts.push(t);
        i += if near_drop { (every / 2).max(1) } else { every };
    }
    let beat = grid[1] - grid[0];
    let mut end = max_dur.unwrap_or(cuts[cuts.len() - 1] + beat * every as f64);
    // The last shot ends with the song, a frame early so rounding cannot pass it.
    let song = st.with(|ws| {
        let frame = 1.0 / ws.project.settings.fps.as_f64();
        let a = ws.project.assets.get(music);
        Ok(a.and_then(|a| a.duration)
            .map(|d| d.as_f64() - first - frame))
    })?;
    if let Some(song) = song {
        end = end.min(song);
    }
    while cuts.len() > 1 && end - cuts[cuts.len() - 1] < beat / 2.0 {
        cuts.pop();
    }
    cuts.push(end);
    let (main, fps, infos) = st.with(|ws| {
        let main = track_for(ws, TrackKind::Video, None)?;
        let infos: Vec<(String, f64, AssetKind, Vec<f64>)> = shots
            .iter()
            .map(|id| {
                let a = ws
                    .project
                    .assets
                    .get(id)
                    .ok_or_else(|| format!("no asset '{id}'"))?;
                let scenes: Vec<f64> = a
                    .analysis
                    .get("scenes")
                    .and_then(|s| serde_json::from_value(s.clone()).ok())
                    .unwrap_or_default();
                Ok((
                    id.clone(),
                    a.duration.map(|d| d.as_f64()).unwrap_or(1e9),
                    a.kind,
                    scenes,
                ))
            })
            .collect::<R<_>>()?;
        Ok((main, ws.project.settings.fps, infos))
    })?;
    let base = st.with(|ws| {
        Ok(ws
            .project
            .track(&main)
            .map(|t| t.end())
            .unwrap_or(Rational::ZERO))
    })?;
    let mut ops = vec![];
    let mut used: std::collections::HashMap<String, f64> = Default::default();
    for (k, w) in cuts.windows(2).enumerate() {
        let len = w[1] - w[0];
        if len < 0.1 {
            continue;
        }
        let (id, dur, kind, scenes) = &infos[k % infos.len()];
        // Start each reuse of a shot further in, preferring scene starts.
        let off = used
            .get(id)
            .copied()
            .unwrap_or_else(|| scenes.first().copied().unwrap_or((dur * 0.15).min(1.0)));
        let src_in = if *kind == AssetKind::Image || off + len > *dur {
            0.0
        } else {
            off
        };
        used.insert(id.clone(), src_in + len);
        let start = (base + Rational::from_secs_f64(w[0])).snap_to_frame(fps);
        let stop = (base + Rational::from_secs_f64(w[1])).snap_to_frame(fps);
        let mut c = Clip::media(
            id.clone(),
            Rational::from_secs_f64(src_in),
            start,
            stop - start,
        );
        if *kind == AssetKind::Image {
            c.effects.push(Effect::Zoom {
                from: 1.0,
                to: 1.08,
                easing: Easing::EaseInOut,
            });
        }
        ops.push(Operation::InsertClip {
            track_id: main.clone(),
            clip: c,
        });
    }
    let n = ops.len();
    // Music aligned so the first beat lands on the first cut.
    let audio = ensure_track(st, TrackKind::Audio, "Music")?;
    let music_len = Rational::from_secs_f64(end);
    let mut mc = Clip::media(
        music,
        Rational::from_secs_f64(first.max(0.0)),
        base,
        music_len.snap_to_frame(fps),
    );
    mc.fade_out = Rational::from_secs_f64(1.5f64.min(end / 4.0));
    mc.label = Some("music".into());
    let has_music = st.with(|ws| {
        Ok(ws
            .project
            .track(&audio)
            .map(|t| t.clips.iter().any(|c| c.asset_id() == Some(music)))
            .unwrap_or(false))
    })?;
    if !has_music {
        ops.push(Operation::InsertClip {
            track_id: audio,
            clip: mc,
        });
    }
    st.apply(Operation::Batch {
        label: format!("cut {n} shots to the beat"),
        ops,
    })?;
    out(
        format!(
            "Cut {n} shots to {} BPM (every {every} beats), {:.1}s",
            beats["bpm"], end
        ),
        json!({"shots": n, "bpm": beats["bpm"], "duration": end, "drops": drops}),
    )
}

fn timeline_add_marker(st: &Studio, v: &Value) -> R<Out> {
    let m = Marker {
        id: new_id("mk"),
        time: req_t(v, "time")?,
        label: s(v, "label").unwrap_or("").into(),
        color: s(v, "color").map(String::from),
    };
    st.apply(Operation::AddMarker { marker: m })?;
    out("Marker added", json!({}))
}

// ---------- fx ----------

fn fx_list(_st: &Studio, _v: &Value) -> R<Out> {
    out(
        "Effects, looks, transitions, text and caption presets",
        json!({
            "effects": {
                "color_grade": "exposure -3..3 stops, contrast/saturation/temperature/tint/lift/gamma/gain -1..1",
                "look": "name (see looks), strength 0..1",
                "lut": "path to .cube", "blur": "radius px", "sharpen": "amount 0..3", "vignette": "strength 0..1",
                "film_grain": "amount 0..1", "chroma_key": "color #RRGGBB, similarity, blend", "letterbox": "ratio e.g. 2.39",
                "zoom": "from, to (scale), easing: linear|ease_in|ease_out|ease_in_out — Ken Burns push", "shake": "intensity 0..1", "glitch": "intensity 0..1",
                "audio_eq": "preset voice_clarity|warm|telephone|bass_cut|radio", "denoise": "strength 0..1"
            },
            "looks": cm_media::fx::LOOKS.iter().map(|l| json!({"name": l.name, "use": l.description})).collect::<Vec<_>>(),
            "transitions": cm_media::fx::TRANSITIONS.iter().map(|(n, d)| json!({"kind": n, "use": d})).collect::<Vec<_>>(),
            "text_presets": TEXT_PRESETS,
            "text_animations": ["none", "fade", "pop", "slide_up", "typewriter", "blur"],
            "caption_presets": CAPTION_PRESETS,
            "sounds": crate::reel::sound_list(),
            "fit_modes": ["fill", "fit", "blur_fill", "stretch"],
            "keyframe_properties": ["x", "y", "scale", "rotation", "gain_db"],
        }),
    )
}

fn target_clips(st: &Studio, v: &Value) -> R<Vec<String>> {
    let ids = strs(v, "clip_ids")
        .into_iter()
        .chain(s(v, "clip_id").map(String::from))
        .collect::<Vec<_>>();
    if ids.iter().any(|i| i == "all") || (ids.is_empty() && b(v, "all").unwrap_or(false)) {
        return st.with(|ws| {
            Ok(ws
                .project
                .tracks
                .iter()
                .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Overlay))
                .flat_map(|t| {
                    t.clips
                        .iter()
                        .filter(|c| c.asset_id().is_some())
                        .map(|c| c.id.clone())
                })
                .collect())
        });
    }
    if ids.is_empty() {
        return Err("give 'clip_id', 'clip_ids', or \"all\"".into());
    }
    Ok(ids)
}

fn with_clips(st: &Studio, ids: &[String], label: &str, mut f: impl FnMut(&mut Clip)) -> R<usize> {
    let ops = st.with(|ws| {
        ids.iter()
            .map(|id| {
                let mut c = ws
                    .project
                    .clip(id)
                    .cloned()
                    .ok_or_else(|| format!("no clip '{id}'"))?;
                f(&mut c);
                Ok(Operation::UpdateClip { clip: c })
            })
            .collect::<R<Vec<_>>>()
    })?;
    let n = ops.len();
    st.apply(Operation::Batch {
        label: label.into(),
        ops,
    })?;
    Ok(n)
}

fn fx_apply(st: &Studio, v: &Value) -> R<Out> {
    let e: Effect = serde_json::from_value(
        v.get("effect")
            .cloned()
            .ok_or("give 'effect', e.g. {\"type\":\"vignette\",\"strength\":0.3}")?,
    )
    .map_err(|e| format!("effect: {e}. See fx_list."))?;
    let ids = target_clips(st, v)?;
    let n = with_clips(st, &ids, "apply effect", |c| {
        let tag = serde_json::to_value(&e).unwrap()["type"].clone();
        c.effects
            .retain(|x| serde_json::to_value(x).unwrap()["type"] != tag);
        c.effects.push(e.clone());
    })?;
    out(format!("Applied effect to {n} clips"), json!({}))
}

fn fx_remove(st: &Studio, v: &Value) -> R<Out> {
    let ty = req_s(v, "type")?.to_string();
    let ids = target_clips(st, v)?;
    let n = with_clips(st, &ids, "remove effect", |c| {
        c.effects
            .retain(|x| serde_json::to_value(x).unwrap()["type"] != json!(ty))
    })?;
    out(format!("Removed '{ty}' from {n} clips"), json!({}))
}

fn fx_apply_look(st: &Studio, v: &Value) -> R<Out> {
    let name = req_s(v, "name")?.to_string();
    if cm_media::fx::look(&name).is_none() {
        return Err(format!(
            "unknown look '{name}'. Looks: {}",
            cm_media::fx::LOOKS
                .iter()
                .map(|l| l.name)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let strength = f(v, "strength").unwrap_or(0.85);
    let mut v2 = v.clone();
    if v.get("clip_id").is_none() && v.get("clip_ids").is_none() {
        v2["clip_ids"] = json!(["all"]);
    }
    let ids = target_clips(st, &v2)?;
    let n = with_clips(st, &ids, &format!("look {name}"), |c| {
        c.effects.retain(|x| !matches!(x, Effect::Look { .. }));
        c.effects.push(Effect::Look {
            name: name.clone(),
            strength,
        });
    })?;
    out(
        format!("Look '{name}' at {:.0}% on {n} clips", strength * 100.0),
        json!({}),
    )
}

fn fx_color_grade(st: &Studio, v: &Value) -> R<Out> {
    let g = Effect::ColorGrade {
        exposure: f(v, "exposure").unwrap_or(0.0),
        contrast: f(v, "contrast").unwrap_or(0.0),
        saturation: f(v, "saturation").unwrap_or(0.0),
        temperature: f(v, "temperature").unwrap_or(0.0),
        tint: f(v, "tint").unwrap_or(0.0),
        lift: f(v, "lift").unwrap_or(0.0),
        gamma: f(v, "gamma").unwrap_or(0.0),
        gain: f(v, "gain").unwrap_or(0.0),
    };
    let ids = target_clips(st, v)?;
    let n = with_clips(st, &ids, "color grade", |c| {
        c.effects
            .retain(|x| !matches!(x, Effect::ColorGrade { .. }));
        c.effects.insert(0, g.clone());
    })?;
    out(format!("Graded {n} clips"), json!({}))
}

fn fx_set_keyframes(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "clip_id")?.to_string();
    let prop = req_s(v, "property")?.to_string();
    if !["x", "y", "scale", "rotation", "gain_db"].contains(&prop.as_str()) {
        return Err("property: x, y, scale, rotation, gain_db".into());
    }
    let kfs = v.get("keyframes").and_then(|k| k.as_array()).ok_or("give 'keyframes': [{\"time\":0,\"value\":1},{\"time\":2,\"value\":1.2,\"easing\":\"ease_in_out\"}] (time relative to clip start)")?;
    let parsed: Vec<Keyframe> = kfs
        .iter()
        .map(|k| {
            Ok(Keyframe {
                property: prop.clone(),
                time: req_t(k, "time")?,
                value: f(k, "value").ok_or("keyframe needs 'value'")?,
                easing: k
                    .get("easing")
                    .map(|e| serde_json::from_value(e.clone()))
                    .transpose()
                    .map_err(|_| "easing: linear, ease_in, ease_out, ease_in_out".to_string())?
                    .unwrap_or_default(),
            })
        })
        .collect::<R<_>>()?;
    let n = parsed.len();
    with_clips(st, std::slice::from_ref(&id), "keyframes", |c| {
        c.keyframes.retain(|k| k.property != prop);
        c.keyframes.extend(parsed.clone());
    })?;
    out(format!("{n} keyframes on {id}.{prop}"), json!({}))
}

fn transition_apply(st: &Studio, v: &Value) -> R<Out> {
    let kind = s(v, "kind").unwrap_or("dissolve").to_string();
    let d = t(v, "duration")?.unwrap_or(Rational::new(2, 5));
    let ids = if s(v, "clip_id") == Some("all") || b(v, "all_cuts").unwrap_or(false) {
        st.with(|ws| {
            Ok(ws
                .project
                .main_track()
                .map(|t| t.clips.iter().skip(1).map(|c| c.id.clone()).collect())
                .unwrap_or_default())
        })?
    } else {
        target_clips(st, v)?
    };
    let n = with_clips(st, &ids, &format!("transition {kind}"), |c| {
        c.transition_in = if kind == "cut" || kind == "none" {
            None
        } else {
            Some(Transition {
                kind: kind.clone(),
                duration: d.min(c.duration),
            })
        };
    })?;
    out(
        format!("{kind} ({:.2}s) into {n} clips", d.as_f64()),
        json!({}),
    )
}

// ---------- text / captions ----------

fn text_add_captions(st: &Studio, v: &Value) -> R<Out> {
    let assets: Vec<String> = match s(v, "asset_id") {
        Some(a) => vec![a.into()],
        None => st.with(|ws| {
            Ok(ws
                .project
                .assets
                .values()
                .filter(|a| a.analysis.contains_key("transcript"))
                .map(|a| a.id.clone())
                .collect())
        })?,
    };
    if assets.is_empty() {
        return Err("no transcripts yet: run analyze_transcribe on the speech asset first".into());
    }
    let mut words = vec![];
    st.with(|ws| {
        for id in &assets {
            let a = ws
                .project
                .assets
                .get(id)
                .ok_or_else(|| format!("no asset '{id}'"))?;
            for w in transcript_words(a) {
                let mut parts = source_to_timeline(&ws.project, id, w.start, w.end);
                parts.sort();
                let mut last: Option<Rational> = None;
                for (t0, t1) in parts {
                    // A cut inside a word leaves two pieces side by side: one word.
                    if last.is_some_and(|e| (t0 - e).as_f64().abs() < 0.05) {
                        if let Some(w) = words.last_mut() {
                            let w: &mut Word = w;
                            w.end = t1;
                        }
                    } else {
                        words.push(Word {
                            text: w.text.clone(),
                            start: t0,
                            end: t1,
                        });
                    }
                    last = Some(t1);
                }
            }
        }
        Ok(())
    })?;
    words.sort_by_key(|w| w.start);
    if words.is_empty() {
        return Err("the transcribed asset is not on the timeline (or its words fall outside the used ranges)".into());
    }
    let mut style = CaptionStyle::default();
    if let Some(p) = s(v, "preset") {
        set_caption_preset(&mut style, p)?;
        if p == "bold_box" {
            style.text.box_color = Some("#000000B3".into());
        }
        if p == "phrase" {
            style.text.uppercase = false;
            style.text.animation = TextAnimation::Fade;
        }
    }
    if let Some(m) = f(v, "max_chars") {
        style.max_chars = m as u32;
    }
    apply_text_overrides(&mut style.text, v)?;
    let n = words.len();
    let cap = CaptionTrack {
        id: s(v, "captions_id")
            .map(String::from)
            .unwrap_or_else(|| new_id("cap")),
        name: "Captions".into(),
        words,
        style,
        hidden: false,
    };
    let id = cap.id.clone();
    st.apply(Operation::SetCaptions { captions: cap })?;
    out(
        format!("Captions {id}: {n} words"),
        json!({"captions_id": id, "words": n}),
    )
}

fn text_style_captions(st: &Studio, v: &Value) -> R<Out> {
    let mut cap = st.with(|ws| match s(v, "captions_id") {
        Some(id) => ws
            .project
            .captions
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| format!("no captions '{id}'")),
        None => ws
            .project
            .captions
            .first()
            .cloned()
            .ok_or_else(|| "no captions yet; text_add_captions first".to_string()),
    })?;
    if let Some(p) = s(v, "preset") {
        set_caption_preset(&mut cap.style, p)?;
    }
    if let Some(m) = f(v, "max_chars") {
        cap.style.max_chars = m as u32;
    }
    if let Some(m) = f(v, "max_lines") {
        cap.style.max_lines = m as u32;
    }
    if let Some(h) = b(v, "hidden") {
        cap.hidden = h;
    }
    apply_text_overrides(&mut cap.style.text, v)?;
    let id = cap.id.clone();
    st.apply(Operation::SetCaptions { captions: cap })?;
    out(format!("Restyled captions {id}"), json!({}))
}

/// Swap a run of words that match `from` (case and punctuation aside) for `to`,
/// keeping the time they take. Returns how many places changed.
fn swap_words<T: Clone>(
    words: &mut Vec<T>,
    from: &str,
    to: &str,
    text: impl Fn(&T) -> &str,
    make: impl Fn(&T, &T, &str) -> Vec<T>,
) -> usize {
    let bare = |s: &str| {
        s.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let want: Vec<_> = from.split_whitespace().map(bare).collect();
    let (mut i, mut n) = (0, 0);
    while !want.is_empty() && i + want.len() <= words.len() {
        let run = &words[i..i + want.len()];
        if run.iter().zip(&want).all(|(w, x)| bare(text(w)) == *x) {
            let last = text(&run[run.len() - 1]);
            let end = &last[last.trim_end_matches(['.', ',', '!', '?', ':', ';']).len()..];
            let to = if to.ends_with(['.', ',', '!', '?', ':', ';']) {
                to.to_string()
            } else {
                format!("{to}{end}")
            };
            let new = make(&run[0], &run[run.len() - 1], &to);
            let len = new.len();
            words.splice(i..i + want.len(), new);
            i += len;
            n += 1;
        } else {
            i += 1;
        }
    }
    n
}

/// Correct misheard words in the captions, and in the transcripts they came from
/// so that captions made again are right too.
fn correct_words(st: &Studio, replace: &Value) -> R<Out> {
    let pairs: Vec<(String, String)> = replace
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p["from"].as_str()?.into(), p["to"].as_str()?.trim().into())))
        .collect();
    if pairs.is_empty() || pairs.iter().any(|(_, to): &(String, String)| to.is_empty()) {
        return Err(
            "give 'replace': [{\"from\": \"Lana Cloud\", \"to\": \"Learner Cloud\"}]".into(),
        );
    }
    let spread = cm_analysis::transcribe::spread_words;
    let (caps, assets) = st.with(|ws| {
        let caps: Vec<_> = ws.project.captions.clone();
        let assets: Vec<_> = ws
            .project
            .assets
            .values()
            .filter(|a| a.analysis.contains_key("transcript"))
            .cloned()
            .collect();
        Ok((caps, assets))
    })?;
    let mut n = 0;
    let mut ops = vec![];
    for mut c in caps {
        let mut here = 0;
        for (from, to) in &pairs {
            here += swap_words(
                &mut c.words,
                from,
                to,
                |w| &w.text,
                |a, b, to| {
                    spread(to, a.start.as_f64(), b.end.as_f64())
                        .into_iter()
                        .map(|w| Word {
                            text: w.text,
                            start: Rational::from_secs_f64(w.start),
                            end: Rational::from_secs_f64(w.end),
                        })
                        .collect()
                },
            );
        }
        if here > 0 {
            ops.push(Operation::SetCaptions { captions: c });
        }
        n += here;
    }
    let mut heard = 0;
    for mut a in assets {
        let mut words = transcript_words(&a);
        let mut here = 0;
        for (from, to) in &pairs {
            here += swap_words(
                &mut words,
                from,
                to,
                |w| &w.text,
                |x, y, to| spread(to, x.start, y.end),
            );
        }
        if here > 0 {
            let t = a.analysis.get_mut("transcript").ok_or("no transcript")?;
            t["text"] = json!(words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "));
            t["words"] = json!(words);
            ops.push(Operation::UpdateAsset { asset: a });
        }
        heard += here;
    }
    if ops.is_empty() {
        return Err(format!("\"{}\" is not in the captions or a transcript. Check the exact words with project_inspect", pairs[0].0));
    }
    st.apply(Operation::Batch {
        label: "correct words".into(),
        ops,
    })?;
    out(
        format!("Corrected {} places", n.max(heard)),
        json!({"captions": n, "transcripts": heard}),
    )
}

fn text_set_words(st: &Studio, v: &Value) -> R<Out> {
    if let Some(r) = v.get("replace") {
        return correct_words(st, r);
    }
    // Direct caption authoring/correction: replace the words of a caption track.
    let words: Vec<Word> = serde_json::from_value(
        v.get("words")
            .cloned()
            .ok_or("give 'words': [{text,start,end}]")?,
    )
    .map_err(|e| e.to_string())?;
    let mut cap = st
        .with(|ws| {
            Ok(match s(v, "captions_id") {
                Some(id) => ws.project.captions.iter().find(|c| c.id == id).cloned(),
                None => ws.project.captions.first().cloned(),
            })
        })?
        .unwrap_or(CaptionTrack {
            id: new_id("cap"),
            name: "Captions".into(),
            words: vec![],
            style: CaptionStyle::default(),
            hidden: false,
        });
    let n = words.len();
    cap.words = words;
    let id = cap.id.clone();
    st.apply(Operation::SetCaptions { captions: cap })?;
    out(
        format!("Captions {id}: {n} words"),
        json!({"captions_id": id}),
    )
}

// ---------- audio ----------

fn audio_add_music(st: &Studio, v: &Value) -> R<Out> {
    let id = req_s(v, "asset_id")?;
    let (adur, pdur) = st.with(|ws| {
        Ok((
            ws.project
                .assets
                .get(id)
                .and_then(|a| a.duration)
                .ok_or_else(|| format!("no audio asset '{id}'"))?,
            ws.project.duration(),
        ))
    })?;
    let start = t(v, "start")?.unwrap_or(Rational::ZERO);
    let src_in = t(v, "source_in")?.unwrap_or(Rational::ZERO);
    let want = t(v, "duration")?.unwrap_or(if pdur.is_positive() {
        pdur - start
    } else {
        adur - src_in
    });
    let dur = want.min(adur - src_in);
    let track = match s(v, "track_id") {
        Some(t) => t.to_string(),
        None => ensure_track(st, TrackKind::Audio, "Music")?,
    };
    let mut c = Clip::media(id, src_in, start, dur);
    c.gain_db = f(v, "gain_db").unwrap_or(-10.0);
    c.fade_in = t(v, "fade_in")?.unwrap_or(Rational::new(1, 2));
    c.fade_out = t(v, "fade_out")?.unwrap_or(Rational::from_secs(2)).min(dur);
    c.label = Some("music".into());
    let cid = place_clip(st, &track, c, false)?;
    out(
        format!(
            "Music {cid}: {:.1}s at {} dB",
            dur.as_f64(),
            f(v, "gain_db").unwrap_or(-10.0)
        ),
        json!({"clip_id": cid, "duration": ms(dur)}),
    )
}

fn audio_set_gain(st: &Studio, v: &Value) -> R<Out> {
    let g = f(v, "gain_db").ok_or("missing 'gain_db'")?;
    if let Some(tid) = s(v, "track_id") {
        return timeline_set_track(st, &json!({"track_id": tid, "gain_db": g}));
    }
    let ids = target_clips(st, v)?;
    with_clips(st, &ids, "gain", |c| c.gain_db = g)?;
    out(format!("Gain {g} dB"), json!({}))
}

fn audio_duck(st: &Studio, v: &Value) -> R<Out> {
    let on = b(v, "enabled").unwrap_or(true);
    st.apply(Operation::SetMetadata {
        key: "ducking".into(),
        value: Some(if on { "on" } else { "off" }.into()),
    })?;
    out(
        format!(
            "Ducking {}",
            if on {
                "on: music dips under dialogue"
            } else {
                "off"
            }
        ),
        json!({}),
    )
}

fn audio_normalize(st: &Studio, v: &Value) -> R<Out> {
    let tgt = f(v, "target_lufs").unwrap_or(-14.0);
    project_set_settings(st, &json!({"loudness_target": tgt}))?;
    out(format!("Export loudness target {tgt} LUFS"), json!({}))
}

// ---------- review ----------

fn review_render_frame(st: &Studio, v: &Value) -> R<Out> {
    let tt = req_t(v, "time")?;
    let scale = f(v, "scale").unwrap_or(0.5);
    let (p, dir) = st.with(|ws| Ok((ws.project.clone(), ws.dir.clone())))?;
    let file = cm_media::cached_frame(&p, &dir, tt, scale, st.fonts_dir.clone())
        .map_err(media_err)?
        .path;
    let rel = st.with(|ws| Ok(ws.rel(&file)))?;
    Ok(Out {
        summary: format!("Frame at {:.2}s", tt.as_f64()),
        data: json!({"path": file, "url": format!("/files/{rel}")}),
        image: Some(file),
    })
}

fn review_contact_sheet(st: &Studio, v: &Value) -> R<Out> {
    let (p, dir) = st.with(|ws| Ok((ws.project.clone(), ws.dir.clone())))?;
    let times: Vec<Rational> = match v.get("times").and_then(|t| t.as_array()) {
        Some(a) => a
            .iter()
            .filter_map(|x| serde_json::from_value(x.clone()).ok())
            .collect(),
        None => {
            // A frame a little into each shot (not on the cut itself).
            let fps = p.settings.fps;
            p.main_track()
                .map(|t| {
                    t.clips
                        .iter()
                        .map(|c| {
                            (c.start + (c.duration * Rational::new(1, 3)).min(Rational::new(1, 2)))
                                .snap_to_frame(fps)
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    };
    let file = cm_media::cached_sheet(&p, &dir, &times, st.fonts_dir.clone())
        .map_err(media_err)?
        .path;
    let rel = st.with(|ws| Ok(ws.rel(&file)))?;
    Ok(Out {
        summary: format!("Contact sheet of {} frames", times.len().min(36)),
        data: json!({"path": file, "url": format!("/files/{rel}"), "times": times.iter().map(|t| ms(*t)).collect::<Vec<_>>()}),
        image: Some(file),
    })
}

fn review_render_preview(st: &Studio, v: &Value) -> R<Out> {
    let (p, dir) = st.with(|ws| Ok((ws.project.clone(), ws.dir.clone())))?;
    let a = t(v, "start")?.unwrap_or(Rational::ZERO);
    let b2 = t(v, "end")?.unwrap_or(p.duration());
    let started = std::time::Instant::now();
    let r = cm_media::cached_render(
        &p,
        &cm_media::RenderRequest {
            range: Some((a, b2)),
            output: PathBuf::new(),
            kind: cm_media::Output::Video {
                codec: cm_media::Codec::H264,
                quality: cm_media::Quality::Draft,
            },
            scale: f(v, "scale").unwrap_or(0.5),
            loudnorm: true,
            project_dir: dir,
            fonts_dir: st.fonts_dir.clone(),
        },
    )
    .map_err(media_err)?;
    let file = r.path;
    let took = started.elapsed().as_secs_f64();
    let rel = st.with(|ws| Ok(ws.rel(&file)))?;
    out(
        if r.hit {
            format!("Preview {:.1}s, unchanged since last time", ms(b2 - a))
        } else {
            format!("Preview {:.1}s rendered in {took:.1}s", ms(b2 - a))
        },
        json!({"path": file, "url": format!("/files/{rel}"), "seconds_taken": took, "cached": r.hit}),
    )
}

fn review_run_critic(st: &Studio, v: &Value) -> R<Out> {
    let (p, dir) = st.with(|ws| Ok((ws.project.clone(), ws.dir.clone())))?;
    let render = if b(v, "render").unwrap_or(false) && p.duration().is_positive() {
        let r = cm_media::cached_render(
            &p,
            &cm_media::RenderRequest {
                range: None,
                output: PathBuf::new(),
                kind: cm_media::Output::Video {
                    codec: cm_media::Codec::H264,
                    quality: cm_media::Quality::Draft,
                },
                scale: 0.33,
                loudnorm: true,
                project_dir: dir.clone(),
                fonts_dir: st.fonts_dir.clone(),
            },
        )
        .map_err(media_err)?;
        Some(r.path)
    } else {
        None
    };
    let r = cm_critic::report(&p, render.as_deref());
    st.bus.emit(json!({"type": "critic", "report": r}));
    out(
        format!(
            "Score {}/100, {} — {} findings",
            r.score,
            if r.passed { "PASS" } else { "FAIL" },
            r.findings.len()
        ),
        serde_json::to_value(r).unwrap(),
    )
}

// ---------- export ----------

fn export_presets(_st: &Studio, _v: &Value) -> R<Out> {
    let v: Vec<Value> = cm_critic::PLATFORMS.iter().map(|p| json!({"platform": p.name, "aspect": p.aspect, "ideal_seconds": p.ideal_s, "lufs": p.lufs})).collect();
    out(
        "Platform presets; codecs: h264, h265, av1, vp9, prores, gif; quality: draft|standard|high",
        json!(v),
    )
}

fn export_reveal(_st: &Studio, v: &Value) -> R<Out> {
    let p = crate::reveal::reveal(req_s(v, "path")?)?;
    out(
        format!("Showing {} in the file manager", p.display()),
        json!({"path": p}),
    )
}

fn export_credits(st: &Studio, _v: &Value) -> R<Out> {
    let (md, path) = st.with(|ws| {
        Ok((
            cm_assets::credits_markdown(&ws.project),
            ws.dir.join("credits.md"),
        ))
    })?;
    std::fs::write(&path, &md).map_err(|e| e.to_string())?;
    out(
        format!("Wrote {}", path.display()),
        json!({"path": path, "markdown": md}),
    )
}

fn export_render(st: &Studio, v: &Value) -> R<Out> {
    let codec = cm_media::Codec::parse(s(v, "codec").unwrap_or("h264"))
        .ok_or("codec: h264, h265, av1, vp9, prores, gif")?;
    let quality = match s(v, "quality").unwrap_or("standard") {
        "draft" => cm_media::Quality::Draft,
        "high" => cm_media::Quality::High,
        _ => cm_media::Quality::Standard,
    };
    let (p, dir) = st.with(|ws| Ok((ws.project.clone(), ws.dir.clone())))?;
    // Legal gate: block export when licenses are unknown or incompatible.
    let blockers: Vec<String> = cm_critic::review_project(&p)
        .into_iter()
        .filter(|f| f.category == "legal" && f.severity == cm_critic::Severity::Error)
        .map(|f| f.message)
        .collect();
    if !blockers.is_empty() && !b(v, "force").unwrap_or(false) {
        return Err(format!("Export blocked by license problems: {}. Fix them (or pass force=true for a private draft).", blockers.join(" ")));
    }
    let mut aspects: Vec<Option<Aspect>> = strs(v, "aspects")
        .iter()
        .map(|a| Aspect::parse(a).map(Some).ok_or(format!("bad aspect {a}")))
        .collect::<R<_>>()?;
    if b(v, "all_aspects").unwrap_or(false) {
        aspects = vec![
            Some(Aspect::Vertical),
            Some(Aspect::Square),
            Some(Aspect::Portrait),
            Some(Aspect::Landscape),
        ];
    }
    if aspects.is_empty() {
        aspects.push(None);
    }
    let stem = s(v, "name").map(String::from).unwrap_or_else(|| {
        p.name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect()
    });
    let mut files = vec![];
    for asp in aspects {
        let mut pp = p.clone();
        let tag = match asp {
            Some(a) => {
                let (w, h) = a.resolution();
                pp.settings.width = w;
                pp.settings.height = h;
                format!("-{}", a.label().replace([':', '.'], "x"))
            }
            None => String::new(),
        };
        let file = match (s(v, "output"), asp) {
            (Some(o), None) => native_path(o),
            _ => dir
                .join("renders")
                .join(format!("{stem}{tag}.{}", codec.extension())),
        };
        st.bus.emit(json!({"type": "export_started", "file": file}));
        let r = cm_media::render(
            &pp,
            &cm_media::RenderRequest {
                range: None,
                output: file.clone(),
                kind: cm_media::Output::Video { codec, quality },
                scale: 1.0,
                loudnorm: b(v, "loudnorm").unwrap_or(true),
                project_dir: dir.clone(),
                fonts_dir: st.fonts_dir.clone(),
            },
        )
        .map_err(media_err)?;
        // The render lands on the target by itself except for drafts, which skip
        // the measurement: measure and correct those afterwards.
        let mut lufs = r.lufs;
        if lufs.is_none() && codec != cm_media::Codec::Gif && b(v, "loudnorm").unwrap_or(true) {
            let target = pp.settings.loudness_target;
            if let Ok(l) = cm_analysis::loudness(&file) {
                lufs = Some(l.integrated);
                if l.integrated > -60.0 && (l.integrated - target).abs() > 0.5 {
                    cm_media::apply_audio_gain(&file, target - l.integrated).map_err(media_err)?;
                    lufs = cm_analysis::loudness(&file).ok().map(|l| l.integrated);
                }
            }
        }
        let rel = st.with(|ws| Ok(ws.rel(&file)))?;
        files.push(json!({"path": file, "url": format!("/files/{rel}"), "width": r.width, "height": r.height, "duration": r.duration, "seconds_taken": r.seconds_taken, "lufs": lufs}));
    }
    let credits = export_credits(st, &json!({}))?;
    st.bus.emit(json!({"type": "export_done", "files": files}));
    out(
        format!("Exported {} file(s) + credits.md", files.len()),
        json!({"files": files, "credits": credits.data["path"]}),
    )
}

// ---------- references ----------

/// A helper program on PATH, or where a package manager put it after this
/// process started (winget's links folder): installing yt-dlp while the editor
/// is open works without a restart.
fn find_cmd(cmd: &str) -> Option<PathBuf> {
    let works = |p: &Path| {
        std::process::Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if works(Path::new(cmd)) {
        return Some(PathBuf::from(cmd));
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let p = PathBuf::from(local)
        .join("Microsoft")
        .join("WinGet")
        .join("Links")
        .join(format!("{cmd}.exe"));
    works(&p).then_some(p)
}

/// Download a reference from a link: any page yt-dlp understands (YouTube,
/// TikTok, Instagram, Vimeo, X...) when it is installed, a direct media URL, or
/// the picture a web page shows for itself. Says so when it got only the picture.
fn fetch_reference(url: &str, dir: &Path) -> R<(PathBuf, Option<String>)> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = format!("ref-{}", chrono::Utc::now().timestamp_millis());
    if url_ext(url).is_some_and(|e| IMAGE_EXT.contains(&e.as_str())) {
        return Ok((fetch_picture(url, dir, &stem)?, None));
    }
    let why = match fetch_video(url, dir, &stem) {
        Ok(p) => return Ok((p, None)),
        Err(e) => e,
    };
    let t = content_type(url);
    if t.starts_with("image/") {
        return Ok((fetch_picture(url, dir, &stem)?, None));
    }
    if t.contains("html") {
        if let Some(p) = page_picture(url).and_then(|u| fetch_picture(&u, dir, &stem).ok()) {
            return Ok((
                p,
                Some(format!(
                    "Only the page's picture could be read, not a video. {why}"
                )),
            ));
        }
    }
    Err(why)
}

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

fn url_ext(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let (_, e) = path.rsplit('/').next()?.rsplit_once('.')?;
    Some(e.to_ascii_lowercase())
}

fn content_type(url: &str) -> String {
    std::process::Command::new("curl")
        .args(["-sIL", "--max-time", "20", url])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase())
        .unwrap_or_default()
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("content-type:"))
        .unwrap_or("")
        .trim()
        .to_string()
}

fn fetch_picture(url: &str, dir: &Path, stem: &str) -> R<PathBuf> {
    let ext = url_ext(url).filter(|e| IMAGE_EXT.contains(&e.as_str()));
    let file = dir.join(format!("{stem}.{}", ext.as_deref().unwrap_or("jpg")));
    let o = std::process::Command::new("curl")
        .args([
            "-sSL",
            "--fail",
            "--max-time",
            "60",
            "--max-filesize",
            "50000000",
            "-o",
        ])
        .arg(&file)
        .arg(url)
        .output()
        .map_err(|e| format!("curl not available: {e}"))?;
    if o.status.success() && cm_media::probe(&file).is_ok() {
        return Ok(file);
    }
    let _ = std::fs::remove_file(&file);
    Err("that link did not give a picture that can be read".into())
}

/// The picture a page shows when it is shared (`og:image`).
fn page_picture(url: &str) -> Option<String> {
    let o = std::process::Command::new("curl")
        .args(["-sL", "--max-time", "20", "--max-filesize", "10000000", url])
        .output()
        .ok()?;
    let found = shared_picture(&String::from_utf8_lossy(&o.stdout))?;
    // A page may not send RustCut to another machine on the person's network.
    let origin = |u: &str| u.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
    (found.starts_with("https://") || origin(&found) == origin(url)).then_some(found)
}

fn shared_picture(html: &str) -> Option<String> {
    html.split("<meta")
        .skip(1)
        .filter_map(|t| t.split('>').next())
        .filter(|t| t.contains("\"og:image\"") || t.contains("'og:image'"))
        .find_map(|t| {
            let v = t.split_once("content=")?.1;
            let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let u = v[1..].split(q).next()?.replace("&amp;", "&");
            let web = u.starts_with("https://") || u.starts_with("http://");
            (web && !u.contains(char::is_whitespace)).then_some(u)
        })
}

fn fetch_video(url: &str, dir: &Path, stem: &str) -> R<PathBuf> {
    if let Some(ytdlp) = find_cmd("yt-dlp") {
        let mut c = std::process::Command::new(ytdlp);
        c.args([
            "-f",
            "bv*[height<=720]+ba/b[height<=720]/b",
            "--merge-output-format",
            "mp4",
            "--no-playlist",
            "--no-progress",
            "-o",
        ])
        // The video's title after the stem, so the reference is named for it.
        .arg(dir.join(format!("{stem}--%(title).80B.%(ext)s")))
        .arg("--restrict-filenames")
        .arg(url);
        if let Ok(t) = cm_media::tools() {
            c.arg("--ffmpeg-location").arg(&t.ffmpeg);
        }
        // YouTube needs a JavaScript runtime to sign its streams (403 without).
        if let Some(deno) = find_cmd("deno") {
            c.arg("--js-runtimes")
                .arg(format!("deno:{}", deno.display()));
        }
        let o = c.output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            let err = String::from_utf8_lossy(&o.stderr);
            let hint = if err.contains("403") && find_cmd("deno").is_none() {
                " (YouTube needs a JavaScript runtime: install Deno, e.g. `winget install DenoLand.Deno`)"
            } else {
                ""
            };
            return Err(format!(
                "yt-dlp could not get that link: {}{hint}",
                err.lines().last().unwrap_or("").trim()
            ));
        }
        return std::fs::read_dir(dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(stem))
                    && p.extension().is_some_and(|x| x != "part")
            })
            .ok_or_else(|| "yt-dlp finished but wrote no file".to_string());
    }
    let ext = url_ext(url).filter(|e| MEDIA_EXT.contains(&e.as_str()));
    let is_media = ext.is_some() || {
        let t = content_type(url);
        t.starts_with("video/") || t.starts_with("audio/")
    };
    if !is_media {
        return Err("That link is a web page, not a video file. Install yt-dlp (https://github.com/yt-dlp/yt-dlp) so RustCut can read YouTube, TikTok, Instagram, Vimeo and other links, or give a direct video URL or a local file.".into());
    }
    let file = dir.join(format!("{stem}.{}", ext.as_deref().unwrap_or("mp4")));
    let o = std::process::Command::new("curl")
        .args(["-sSL", "--fail", "--max-filesize", "2000000000", "-o"])
        .arg(&file)
        .arg(url)
        .output()
        .map_err(|e| format!("curl not available: {e}"))?;
    if !o.status.success() {
        let _ = std::fs::remove_file(&file);
        return Err(format!(
            "download failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(file)
}

fn reference_add(st: &Studio, v: &Value) -> R<Out> {
    let src = req_s(v, "source")?.trim();
    let is_url = src.starts_with("http://") || src.starts_with("https://");
    let dir = st.with(|ws| Ok(ws.cm_dir().join("references")))?;
    let mut only_picture = None;
    let path = if is_url {
        let (p, note) = fetch_reference(src, &dir)?;
        only_picture = note;
        p
    } else {
        let p = native_path(src);
        if !p.is_file() {
            return Err(format!("no file at {src}"));
        }
        p
    };
    let lic = License {
        id: crate::reference::REFERENCE_LICENSE.into(),
        source_url: is_url.then(|| src.to_string()),
        author: None,
        attribution: None,
        provider: Some("reference".into()),
        fetched_at: Some(chrono::Utc::now().to_rfc3339()),
        commercial_ok: false,
        requires_attribution: false,
    };
    let info = import_one(st, &path, Some(lic))?;
    let id = info["id"].as_str().unwrap_or_default().to_string();
    let name = format!(
        "Reference: {}",
        s(v, "name").map(String::from).unwrap_or_else(|| path
            .file_stem()
            .map(|x| x.to_string_lossy().to_string())
            .map(|n| match n.split_once("--") {
                Some((pre, title)) if pre.starts_with("ref-") => title.replace('_', " "),
                _ => n,
            })
            .unwrap_or_default())
    );
    let mut a = st.with(|ws| {
        ws.project
            .assets
            .get(&id)
            .cloned()
            .ok_or_else(|| "gone".to_string())
    })?;
    a.name = name.clone();
    if let Some(n) = s(v, "note") {
        a.analysis.insert("reference_note".into(), json!(n));
    }
    let has_audio = a.has_audio;
    let is_picture = a.kind == AssetKind::Image;
    let duration = a.duration.map(|d| d.as_f64()).unwrap_or(0.0);
    st.apply(Operation::UpdateAsset { asset: a })?;
    if is_picture {
        let look = cm_media::look(&path)
            .ok()
            .map(|(b, s)| json!({"brightness": b, "saturation": s, "description":
                format!("A picture to follow: brightness {:.0}%, saturation {:.0}%.", b * 100.0, s * 100.0)}));
        update_asset_analysis(st, &id, "reference_look", json!(look))?;
        return Ok(Out {
            summary: format!("{name}. A picture to follow, for its look, layout and lettering."),
            data: json!({"asset_id": id, "kind": "image", "look": look, "note": only_picture,
                         "next": "Look at it, say in project_write_plan what you take from it (colours, framing, type, mood), then match it with fx_color_grade or fx_apply_look and text styles. Compare with review_render_frame."}),
            image: Some(path),
        });
    }
    if duration <= 0.0 {
        return Err("the reference has no duration; is it a video?".into());
    }

    let cuts: Vec<f64> = serde_json::from_value(
        analyze_scenes(st, &json!({"asset_id": id, "threshold": 0.3}))?.data["cuts"].clone(),
    )
    .unwrap_or_default();
    let (beats, bpm) = if has_audio {
        let b = cached_or(st, &id, "beats", |p| {
            cm_analysis::beats(p)
                .map(|b| serde_json::to_value(b).unwrap())
                .map_err(media_err)
        })?;
        (
            serde_json::from_value::<Vec<f64>>(b["beats"].clone()).unwrap_or_default(),
            b["bpm"].as_f64().filter(|x| *x > 0.0),
        )
    } else {
        (vec![], None)
    };
    let lufs = if has_audio {
        cm_analysis::loudness(&path)
            .ok()
            .map(|l| l.integrated)
            .filter(|l| *l > -60.0)
    } else {
        None
    };
    let frames_src = st
        .with(|ws| {
            Ok(ws
                .project
                .assets
                .get(&id)
                .and_then(|a| a.proxy.clone())
                .map(|p| ws.resolve(&p)))
        })?
        .filter(|p| p.is_file())
        .unwrap_or_else(|| path.clone());
    let look = cm_media::look(&frames_src).ok();
    let prof = crate::reference::profile(duration, &cuts, &beats, bpm, lufs, look);
    update_asset_analysis(st, &id, "reference_profile", prof.clone())?;

    // The middle of each shot (up to 24, spread across the video), for the eye.
    let mut edges = vec![0.0];
    edges.extend(cuts.iter().copied());
    edges.push(duration);
    let mids: Vec<f64> = edges.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect();
    let step = (mids.len() as f64 / 24.0).max(1.0);
    let picks: Vec<f64> = (0..mids.len().min(24))
        .map(|i| mids[(i as f64 * step) as usize])
        .collect();
    let sheet = dir.join(format!("{id}-sheet.jpg"));
    let image = cm_media::source_sheet(&frames_src, &picks, &sheet, 320)
        .ok()
        .map(|_| sheet.clone());
    let rel = st.with(|ws| Ok(ws.rel(&sheet)))?;
    Ok(Out {
        summary: format!("{name}. {}", prof["description"].as_str().unwrap_or("")),
        data: json!({"asset_id": id, "profile": prof, "sheet_url": image.as_ref().map(|_| format!("/files/{rel}")),
                     "next": "Plan the edit to match: project_write_plan with this pacing; after assembly, review_compare_reference."}),
        image,
    })
}

fn reference_list(st: &Studio, _v: &Value) -> R<Out> {
    let refs: Vec<Value> = st.with(|ws| {
        Ok(ws
            .project
            .assets
            .values()
            .filter(|a| a.license.as_ref().is_some_and(|l| l.id == crate::reference::REFERENCE_LICENSE))
            .map(|a| json!({"asset_id": a.id, "name": a.name, "source": a.license.as_ref().and_then(|l| l.source_url.clone()),
                            "note": a.analysis.get("reference_note"), "profile": a.analysis.get("reference_profile").or(a.analysis.get("reference_look"))}))
            .collect())
    })?;
    out(
        format!("{} reference(s)", refs.len()),
        json!({"references": refs}),
    )
}

fn review_compare_reference(st: &Studio, v: &Value) -> R<Out> {
    let (reference, name, duration, cuts, beats, bpm) = st.with(|ws| {
        let p = &ws.project;
        let a = match s(v, "reference_id") {
            Some(id) => p.assets.get(id).ok_or_else(|| format!("no asset '{id}'"))?,
            None => p
                .assets
                .values()
                .find(|a| a.analysis.contains_key("reference_profile"))
                .ok_or("No reference yet. Add one with reference_add.")?,
        };
        let prof = a
            .analysis
            .get("reference_profile")
            .cloned()
            .ok_or_else(|| {
                format!(
                    "'{}' has not been analysed as a reference; call reference_add",
                    a.name
                )
            })?;
        let duration = p.duration().as_f64();
        let cuts = cm_critic::project_picture_cuts(p);
        // The music bed's beats, moved onto the timeline.
        let (mut beats, mut bpm) = (vec![], None);
        if let Some((c, an)) = p
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .flat_map(|t| &t.clips)
            .find_map(|c| match &c.source {
                ClipSource::Media { asset_id, .. } => p
                    .assets
                    .get(asset_id)
                    .and_then(|a| a.analysis.get("beats"))
                    .map(|b| (c, b.clone())),
                _ => None,
            })
        {
            let src_in = match &c.source {
                ClipSource::Media { source_in, .. } => source_in.as_f64(),
                _ => 0.0,
            };
            let (s0, s1) = (c.start.as_f64(), (c.start + c.duration).as_f64());
            bpm = an["bpm"].as_f64();
            beats = an["beats"]
                .as_array()
                .map(|b| {
                    b.iter()
                        .filter_map(|x| x.as_f64())
                        .map(|x| x - src_in + s0)
                        .filter(|x| *x >= s0 && *x <= s1)
                        .collect()
                })
                .unwrap_or_default();
        }
        Ok((prof, a.name.clone(), duration, cuts, beats, bpm))
    })?;
    if duration <= 0.0 {
        return Err("the timeline is empty".into());
    }
    let c = crate::reference::compare_with_music(&reference, duration, &cuts, &beats, bpm);
    let first = c["advice"][0].as_str().unwrap_or("").to_string();
    out(format!("Against {name}: {first}"), c)
}

// ---------- skills ----------

fn skills_list(st: &Studio, _v: &Value) -> R<Out> {
    let all = st.skills();
    out(
        format!("{} skills", all.len()),
        serde_json::to_value(&all).unwrap(),
    )
}

fn skills_read(st: &Studio, v: &Value) -> R<Out> {
    let n = req_s(v, "name")?;
    let sk = st
        .skills()
        .into_iter()
        .find(|s| s.name == n)
        .ok_or_else(|| format!("no skill '{n}'. Call skills_list."))?;
    let mut d = json!({"name": sk.name, "markdown": sk.body, "tools": sk.tools});
    if sk.is_own() {
        d["file"] = sk.source.clone().into();
        d["note"] = "One of the person's own guides, not RustCut's. It may name scripts beside its file, or commands of another program: use them only if you can run programs and the person asked for it. Otherwise follow the ideas with RustCut's tools, and say which part you could not do.".into();
    }
    out(format!("Skill {n}"), d)
}

fn skills_recommend(st: &Studio, v: &Value) -> R<Out> {
    let r = cm_skills::recommend(&st.skills(), req_s(v, "brief")?);
    out(
        format!(
            "Recommended: {}",
            r.skills
                .iter()
                .map(|x| x.0.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        serde_json::to_value(r).unwrap(),
    )
}

// ---------- UI (operate the editor tab) ----------

const UI_TIMEOUT: Duration = Duration::from_secs(15);

fn ui(st: &Studio, action: &str, v: &Value) -> R<Out> {
    let r = st.ui.request(&st.bus, action, v.clone(), UI_TIMEOUT)?;
    out(
        format!(
            "ui {action}: {}",
            r.get("summary").and_then(|s| s.as_str()).unwrap_or("ok")
        ),
        r,
    )
}
fn ui_navigate(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "navigate", v)
}
fn ui_snapshot(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "snapshot", v)
}
fn ui_click(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "click", v)
}
fn ui_type(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "type", v)
}
fn ui_drag(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "drag", v)
}
fn ui_scroll(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "scroll", v)
}
fn ui_key(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "key", v)
}
fn ui_point(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "point", v)
}
fn ui_say(st: &Studio, v: &Value) -> R<Out> {
    st.bus
        .emit(json!({"type": "agent_say", "text": req_s(v, "text")?}));
    out("said", json!({}))
}
fn ui_seek(st: &Studio, v: &Value) -> R<Out> {
    ui(st, "seek", v)
}

// ---------- registry ----------

macro_rules! tool {
    ($name:literal, $desc:literal, $schema:expr, $run:expr) => {
        Tool {
            name: $name,
            description: $desc,
            schema: || $schema,
            run: $run,
        }
    };
}

/// Every tool, in the order agents see them.
pub fn registry() -> Vec<Tool> {
    tools().to_vec()
}

/// [`registry`] without the copy: built once.
pub fn tools() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(build_registry)
}

/// The tool with this name.
pub fn find(name: &str) -> Option<&'static Tool> {
    static BY_NAME: OnceLock<HashMap<&'static str, &'static Tool>> = OnceLock::new();
    BY_NAME
        .get_or_init(|| tools().iter().map(|t| (t.name, t)).collect())
        .get(name)
        .copied()
}

fn build_registry() -> Vec<Tool> {
    vec![
        // project
        tool!("project_create", "Create a new project folder and open it. Start every edit here (or project_open).", obj(vec![("name", st("Project name"), true), ("aspect", en("Output frame", &["9:16", "1:1", "4:5", "16:9", "2.39:1"]), false), ("fps", time("Frame rate, default 30"), false), ("dir", st("Folder (default projects/<name>)"), false)]), project_create),
        tool!("project_open", "Open a *.rustcut.json project (file or folder).", obj(vec![("path", st("Project file or folder"), true)]), project_open),
        tool!("project_inspect", "Compact view of the project: settings, tracks, clips with ids and times, captions, assets. Call this to get ids. Fields at their default (speed 1, fit fill, gain 0, no effects...) are left out. On a long edit ask for less: {\"clips_from\": 30, \"clips_to\": 45, \"fields\": \"brief\"}.", obj(vec![("clips_from", time("only clips that end after this timeline time"), false), ("clips_to", time("only clips that start before this timeline time"), false), ("track_id", st("only this track's clips"), false), ("fields", en("brief = clip ids, times, source and label, and asset ids, names and durations; default full", &["brief", "full"]), false)]), project_inspect),
        tool!("project_get_json", "Full raw project JSON (large).", obj(vec![]), project_get_json),
        tool!("project_set_settings", "Change aspect/resolution, fps, loudness target or background color.", obj(vec![("aspect", en("Output frame", &["9:16", "1:1", "4:5", "16:9", "2.39:1"]), false), ("width", num("px"), false), ("height", num("px"), false), ("fps", time("fps"), false), ("loudness_target", num("LUFS, -14 social, -23 broadcast"), false), ("background", st("#RRGGBB"), false)]), project_set_settings),
        tool!("project_set_brief", "Record the creative brief. Returns recommended skills and a plan skeleton.", obj(vec![("goal", st("What the video must achieve"), true), ("platform", st("tiktok, reels, shorts, youtube, linkedin, x, trailer..."), false), ("target_duration", time("Target length"), false), ("tone", st("e.g. energetic, cinematic, warm"), false), ("audience", st("Who it is for"), false)]), project_set_brief),
        tool!("project_write_plan", "Save the edit plan (Markdown: hook, structure, shot list, music, look, captions). Required before assembly.", obj(vec![("markdown", st("The plan"), true)]), project_write_plan),
        tool!("project_set_metadata", "Set a project flag (e.g. non_commercial=true).", obj(vec![("key", st("key"), true), ("value", st("value; omit to delete"), false)]), project_set_metadata),
        tool!("project_undo", "Undo the last edit.", obj(vec![]), project_undo),
        tool!("project_redo", "Redo the last undone edit.", obj(vec![]), project_redo),
        tool!("project_history", "Recent edit history.", obj(vec![]), project_history),
        tool!("project_save_version", "Snapshot the project as a named version (do this before each revision pass).", obj(vec![("label", st("e.g. pass 1"), false)]), project_save_version),
        tool!("project_list_versions", "List saved versions.", obj(vec![]), project_list_versions),
        tool!("project_restore_version", "Restore a saved version (undoable).", obj(vec![("version", st("version id or prefix"), true)]), project_restore_version),
        tool!("project_diff_versions", "What changed between version a and b (or the current project).", obj(vec![("a", st("version id"), true), ("b", st("version id; default current"), false)]), project_diff_versions),
        tool!("project_apply_ops", "Expert escape hatch: apply raw Operations atomically (see the operation JSON schema).", obj(vec![("ops", arr("Operation objects", json!({"type": "object"})), true), ("label", st("history label"), false)]), project_apply_ops),
        tool!("project_batch", "Run many tool calls in one go: far faster than one call at a time, one undo step, all or nothing by default. Use it whenever you know the next few edits. Later calls can use earlier results, e.g. {\"label\": \"rough cut\", \"calls\": [{\"tool\": \"timeline_add_clip\", \"args\": {\"asset_id\": \"a1\", \"duration\": 2}}, {\"tool\": \"fx_apply\", \"args\": {\"clip_ids\": [\"$0.clip_id\"], \"effect\": {\"type\": \"vignette\", \"strength\": 0.3}}}]}. End with project_inspect or review_contact_sheet to see the result in the same reply. Not for ui_*, export_*, undo or another batch.", crate::batch::schema(), crate::batch::project_batch),
        // assets
        tool!("assets_import", "Import media files or whole folders (video, audio, images). Probes, thumbnails and proxies them.", obj(vec![("paths", arr("Files or folders", json!({"type": "string"})), true)]), assets_import),
        tool!("assets_list", "List imported assets with ids, kinds, durations and analysis available.", obj(vec![]), assets_list),
        tool!("assets_providers", "Free-asset providers and whether their API keys are set.", obj(vec![]), assets_providers),
        tool!("assets_search", "Search free stock video, images, music or sound effects with licenses.", obj(vec![("query", st("Concrete visual nouns + mood, e.g. 'aerial city night'"), true), ("kind", en("What to find", &["video", "image", "audio", "music", "sfx"]), false), ("orientation", en("Defaults to the project's", &["portrait", "landscape", "square"]), false), ("provider", st("pexels, pixabay, openverse, freesound"), false), ("limit", num("max hits per provider"), false)]), assets_search),
        tool!("assets_set_license", "Record the license of media you imported yourself (a film, a friend's footage, your own clips), so the critic's legal check and credits.md are right. Undoable.", obj(vec![("asset_id", st("asset"), true), ("license", st("CC0, CC-BY-4.0, CC-BY-SA-4.0, CC-BY-NC-4.0, Public-Domain or Own"), true), ("author", st("who made it"), false), ("source_url", st("where it came from"), false), ("title", st("the work's title, used in credits"), false), ("attribution", st("exact credit line, if the license asks for one"), false)]), assets_set_license),
        tool!("assets_fetch", "Download search hits into the project and record their licenses in the ledger.", obj(vec![("refs", arr("refs from assets_search, e.g. pexels:123", json!({"type": "string"})), true), ("allow_non_commercial", boo("only for non-commercial projects"), false)]), assets_fetch),
        // analysis
        tool!("analyze_transcribe", "Speech to text with word timings (local Whisper first). Needed for captions, filler removal and transcript editing.", obj(vec![("asset_id", st("asset with speech"), true), ("language", st("ISO code, default auto"), false), ("start", num("source seconds: transcribe only from here (long recordings: only the part you use)"), false), ("end", num("source seconds, with start"), false)]), analyze_transcribe),
        tool!("analyze_silence", "Find silent stretches in an asset.", obj(vec![("asset_id", st("asset"), true), ("threshold_db", num("default -35"), false), ("min_duration", num("seconds, default 0.4"), false)]), analyze_silence),
        tool!("reference_add", "Study a reference the user wants the edit to follow: a video, a picture, or a link to either (YouTube, TikTok, Instagram, Vimeo... via yt-dlp, a direct file, or a web page such as a Pinterest pin, whose picture is read). A picture is returned to look at, with its brightness and saturation. For a video it measures pacing (shot count and lengths, first cut, whether it speeds up), cut-on-beat rate and tempo, brightness, saturation and loudness, and returns a contact sheet of its shots to look at. For study only: it can't go on the timeline.", obj(vec![("source", st("file path or URL"), true), ("name", st("short label"), false), ("note", st("what to take from it, e.g. 'the pacing and captions'"), false)]), reference_add),
        tool!("reference_list", "References in this project with their measured style.", obj(vec![]), reference_list),
        tool!("review_compare_reference", "Measure the current edit against a reference: shot length ratio, target shot count, opening, pace and beat sync, with concrete advice.", obj(vec![("reference_id", st("asset id; default the first reference"), false)]), review_compare_reference),
        tool!("analyze_scenes", "Find shot changes inside a long clip.", obj(vec![("asset_id", st("asset"), true), ("threshold", num("0..1, default 0.35"), false)]), analyze_scenes),
        tool!("analyze_beats", "Tempo, beat grid, downbeats and drops of a music asset.", obj(vec![("asset_id", st("music asset"), true)]), analyze_beats),
        tool!("analyze_loudness", "Integrated LUFS, loudness range and true peak of an asset.", obj(vec![("asset_id", st("asset"), true)]), analyze_loudness),
        tool!("analyze_reframe", "Auto-reframe: find each clip's point of interest and set transform.focus so crops to other aspects keep the subject.", obj(vec![("clip_id", st("one clip; default all"), false)]), analyze_reframe),
        // timeline
        tool!("timeline_add_clip", "Put an asset on the timeline. Video/images go to the main track (appended if no start), audio to an audio track, track_kind=overlay for B-roll/PiP.", obj(vec![("asset_id", st("asset id"), true), ("start", time("timeline position; default end of track"), false), ("source_in", time("where in the source to start"), false), ("duration", time("length on the timeline; default rest of source"), false), ("speed", num("playback speed"), false), ("track_id", st("explicit track"), false), ("track_kind", en("track kind", &["video", "overlay", "audio"]), false), ("ripple", boo("push later clips right"), false), ("fit", en("frame fill", &["fill", "fit", "blur_fill", "stretch"]), false), ("scale", num("overlay size, e.g. 0.4 for PiP"), false), ("label", st("note"), false)]), timeline_add_clip),
        tool!("timeline_add_text", "Add a title/text clip with a style preset and animation. Wrap one word in *stars* to color it with highlight_color (the creator-caption accent), e.g. \"the life of *nairobi*\"; use \\n for a line break.", obj(vec![("text", st("the words; *word* = accent color, \\n = new line"), true), ("start", time("when"), false), ("duration", time("how long; default reading time"), false), ("preset", en("style", TEXT_PRESETS), false), ("position", any("top|center|bottom|lower_third|caption_safe or {custom:{x,y}}"), false), ("animation", en("in/out animation", &["none", "fade", "pop", "slide_up", "typewriter", "blur"]), false), ("color", st("#RRGGBB"), false), ("highlight_color", st("#RRGGBB"), false), ("box_color", st("#RRGGBBAA background box"), false), ("size", num("fraction of frame height, 0.04-0.1"), false), ("font", st("font family"), false), ("uppercase", boo("uppercase"), false)]), timeline_add_text),
        tool!("timeline_add_color", "Add a solid color card (title backgrounds, dips).", obj(vec![("color", st("#RRGGBB"), false), ("start", time("when; default end"), false), ("duration", time("length"), false)]), timeline_add_color),
        tool!("timeline_add_track", "Add a track.", obj(vec![("kind", en("kind", &["video", "audio", "text", "overlay"]), true), ("name", st("name"), false), ("role", en("audio role for mixing", &["dialogue", "music", "sfx"]), false)]), timeline_add_track),
        tool!("timeline_set_track", "Mute/lock/hide a track, set its gain or audio role.", obj(vec![("track_id", st("track"), true), ("muted", boo(""), false), ("locked", boo(""), false), ("hidden", boo(""), false), ("gain_db", num(""), false), ("role", en("", &["dialogue", "music", "sfx"]), false), ("name", st(""), false)]), timeline_set_track),
        tool!("timeline_split", "Split a clip at a timeline time.", obj(vec![("clip_id", st("clip"), true), ("at", time("timeline time inside the clip"), true)]), timeline_split),
        tool!("timeline_trim", "Trim a clip's start or end. delta>0 shortens, <0 extends. Ripple (default) keeps the track gapless.", obj(vec![("clip_id", st("clip"), true), ("edge", en("which edge", &["start", "end"]), true), ("delta", time("seconds to remove"), false), ("to", time("or the new edge time"), false), ("ripple", boo("default true"), false)]), timeline_trim),
        tool!("timeline_move", "Move a clip to a new start (and optionally another track).", obj(vec![("clip_id", st("clip"), true), ("start", time("new start"), true), ("track_id", st("destination track"), false)]), timeline_move),
        tool!("timeline_delete", "Delete clips; ripple (default) closes the gap.", obj(vec![("clip_ids", arr("clips", json!({"type": "string"})), true), ("ripple", boo("default true"), false)]), timeline_delete),
        tool!("timeline_roll", "Roll edit: move the cut after this clip, trading length with the next clip.", obj(vec![("clip_id", st("left clip"), true), ("delta", time("seconds; + moves the cut later"), true)]), timeline_roll),
        tool!("timeline_slip", "Slip: show a different part of the source without moving the clip.", obj(vec![("clip_id", st("clip"), true), ("delta", time("source offset change"), true)]), timeline_slip),
        tool!("timeline_slide", "Slide a clip in time, trimming neighbours so nothing else moves.", obj(vec![("clip_id", st("clip"), true), ("delta", time("seconds"), true)]), timeline_slide),
        tool!("timeline_set_speed", "Change a clip's speed (0.5 = slow motion). Ripple keeps later clips attached.", obj(vec![("clip_id", st("clip"), true), ("speed", num("0.05..100"), true), ("ripple", boo("default true"), false)]), timeline_set_speed),
        tool!("timeline_update_clip", "Patch any clip fields: opacity, fit, transform{x,y,scale,rotation,crop,focus,flip_h}, gain_db, mute, reverse, fade_in, fade_out, label.", obj(vec![("clip_id", st("clip"), true), ("patch", json!({"type": "object", "description": "fields to change, e.g. {\"transform\":{\"scale\":1.15},\"fade_out\":1}"}), true)]), timeline_update_clip),
        tool!("timeline_split_screen", "Show a screenshot, page or clip while the speaker keeps talking: it slides into the top of a vertical frame (the right of a wide one) and the speaker moves to the other half, then both go back. e.g. {\"asset_id\": \"a1\", \"on_word\": \"website\", \"duration\": 4}", obj(vec![("asset_id", st("picture or video to show"), true), ("at", time("timeline time; or use on_word"), false), ("on_word", st("a word or short phrase that is said, e.g. \"claude\""), false), ("nth", num("which time it is said, default 1"), false), ("duration", time("default 4"), false), ("source_in", time("where to start in a video"), false), ("speaker", en("where the speaker goes: bottom (default) or top in a vertical frame, left (default) or right in a wide one", &["bottom", "top", "left", "right"]), false)]), crate::reel::timeline_split_screen),
        tool!("timeline_hide_jump_cuts", "Fix the jump where a piece of a recording was cut out. With cover_asset_ids, B-roll goes over each cut while the voice carries on underneath (best). Without, every other piece is framed tighter so the cut looks meant. Run it after timeline_remove_silence.", obj(vec![("cover_asset_ids", arr("B-roll to lay over the cuts, used in turn", json!({"type": "string"})), false), ("clip_ids", arr("only these incoming clips; default every jump cut", json!({"type": "string"})), false), ("zoom", num("tighter framing, 1.05..1.6, default 1.12"), false)]), crate::reel::timeline_hide_jump_cuts),
        tool!("timeline_close_gaps", "Slide clips left to remove gaps on a track (default main).", obj(vec![("track_id", st("track"), false)]), timeline_close_gaps),
        tool!("timeline_remove_ranges", "Cut time ranges out of the whole timeline (all unlocked tracks and captions), rippling.", obj(vec![("ranges", arr("ranges", json!({"type": "object", "properties": {"start": {"type": "number"}, "end": {"type": "number"}}})), true)]), timeline_remove_ranges),
        tool!("timeline_remove_silence", "Jump-cut out silences from speech clips on the timeline (keeps a little padding).", obj(vec![("asset_id", st("default: all main-track speech"), false), ("threshold_db", num("default -35"), false), ("min_duration", num("default 0.35s"), false), ("padding", num("seconds kept around speech, default 0.12"), false)]), timeline_remove_silence),
        tool!("timeline_remove_fillers", "Remove um/uh filler words found in transcripts.", obj(vec![]), timeline_remove_fillers),
        tool!("timeline_cut_to_beats", "Montage: cut the given shots on the music's beat grid (faster after drops) and lay the music under it.", obj(vec![("asset_ids", arr("shots in order", json!({"type": "string"})), true), ("music_asset_id", st("music asset"), true), ("every_n_beats", num("beats per shot, default 2"), false), ("max_duration", num("seconds"), false)]), timeline_cut_to_beats),
        tool!("timeline_add_marker", "Add a timeline marker.", obj(vec![("time", time("when"), true), ("label", st("note"), false)]), timeline_add_marker),
        // fx
        tool!("fx_list", "All effects, looks, transitions, text and caption presets with guidance.", obj(vec![]), fx_list),
        tool!("fx_apply", "Apply an effect to clips (replaces the same effect type).", obj(vec![("clip_ids", arr("clip ids or [\"all\"]", json!({"type": "string"})), true), ("effect", json!({"type": "object", "description": "e.g. {\"type\":\"zoom\",\"from\":1,\"to\":1.15} or {\"type\":\"vignette\",\"strength\":0.3}"}), true)]), fx_apply),
        tool!("fx_remove", "Remove an effect type from clips.", obj(vec![("clip_ids", arr("clips", json!({"type": "string"})), true), ("type", st("effect type"), true)]), fx_remove),
        tool!("fx_apply_look", "Apply a built-in grading look to clips (default all).", obj(vec![("name", st("look name, see fx_list"), true), ("strength", num("0..1, default 0.85"), false), ("clip_ids", arr("clips", json!({"type": "string"})), false)]), fx_apply_look),
        tool!("fx_color_grade", "Primary color correction on clips.", obj(vec![("clip_ids", arr("clips or [\"all\"]", json!({"type": "string"})), true), ("exposure", num("stops"), false), ("contrast", num("-1..1"), false), ("saturation", num("-1..1"), false), ("temperature", num("-1 cool..1 warm"), false), ("tint", num("-1..1"), false), ("lift", num("-1..1"), false), ("gamma", num("-1..1"), false), ("gain", num("-1..1"), false)]), fx_color_grade),
        tool!("fx_set_keyframes", "Animate a clip property over time (times relative to clip start).", obj(vec![("clip_id", st("clip"), true), ("property", en("property", &["x", "y", "scale", "rotation", "gain_db"]), true), ("keyframes", arr("[{time,value,easing}]", json!({"type": "object"})), true)]), fx_set_keyframes),
        tool!("transition_apply", "Transition into clips from the previous clip (clip_id \"all\" = every cut). kind \"cut\" removes.", obj(vec![("clip_ids", arr("incoming clips or [\"all\"]", json!({"type": "string"})), true), ("kind", st("see fx_list transitions"), true), ("duration", time("default 0.4"), false)]), transition_apply),
        // text
        tool!("fx_punch_in", "Punch in on a spoken word: a fast zoom that lands on the cue, holds, and eases back. Use it on 3-5 lines a minute, never constantly. Zooms towards the clip's focus point, so run analyze_reframe first. e.g. {\"on_word\": \"free\", \"zoom\": 1.18}", obj(vec![("at", time("timeline time; or use on_word"), false), ("on_word", st("a word or short phrase that is said, e.g. \"claude\""), false), ("nth", num("which time it is said, default 1"), false), ("zoom", num("1.02..2, default 1.15"), false), ("hold", num("seconds to stay in, default 1.2"), false), ("rise", num("seconds to get there, default 0.2; 0 = instant"), false), ("clip_id", st("default: the main clip at that time"), false)]), crate::reel::fx_punch_in),
        tool!("text_add_captions", "Build animated captions from transcripts of assets on the timeline.", obj(vec![("asset_id", st("default: all transcribed"), false), ("preset", en("karaoke, pop, phrase, bold_box; keyword = words appear as said, the key word coloured; layered = small line with the key word big in serif italic; typewriter = typed in time with the voice; flip = each word flips in; burst = the line flies apart as it ends", CAPTION_PRESETS), false), ("max_chars", num("per line"), false), ("highlight_color", st("#RRGGBB"), false), ("color", st("#RRGGBB"), false), ("size", num("fraction of height"), false), ("position", any("caption_safe (default), bottom, center, top or {custom:{x,y}}"), false), ("uppercase", boo(""), false), ("font", st(""), false)]), text_add_captions),
        tool!("text_style_captions", "Restyle existing captions.", obj(vec![("captions_id", st("default first"), false), ("preset", en("", CAPTION_PRESETS), false), ("highlight_color", st(""), false), ("color", st(""), false), ("size", num(""), false), ("position", any(""), false), ("uppercase", boo(""), false), ("hidden", boo(""), false), ("max_chars", num(""), false), ("max_lines", num(""), false)]), text_style_captions),
        tool!("text_set_words", "Correct misheard caption words with replace, or write a caption track directly with words (timeline times). e.g. {\"replace\": [{\"from\": \"Lana Cloud\", \"to\": \"Learner Cloud\"}]}", obj(vec![("replace", arr("[{from,to}]: every place these words are said, in captions and transcripts; keeps the timing", json!({"type": "object"})), false), ("words", arr("[{text,start,end}]: replaces the whole track", json!({"type": "object"})), false), ("captions_id", st("track to replace"), false)]), text_set_words),
        // audio
        tool!("audio_get_sounds", "Download the real sound recordings (mouse clicks, camera shutters, keyboards, whooshes, impacts, bells...) to this computer, once for all projects. All CC0: free for any use, no credit needed. Skips what is already here. e.g. {}", obj(vec![("sounds", arr("only these; default all", json!({"type": "string"})), false)]), crate::reel::audio_get_sounds),
        tool!("audio_add_sfx", "Add a sound effect: a real CC0 recording once audio_get_sounds has run, else a built-in stand-in. Its loudest moment lands exactly on the cue and it sits under the voice. auto=true places them for the whole edit from what is on screen: titles, moving transitions, punch-ins, pictures on top; running it again replaces them. e.g. {\"sound\": \"pop\", \"on_word\": \"free\"} or {\"auto\": true}", obj(vec![("sound", en("impact = hook or big claim, riser = ends on a reveal, whoosh = scene change, swish = punch-in, pop = text or sticker, click = cursor, typing = typed text, shutter = photo or screenshot, ding = call to action, sparkle = a win, notification = a message pops up, cash = a price or a sale", &["impact", "riser", "whoosh", "swish", "pop", "click", "typing", "shutter", "ding", "sparkle", "notification", "cash"]), false), ("at", time("timeline time; or use on_word"), false), ("on_word", st("a word or short phrase that is said, e.g. \"claude\""), false), ("nth", num("which time it is said, default 1"), false), ("auto", boo("place sounds across the whole edit"), false), ("gain_db", num("default: a level that suits the sound"), false)]), crate::reel::audio_add_sfx),
        tool!("audio_add_music", "Lay a music bed (default: whole edit, -10 dB, fades).", obj(vec![("asset_id", st("music asset"), true), ("start", time(""), false), ("source_in", time("start point in the song"), false), ("duration", time(""), false), ("gain_db", num("default -10"), false), ("fade_in", time(""), false), ("fade_out", time(""), false)]), audio_add_music),
        tool!("audio_set_gain", "Set gain on clips or a track.", obj(vec![("gain_db", num("dB"), true), ("clip_ids", arr("clips", json!({"type": "string"})), false), ("track_id", st("track"), false)]), audio_set_gain),
        tool!("audio_duck", "Turn automatic music ducking under dialogue on/off (default on).", obj(vec![("enabled", boo(""), true)]), audio_duck),
        tool!("audio_normalize", "Set export loudness target.", obj(vec![("target_lufs", num("-14 social, -16 web video, -23 broadcast"), true)]), audio_normalize),
        // review
        tool!("review_render_frame", "Render the composite frame at a time and LOOK at it.", obj(vec![("time", time("timeline time"), true), ("scale", num("0.1-1, default 0.5"), false)]), review_render_frame),
        tool!("review_contact_sheet", "One frame per shot in a grid: see the whole edit at a glance.", obj(vec![("times", arr("custom times", json!({"type": "number"})), false)]), review_contact_sheet),
        tool!("review_render_preview", "Render a draft MP4 of a range for watching.", obj(vec![("start", time(""), false), ("end", time(""), false), ("scale", num("default 0.5"), false)]), review_render_preview),
        tool!("review_run_critic", "Score the edit: pacing, hook, captions, text safety, audio, licenses, platform spec. render=true also measures loudness and black frames.", obj(vec![("render", boo("measure a real render (slower)"), false)]), review_run_critic),
        // export
        tool!("export_render", "Final render with loudness normalization and credits.md. all_aspects=true delivers 9:16, 1:1, 4:5 and 16:9.", obj(vec![("codec", en("codec", &["h264", "h265", "av1", "vp9", "prores", "gif"]), false), ("quality", en("quality", &["draft", "standard", "high"]), false), ("aspects", arr("extra aspects", json!({"type": "string"})), false), ("all_aspects", boo(""), false), ("name", st("file stem"), false), ("output", st("explicit path"), false)]), export_render),
        tool!("export_presets", "Platform delivery presets.", obj(vec![]), export_presets),
        tool!("export_credits", "Write credits.md from the license ledger.", obj(vec![]), export_credits),
        tool!("export_reveal", "Open the computer's file manager (Explorer, Finder) with an exported file selected, so the person can share or move it. Use after export_render when they ask where the video is. Example: {\"path\": \"D:/videos/reel.mp4\"}.", obj(vec![("path", st("an exported file: the path export_render returned"), true)]), export_reveal),
        // skills
        tool!("skills_list", "List craft skills: RustCut's own playbooks, and the guides the person keeps in ~/.rustcut/skills (their source is a file path).", obj(vec![]), skills_list),
        tool!("skills_read", "Read a craft skill (principles, procedure, recipes, checklist).", obj(vec![("name", st("skill name"), true)]), skills_read),
        tool!("skills_recommend", "Pick the skills for a brief and get a plan skeleton.", obj(vec![("brief", st("the brief"), true)]), skills_recommend),
        // ui
        tool!("ui_navigate", "Open a frame of the editor UI so the user sees what you are doing.", obj(vec![("frame", en("frame", &["brief", "storyboard", "timeline", "preview", "motion", "captions", "audio", "assets", "critic", "export", "agent"]), true)]), ui_navigate),
        tool!("ui_snapshot", "Read the editor screen: current frame, visible controls with automation ids, playhead, selection.", obj(vec![]), ui_snapshot),
        tool!("ui_click", "Click a control in the editor (by automation id or visible text). The user sees your cursor move.", obj(vec![("target", st("automation id (data-cm) or visible label"), true)]), ui_click),
        tool!("ui_type", "Type into a field in the editor.", obj(vec![("target", st("automation id or label"), true), ("text", st("text"), true), ("submit", boo("press Enter after"), false)]), ui_type),
        tool!("ui_drag", "Drag a control by an offset in pixels (e.g. a clip on the timeline).", obj(vec![("target", st("automation id"), true), ("dx", num("px"), true), ("dy", num("px"), false)]), ui_drag),
        tool!("ui_scroll", "Scroll the editor or a panel.", obj(vec![("target", st("panel id; default page"), false), ("dy", num("px"), true)]), ui_scroll),
        tool!("ui_key", "Press a keyboard shortcut in the editor (e.g. 'space', 's', 'ctrl+z').", obj(vec![("key", st("key"), true)]), ui_key),
        tool!("ui_point", "Point at / highlight a control with a note, to explain something to the user.", obj(vec![("target", st("automation id"), true), ("note", st("short note"), false)]), ui_point),
        tool!("ui_seek", "Move the editor playhead.", obj(vec![("time", time("seconds"), true)]), ui_seek),
        tool!("ui_say", "Show a short narration message to the user in the editor.", obj(vec![("text", st("message"), true)]), ui_say),
    ]
}

pub(crate) fn unknown_tool(name: &str) -> String {
    // Rank by shared words, so `history_undo` finds `project_undo`.
    let want: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    let mut close: Vec<(usize, &str)> = tools()
        .iter()
        .map(|t| {
            (
                t.name.split('_').filter(|w| want.contains(w)).count(),
                t.name,
            )
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    close.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let close: Vec<&str> = close.into_iter().take(6).map(|(_, n)| n).collect();
    if close.is_empty() {
        format!("unknown tool '{name}'. See the tool list (rustcut tools, or tools/list over MCP).")
    } else {
        format!("unknown tool '{name}'. Similar: {}", close.join(", "))
    }
}

/// Run a tool by name, broadcasting activity. `actor` = "agent" | "user" | "mcp",
/// or "mcp:<name>" when the connected agent said who it is.
pub fn call(st: &Studio, name: &str, args: &Value, actor: &str) -> R<Out> {
    let tool = find(name).ok_or_else(|| unknown_tool(name))?;
    if !name.starts_with("ui_") {
        st.bus
            .emit(json!({"type": "tool_started", "tool": name, "actor": actor}));
    }
    let started = std::time::Instant::now();
    let mut r = (tool.run)(st, args);
    st.usage.call(actor, name, r.is_ok(), started.elapsed());
    // Edits are saved in the background; a failure there must reach the caller.
    if let Some(e) = st.save_error() {
        let warn = format!("WARNING: edits are only in memory, saving fails: {e}");
        match &mut r {
            Ok(o) => o.summary = format!("{} {warn}", o.summary),
            Err(m) => *m = format!("{m} {warn}"),
        }
    }
    match &r {
        Ok(o) => st.emit_activity(name, args, &o.summary, true, actor),
        Err(e) => st.emit_activity(name, args, e, false, actor),
    }
    r
}

#[cfg(test)]
mod path_tests {
    use super::native_path;
    use std::path::PathBuf;

    #[test]
    fn msys_drive_paths_become_native_on_windows() {
        if cfg!(windows) {
            assert_eq!(
                native_path("/c/Users/a/b.mp4"),
                PathBuf::from("C:/Users/a/b.mp4")
            );
            assert_eq!(native_path("/d"), PathBuf::from("D:/"));
        }
        assert_eq!(native_path("clips/a.mp4"), PathBuf::from("clips/a.mp4"));
        assert_eq!(native_path("/clips/a.mp4"), PathBuf::from("/clips/a.mp4"));
    }
}
