//! # cm-director
//!
//! The curated, director-level tool set agents use to edit. One registry
//! serves MCP, the HTTP API, the in-app agent and the CLI, so every surface
//! behaves identically and every action is undoable.
#![forbid(unsafe_code)]

pub mod agent;
pub mod args;
pub mod batch;
pub mod chat;
pub mod providers;
pub mod reel;
pub mod reference;
pub mod reveal;
pub mod saver;
pub mod studio;
pub mod tools;
pub mod usage;

pub use studio::{Shared, Studio, Workspace};
pub use tools::{call, registry, Out, Tool};

use serde_json::{json, Value};
use std::path::Path;

/// Tool list in MCP / Anthropic tool format.
pub fn tool_specs() -> Vec<Value> {
    static SPECS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    SPECS
        .get_or_init(|| {
            tools::tools()
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "input_schema": (t.schema)()}))
                .collect()
        })
        .clone()
}

/// Synthesize a 120 BPM groove with a drop at 8 s (kick, hats, bass), so the
/// demo needs no downloads and no licenses.
pub fn synth_music(out: &Path, seconds: f64) -> Result<(), String> {
    let expr = "0.9*sin(2*PI*52*t*(1+2*exp(-mod(t,0.5)*30)))*exp(-mod(t,0.5)*9)\
+if(gt(t,8),1,0.35)*0.18*(random(0)*2-1)*exp(-mod(t+0.25,0.5)*45)\
+if(gt(t,8),0.22,0.1)*sin(2*PI*(if(lt(mod(t,4),2),55,73.4))*t)*(0.6+0.4*sin(2*PI*2*t))\
+if(gt(t,8),0.08,0.05)*sin(2*PI*440*t+2*sin(2*PI*1.5*t))*exp(-mod(t,1)*3)";
    cm_media::ffmpeg::run(&[
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("aevalsrc='{expr}|{expr}':s=48000:d={seconds}"),
        "-af".into(),
        "acompressor=threshold=0.3:ratio=3,alimiter=limit=0.8".into(),
        "-c:a".into(),
        "libmp3lame".into(),
        "-q:a".into(),
        "3".into(),
        out.to_string_lossy().into(),
    ])
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Build the full demo edit end to end through the same tools an agent uses.
/// Returns the exported file paths.
pub fn run_demo(st: &Studio, dir: &Path, export: bool) -> Result<Value, String> {
    // Absolute, so asset paths stay valid when resolved from the project folder.
    let abs = std::path::absolute(dir).map_err(|e| e.to_string())?;
    let dir = abs.as_path();
    let media = dir.join("media");
    std::fs::create_dir_all(&media).map_err(|e| e.to_string())?;
    let shots = [
        ("mandelbrot", 220),
        ("gradient", 330),
        ("life", 440),
        ("cells", 550),
        ("gradient", 660),
    ];
    let mut files = vec![];
    for (i, (pat, f)) in shots.iter().enumerate() {
        let p = media.join(format!("shot{}-{pat}.mp4", i + 1));
        if !p.exists() {
            cm_media::generate_test_clip(&p, 6.0, 1280, 720, pat, *f).map_err(|e| e.to_string())?;
        }
        files.push(p);
    }
    let music = media.join("groove-120bpm.mp3");
    if !music.exists() {
        synth_music(&music, 20.0)?;
    }
    let c = |name: &str, args: Value| call(st, name, &args, "demo");
    c(
        "project_create",
        json!({"name": "RustCut Demo", "aspect": "9:16", "dir": dir.join("project")}),
    )?;
    c(
        "project_set_brief",
        json!({"goal": "Show what an AI director can cut in seconds", "platform": "tiktok", "target_duration": 16, "tone": "energetic, cinematic"}),
    )?;
    c(
        "project_write_plan",
        json!({"markdown": "# Edit plan\n\n## Hook (0-2s)\nPop title 'DESCRIBE IT.' over the most striking shot.\n\n## Structure\n1. Hook\n2. Beat-cut montage, every 2 beats; doubles after the drop at 8s\n3. Payoff title 'THE AGENT CUTS IT.'\n\n## Music\nSynth groove 120 BPM, drop at 8s.\n\n## Look\nteal_orange 85%, vignette 0.3, grain 0.15.\n\n## Text\nKaraoke captions, hook title, CTA at the end."}),
    )?;
    let imported = c(
        "assets_import",
        json!({"paths": files.iter().chain(std::iter::once(&music)).collect::<Vec<_>>()}),
    )?;
    let ids: Vec<String> = imported.data["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_string())
        .collect();
    let (shot_ids, music_id) = (ids[..ids.len() - 1].to_vec(), ids[ids.len() - 1].clone());
    c(
        "timeline_cut_to_beats",
        json!({"asset_ids": shot_ids, "music_asset_id": music_id, "every_n_beats": 2, "max_duration": 16}),
    )?;
    c(
        "fx_apply_look",
        json!({"name": "teal_orange", "strength": 0.85}),
    )?;
    c(
        "fx_apply",
        json!({"clip_ids": ["all"], "effect": {"type": "vignette", "strength": 0.3}}),
    )?;
    c(
        "fx_apply",
        json!({"clip_ids": ["all"], "effect": {"type": "film_grain", "amount": 0.12}}),
    )?;
    // Punch-in zoom on every other shot: a pattern interrupt.
    let clips: Vec<String> = st.with(|ws| {
        Ok(ws
            .project
            .main_track()
            .map(|t| t.clips.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default())
    })?;
    let odd: Vec<&String> = clips.iter().skip(1).step_by(2).collect();
    c(
        "fx_apply",
        json!({"clip_ids": odd, "effect": {"type": "zoom", "from": 1.0, "to": 1.15, "easing": "ease_out"}}),
    )?;
    // Whip into the shot after the drop.
    let after_drop = st.with(|ws| {
        Ok(ws.project.main_track().and_then(|t| {
            t.clips
                .iter()
                .find(|c| c.start.as_f64() >= 7.9)
                .map(|c| c.id.clone())
        }))
    })?;
    if let Some(id) = after_drop {
        c(
            "transition_apply",
            json!({"clip_ids": [id], "kind": "zoom_in", "duration": 0.3}),
        )?;
    }
    c(
        "timeline_add_text",
        json!({"text": "Describe it.", "start": 0.2, "duration": 2.3, "preset": "hook"}),
    )?;
    c(
        "timeline_add_text",
        json!({"text": "The agent cuts it.", "start": 7.6, "duration": 2.4, "preset": "hook", "highlight_color": "#7CF7C4"}),
    )?;
    c(
        "timeline_add_text",
        json!({"text": "rustcut", "start": 13.4, "duration": 2.6, "preset": "title"}),
    )?;
    let words = [
        "plans", "the", "shots", "cuts", "on", "the", "beat", "grades", "captions", "and",
        "reviews", "itself",
    ];
    let ws: Vec<Value> = words.iter().enumerate().map(|(i, w)| json!({"text": w, "start": 2.8 + i as f64 * 0.4, "end": 3.15 + i as f64 * 0.4})).collect();
    c("text_set_words", json!({"words": ws}))?;
    c("project_save_version", json!({"label": "assembly"}))?;
    let critic = c("review_run_critic", json!({}))?;
    let mut result = json!({"critic": critic.data, "project": dir.join("project")});
    if export {
        let e = c(
            "export_render",
            json!({"quality": "standard", "name": "rustcut-demo"}),
        )?;
        result["export"] = e.data;
    }
    Ok(result)
}
