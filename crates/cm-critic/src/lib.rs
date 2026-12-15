//! # cm-critic
//!
//! The review half of the edit loop. Every finding is measurable, explains
//! why it matters, and names the tool call that fixes it, so an agent can
//! iterate until the cut is clean.
#![forbid(unsafe_code)]

use cm_core::*;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub category: &'static str,
    pub message: String,
    /// What to do, phrased as a tool call or concrete edit.
    pub fix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// 0..100. Errors cost 15, warnings 5, infos 1.
    pub score: u32,
    pub passed: bool,
    pub findings: Vec<Finding>,
    pub metrics: serde_json::Value,
}

/// Platform delivery specs (our own summary of public guidance).
pub struct Platform {
    pub name: &'static str,
    pub aspect: &'static str,
    pub min_s: f64,
    pub max_s: f64,
    pub ideal_s: (f64, f64),
    pub lufs: f64,
    /// Average shot length target for short-form pacing, seconds.
    pub asl: (f64, f64),
}

pub const PLATFORMS: &[Platform] = &[
    Platform {
        name: "tiktok",
        aspect: "9:16",
        min_s: 3.0,
        max_s: 600.0,
        ideal_s: (15.0, 60.0),
        lufs: -14.0,
        asl: (1.2, 3.0),
    },
    Platform {
        name: "reels",
        aspect: "9:16",
        min_s: 3.0,
        max_s: 180.0,
        ideal_s: (15.0, 45.0),
        lufs: -14.0,
        asl: (1.2, 3.0),
    },
    Platform {
        name: "shorts",
        aspect: "9:16",
        min_s: 3.0,
        max_s: 180.0,
        ideal_s: (20.0, 58.0),
        lufs: -14.0,
        asl: (1.5, 3.5),
    },
    Platform {
        name: "youtube",
        aspect: "16:9",
        min_s: 10.0,
        max_s: 43200.0,
        ideal_s: (180.0, 900.0),
        lufs: -14.0,
        asl: (3.0, 8.0),
    },
    Platform {
        name: "x",
        aspect: "16:9",
        min_s: 3.0,
        max_s: 140.0,
        ideal_s: (15.0, 45.0),
        lufs: -14.0,
        asl: (1.5, 4.0),
    },
    Platform {
        name: "linkedin",
        aspect: "1:1",
        min_s: 3.0,
        max_s: 600.0,
        ideal_s: (30.0, 90.0),
        lufs: -14.0,
        asl: (2.5, 6.0),
    },
    Platform {
        name: "instagram_feed",
        aspect: "4:5",
        min_s: 3.0,
        max_s: 60.0,
        ideal_s: (15.0, 30.0),
        lufs: -14.0,
        asl: (1.5, 3.5),
    },
    Platform {
        name: "trailer",
        aspect: "16:9",
        min_s: 30.0,
        max_s: 180.0,
        ideal_s: (60.0, 150.0),
        lufs: -16.0,
        asl: (1.0, 3.0),
    },
    Platform {
        name: "broadcast",
        aspect: "16:9",
        min_s: 1.0,
        max_s: 100000.0,
        ideal_s: (1.0, 100000.0),
        lufs: -23.0,
        asl: (3.0, 8.0),
    },
];

pub fn platform(name: &str) -> Option<&'static Platform> {
    let n = name.to_lowercase().replace([' ', '-'], "_");
    PLATFORMS.iter().find(|p| n.contains(p.name))
}

fn f(
    code: &'static str,
    severity: Severity,
    category: &'static str,
    message: String,
    fix: String,
) -> Finding {
    Finding {
        code,
        severity,
        category,
        message,
        fix,
        time: None,
        clip_id: None,
    }
}

/// Static review of the timeline (fast, no rendering).
pub fn review_project(p: &Project) -> Vec<Finding> {
    let mut out = vec![];
    let dur = p.duration().as_f64();
    let fps = p.settings.fps;
    let plat = p
        .brief
        .as_ref()
        .and_then(|b| b.platform.as_deref())
        .and_then(platform);

    let Some(main) = p.main_track() else {
        out.push(f(
            "no_main_track",
            Severity::Error,
            "structure",
            "There is no video track.".into(),
            "timeline_add_track kind=video".into(),
        ));
        return out;
    };
    if main.clips.is_empty() {
        out.push(f(
            "empty_timeline",
            Severity::Error,
            "structure",
            "The main track is empty.".into(),
            "Add shots with timeline_add_clip or timeline_cut_to_beats.".into(),
        ));
        return out;
    }
    if p.plan
        .as_deref()
        .map(|s| s.trim().is_empty())
        .unwrap_or(true)
    {
        out.push(f(
            "no_plan",
            Severity::Warn,
            "process",
            "No edit plan saved. Editors plan the hook, structure and music before cutting.".into(),
            "project_write_plan with hook, beats, shot list, music, grade, captions.".into(),
        ));
    }

    // Gaps and flash frames on the main track.
    let mut cursor = Rational::ZERO;
    for c in &main.clips {
        if c.start > cursor {
            let mut x = f(
                "gap",
                Severity::Error,
                "visual",
                format!(
                    "{:.2}s of black between {} and {}.",
                    (c.start - cursor).as_f64(),
                    cursor.timecode(),
                    c.start.timecode()
                ),
                format!("timeline_close_gaps track_id={}", main.id),
            );
            x.time = Some(cursor.as_f64());
            out.push(x);
        }
        cursor = cursor.max(c.end());
        if c.duration < Rational::from_frames(6, fps) {
            let mut x = f(
                "flash_frame",
                Severity::Warn,
                "visual",
                format!(
                    "Clip {} is only {} frames: reads as a glitch.",
                    c.id,
                    c.duration.to_frames(fps)
                ),
                format!(
                    "timeline_delete clip_id={} ripple=true, or lengthen it",
                    c.id
                ),
            );
            x.clip_id = Some(c.id.clone());
            x.time = Some(c.start.as_f64());
            out.push(x);
        }
    }

    // Jump cuts: consecutive clips from the same source with a small skip.
    for w in main.clips.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if a.end() == b.start
            && a.asset_id().is_some()
            && a.asset_id() == b.asset_id()
            && b.transition_in.is_none()
        {
            let skip = (b.source_in() - a.source_out()).as_f64();
            // A detected shot change between the two ranges makes it a real cut.
            let (out_s, in_s) = (a.source_out().as_f64(), b.source_in().as_f64());
            let crosses_scene = a
                .asset_id()
                .and_then(|id| p.assets.get(id))
                .and_then(|asset| asset.analysis.get("scenes"))
                .and_then(|v| v.as_array())
                .is_some_and(|cuts| {
                    cuts.iter()
                        .filter_map(|c| c.as_f64())
                        .any(|c| c > out_s - 0.05 && c <= in_s + 0.05)
                });
            if skip > 0.0
                && skip < 2.0
                && !crosses_scene
                && (a.transform.scale - b.transform.scale).abs() < 0.08
            {
                let mut x = f(
                    "jump_cut",
                    Severity::Info,
                    "continuity",
                    format!("Jump cut at {}: same shot, {:.1}s skipped, same framing.", b.start.timecode(), skip),
                    format!("Punch in on clip {} (timeline_update_clip transform.scale=1.15) or cover with B-roll on an overlay track, unless the jump is a deliberate style.", b.id),
                );
                x.time = Some(b.start.as_f64());
                x.clip_id = Some(b.id.clone());
                out.push(x);
            }
        }
    }

    // Pacing, from what the viewer sees: B-roll over the main track is a cut.
    let cuts = project_picture_cuts(p);
    let n = (cuts.len() + 1) as f64;
    let asl = dur / n.max(1.0);
    let (long_at, long_len) = {
        let mut edges = vec![0.0];
        edges.extend(&cuts);
        edges.push(dur);
        edges
            .windows(2)
            .map(|w| (w[0], w[1] - w[0]))
            .fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    };
    // The clip on screen during the longest shot.
    let mid = long_at + long_len / 2.0;
    let longest = p
        .tracks
        .iter()
        .rev()
        .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Overlay) && !t.hidden)
        .flat_map(|t| &t.clips)
        .find(|c| c.start.as_f64() <= mid && mid < (c.start + c.duration).as_f64())
        .unwrap_or(&main.clips[0]);
    if let Some(pl) = plat {
        if asl > pl.asl.1 * 1.5 {
            out.push(f("slow_pacing", Severity::Warn, "pacing", format!("Average shot length {asl:.1}s is slow for {} (target {:.1}-{:.1}s).", pl.name, pl.asl.0, pl.asl.1), "Split long shots, cut on beats (timeline_cut_to_beats) or add B-roll pattern interrupts every 2-4s.".into()));
        }
        if dur < pl.min_s || dur > pl.max_s {
            out.push(f(
                "duration_spec",
                Severity::Error,
                "delivery",
                format!(
                    "Duration {dur:.1}s is outside {}'s limits ({}-{}s).",
                    pl.name, pl.min_s, pl.max_s
                ),
                "Trim or extend the edit.".into(),
            ));
        } else if dur < pl.ideal_s.0 || dur > pl.ideal_s.1 {
            out.push(f(
                "duration_ideal",
                Severity::Info,
                "delivery",
                format!(
                    "Duration {dur:.1}s is outside the sweet spot for {} ({}-{}s).",
                    pl.name, pl.ideal_s.0, pl.ideal_s.1
                ),
                "Consider tightening.".into(),
            ));
        }
        let want = Aspect::parse(pl.aspect).map(|a| a.resolution());
        if let Some((w, h)) = want {
            if (w as f64 / h as f64 - p.settings.aspect()).abs() > 0.02 {
                out.push(f(
                    "aspect_spec",
                    Severity::Error,
                    "delivery",
                    format!(
                        "{} expects {}, project is {}x{}.",
                        pl.name, pl.aspect, p.settings.width, p.settings.height
                    ),
                    format!("project_set_settings aspect={}", pl.aspect),
                ));
            }
        }
        if (p.settings.loudness_target - pl.lufs).abs() > 1.0 {
            out.push(f(
                "loudness_target",
                Severity::Warn,
                "audio",
                format!(
                    "Loudness target {} LUFS, {} expects {} LUFS.",
                    p.settings.loudness_target, pl.name, pl.lufs
                ),
                format!("project_set_settings loudness_target={}", pl.lufs),
            ));
        }
    }
    let short_form = plat
        .map(|pl| pl.ideal_s.1 <= 60.0)
        .unwrap_or(p.settings.height > p.settings.width);
    if long_len > if short_form { 5.0 } else { 12.0 } {
        let mut x = f(
            "long_static_shot",
            Severity::Info,
            "pacing",
            format!(
                "Longest shot is {long_len:.1}s at {long_at:.1}s ({}).",
                longest.id
            ),
            "Add a punch-in (fx_set_keyframes scale), a cutaway, or split it.".into(),
        );
        x.clip_id = Some(longest.id.clone());
        out.push(x);
    }

    // Hook: short-form needs something in the first 2-3 seconds.
    if short_form {
        let hook_t = Rational::from_secs(3);
        let text_early = p
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .any(|c| matches!(c.source, ClipSource::Text(_)) && c.start < hook_t);
        let caption_early = p
            .captions
            .iter()
            .any(|c| c.words.first().map(|w| w.start < hook_t).unwrap_or(false));
        let cut_early = main
            .clips
            .iter()
            .any(|c| c.start > Rational::ZERO && c.start < hook_t);
        if !text_early && !caption_early && !cut_early {
            out.push(f("weak_hook", Severity::Warn, "story", "Nothing happens in the first 3 seconds: no text, no speech, no cut. Viewers swipe.".into(), "Open on the most striking shot, add a hook title (timeline_add_text start=0) or a cut before 2s.".into()));
        }
    }

    // Captions: reading speed and presence.
    let speech = p
        .assets
        .values()
        .any(|a| a.analysis.contains_key("transcript"));
    if speech && p.captions.is_empty() {
        out.push(f(
            "no_captions",
            Severity::Warn,
            "text",
            "There is speech but no captions. Most social video is watched muted.".into(),
            "text_add_captions".into(),
        ));
    }
    for cap in &p.captions {
        for page in cap.words.chunks(6) {
            let chars: usize = page.iter().map(|w| w.text.chars().count() + 1).sum();
            let secs = (page.last().unwrap().end - page[0].start)
                .as_f64()
                .max(0.01);
            let cps = chars as f64 / secs;
            if cps > 25.0 {
                let mut x = f(
                    "caption_speed",
                    Severity::Info,
                    "text",
                    format!(
                        "Captions at {} read at {cps:.0} chars/s (comfortable is under 20).",
                        page[0].start.timecode()
                    ),
                    "Use the 'pop' caption preset (one word at a time) or trim speech.".into(),
                );
                x.time = Some(page[0].start.as_f64());
                out.push(x);
                break;
            }
        }
    }
    // Text safe area and size.
    for t in &p.tracks {
        for c in &t.clips {
            if let ClipSource::Text(spec) = &c.source {
                if let TextPosition::Custom { x, y } = spec.style.position {
                    let (mx, my) = if p.settings.height > p.settings.width {
                        (0.08, 0.12)
                    } else {
                        (0.05, 0.07)
                    };
                    if !(mx..=1.0 - mx).contains(&x) || !(my..=1.0 - my).contains(&y) {
                        let mut fd = f("text_unsafe", Severity::Warn, "text", format!("Text '{}' sits outside the title-safe area.", spec.text), format!("timeline_update_clip clip_id={} with position center/top/lower_third", c.id));
                        fd.clip_id = Some(c.id.clone());
                        out.push(fd);
                    }
                }
                if spec.style.size < 0.028 {
                    let mut fd = f(
                        "text_small",
                        Severity::Warn,
                        "text",
                        format!(
                            "Text '{}' is {:.1}% of frame height: too small on phones.",
                            spec.text,
                            spec.style.size * 100.0
                        ),
                        "Use size >= 0.04 for titles.".into(),
                    );
                    fd.clip_id = Some(c.id.clone());
                    out.push(fd);
                }
                let words = spec.text.split_whitespace().count() as f64;
                let need = 0.6 + words * 0.3;
                if c.duration.as_f64() < need {
                    let mut fd = f(
                        "text_too_fast",
                        Severity::Warn,
                        "text",
                        format!(
                            "Title '{}' is on screen {:.1}s; needs ~{need:.1}s to read.",
                            spec.text,
                            c.duration.as_f64()
                        ),
                        format!("Lengthen clip {}", c.id),
                    );
                    fd.clip_id = Some(c.id.clone());
                    out.push(fd);
                }
            }
        }
    }
    // Audio: music present for short-form; music ending abruptly.
    let music: Vec<&Clip> = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio && !t.muted)
        .flat_map(|t| &t.clips)
        .collect();
    if short_form && music.is_empty() && !speech {
        out.push(f(
            "no_audio_bed",
            Severity::Warn,
            "audio",
            "No music or speech: silent short-form video underperforms.".into(),
            "audio_add_music with a licensed track (assets_search kind=audio).".into(),
        ));
    }
    for m in &music {
        if m.fade_out.is_zero() && (m.end().as_f64() - dur).abs() < 0.5 {
            let mut x = f(
                "music_hard_end",
                Severity::Info,
                "audio",
                "Music stops dead at the end.".into(),
                format!(
                    "timeline_update_clip clip_id={} fade_out=1.5, or end on a musical phrase",
                    m.id
                ),
            );
            x.clip_id = Some(m.id.clone());
            out.push(x);
        }
    }
    // Licensing: only what the edit uses (fetched candidates and references owe nothing).
    let used: std::collections::BTreeSet<&str> = p
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter_map(|c| c.asset_id())
        .collect();
    for a in p.assets.values().filter(|a| used.contains(a.id.as_str())) {
        match &a.license {
            Some(l) if l.id == "Reference" => out.push(f(
                "reference_in_edit",
                Severity::Error,
                "legal",
                format!("'{}' is a reference video, not footage you may publish.", a.name),
                "Remove its clips (timeline_delete) and use your own or licensed footage.".into(),
            )),
            None if a.path.contains("assets/stock") => out.push(f("license_unknown", Severity::Error, "legal", format!("Asset '{}' has no license record.", a.name), "Re-fetch through assets_fetch so the ledger records it, or remove it.".into())),
            Some(l) if !l.commercial_ok && p.metadata.get("non_commercial").map(|v| v != "true").unwrap_or(true) => out.push(f(
                "license_nc",
                Severity::Error,
                "legal",
                format!("Asset '{}' is licensed {} (non-commercial).", a.name, l.id),
                "Replace it, or mark the project non-commercial (project_set_metadata non_commercial=true).".into(),
            )),
            _ => {}
        }
    }
    // Color continuity between adjacent shots (if analysed).
    out
}

/// Measured review of a rendered file: loudness, peaks, black frames.
pub fn review_render(p: &Project, file: &Path) -> (Vec<Finding>, serde_json::Value) {
    let mut out = vec![];
    let mut metrics = serde_json::json!({});
    match cm_analysis::loudness(file) {
        Ok(l) => {
            metrics["integrated_lufs"] = l.integrated.into();
            metrics["true_peak_dbtp"] = l.true_peak.into();
            metrics["lra"] = l.lra.into();
            let target = p.settings.loudness_target;
            if l.integrated < -60.0 {
                out.push(f(
                    "silent_render",
                    Severity::Warn,
                    "audio",
                    "The render has no audible sound.".into(),
                    "Add music or check muted tracks.".into(),
                ));
            } else if (l.integrated - target).abs() > 1.5 {
                out.push(f(
                    "loudness_off",
                    Severity::Warn,
                    "audio",
                    format!(
                        "Integrated loudness {:.1} LUFS vs target {target} LUFS.",
                        l.integrated
                    ),
                    "export_render normalizes loudness; for previews this is expected.".into(),
                ));
            }
            if l.true_peak > -1.0 {
                out.push(f("true_peak", Severity::Error, "audio", format!("True peak {:.1} dBTP exceeds -1 dBTP: will distort after platform encoding.", l.true_peak), "Lower music gain or re-export with loudness normalization.".into()));
            }
        }
        Err(e) => out.push(f(
            "loudness_failed",
            Severity::Info,
            "audio",
            format!("Could not measure loudness: {e}"),
            "".into(),
        )),
    }
    if let Ok(blacks) = cm_analysis::black_frames(file, 0.25) {
        for b in blacks.iter().take(5) {
            let mut x = f(
                "black_frames",
                Severity::Warn,
                "visual",
                format!("Black from {:.2}s to {:.2}s.", b.start, b.end),
                "Close the gap or check clip ranges; fade-to-black at the very end is fine.".into(),
            );
            x.time = Some(b.start);
            if b.start < 0.1 || (p.duration().as_f64() - b.end).abs() < 0.2 {
                x.severity = Severity::Info;
            }
            // Black the editor put there on purpose: a color card (title on black,
            // a silence beat) covering most of the range.
            let covered: f64 = p
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| matches!(c.source, ClipSource::Color { .. }))
                .map(|c| (c.end().as_f64().min(b.end) - c.start.as_f64().max(b.start)).max(0.0))
                .sum();
            if covered >= 0.8 * (b.end - b.start) {
                continue;
            }
            out.push(x);
        }
    }
    (out, metrics)
}

/// Combine findings into a scored report.
pub fn report(p: &Project, render: Option<&Path>) -> Report {
    let mut findings = review_project(p);
    let main = p.main_track();
    let n = main.map(|t| t.clips.len()).unwrap_or(0);
    let dur = p.duration().as_f64();
    let mut metrics = serde_json::json!({
        "duration_s": dur,
        "shots": n,
        "avg_shot_length_s": if n > 0 { dur / n as f64 } else { 0.0 },
        "captions": p.captions.iter().map(|c| c.words.len()).sum::<usize>(),
        "text_clips": p.tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(c.source, ClipSource::Text(_))).count(),
        "transitions": p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.transition_in.is_some()).count(),
    });
    if let Some(r) = render {
        let (more, m) = review_render(p, r);
        findings.extend(more);
        if let (Some(a), Some(b)) = (metrics.as_object_mut(), m.as_object()) {
            a.extend(b.clone());
        }
    }
    findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let cost: u32 = findings
        .iter()
        .map(|f| match f.severity {
            Severity::Error => 15,
            Severity::Warn => 5,
            Severity::Info => 1,
        })
        .sum();
    let score = 100u32.saturating_sub(cost);
    let passed = !findings.iter().any(|f| f.severity == Severity::Error);
    Report {
        score,
        passed,
        findings,
        metrics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_project_fails() {
        let p = Project::new("x", Settings::preset(Aspect::Vertical));
        let r = report(&p, None);
        assert!(!r.passed);
        assert!(r.findings.iter().any(|f| f.code == "empty_timeline"));
    }

    #[test]
    fn detects_gap_and_hook() {
        let mut p = Project::new("x", Settings::preset(Aspect::Vertical));
        p.brief = Some(Brief {
            goal: "g".into(),
            platform: Some("TikTok".into()),
            target_duration: None,
            tone: None,
            audience: None,
        });
        p.tracks[0].clips.push(Clip::with_source(
            ClipSource::Color {
                color: "#ff0000".into(),
            },
            Rational::from_secs(0),
            Rational::from_secs(5),
        ));
        p.tracks[0].clips.push(Clip::with_source(
            ClipSource::Color {
                color: "#00ff00".into(),
            },
            Rational::from_secs(6),
            Rational::from_secs(5),
        ));
        let codes: Vec<&str> = review_project(&p).iter().map(|f| f.code).collect();
        assert!(codes.contains(&"gap"));
        assert!(codes.contains(&"weak_hook"));
        assert!(codes.contains(&"no_plan"));
    }

    #[test]
    fn broll_over_one_long_take_counts_as_pacing() {
        let s = Rational::from_secs;
        let color =
            |c: &str, a, d| Clip::with_source(ClipSource::Color { color: c.into() }, s(a), s(d));
        let mut p = Project::new("x", Settings::preset(Aspect::Vertical));
        p.brief = Some(Brief {
            goal: "g".into(),
            platform: Some("TikTok".into()),
            target_duration: None,
            tone: None,
            audience: None,
        });
        p.tracks[0].clips.push(color("#101010", 0, 30));
        let mut b = Track::new(TrackKind::Overlay, "B-roll");
        for i in 0..9 {
            b.clips.push(color("#808080", 2 + i * 3, 2));
        }
        p.tracks.push(b);
        assert_eq!(project_picture_cuts(&p).len(), 18);
        let codes: Vec<&str> = review_project(&p).iter().map(|f| f.code).collect();
        assert!(!codes.contains(&"slow_pacing"), "{codes:?}");
        assert!(!codes.contains(&"long_static_shot"), "{codes:?}");
    }

    fn film(p: &mut Project, scenes: serde_json::Value) {
        let a: Asset = serde_json::from_value(serde_json::json!({
            "id": "film", "name": "film.mp4", "kind": "video", "path": "film.mp4",
            "duration": "60/1", "has_video": true, "analysis": {"scenes": scenes}
        }))
        .unwrap();
        Operation::AddAsset { asset: a }.apply(p).unwrap();
        let s = Rational::from_secs;
        p.tracks[0]
            .clips
            .push(Clip::media("film", s(10), s(0), s(2)));
        p.tracks[0]
            .clips
            .push(Clip::media("film", Rational::new(245, 20), s(2), s(2)));
    }

    #[test]
    fn jump_cut_flagged_within_one_shot() {
        let mut p = Project::new("x", Settings::preset(Aspect::Landscape));
        film(&mut p, serde_json::json!([5.0, 30.0]));
        assert!(review_project(&p).iter().any(|f| f.code == "jump_cut"));
    }

    #[test]
    fn no_jump_cut_across_a_scene_change() {
        let mut p = Project::new("x", Settings::preset(Aspect::Landscape));
        film(&mut p, serde_json::json!([5.0, 12.1, 30.0]));
        assert!(!review_project(&p).iter().any(|f| f.code == "jump_cut"));
    }
}

/// A span of picture on the timeline. `full_frame` is false for picture-in-
/// picture, stickers and anything translucent: those don't cut the shot.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub start: f64,
    pub end: f64,
    pub full_frame: bool,
}

/// Where the picture the viewer sees changes: main-track cuts not hidden under
/// B-roll, plus the cuts in and out of full-frame B-roll.
pub fn picture_cuts(main: &[Layer], overlays: &[Layer], duration: f64) -> Vec<f64> {
    // Which layer is on top at time t: (track, index), or None for black.
    let visible = |t: f64| -> Option<(u8, usize)> {
        let hit = |ls: &[Layer]| {
            ls.iter()
                .enumerate()
                .rev()
                .find(|(_, l)| l.full_frame && l.start <= t && t < l.end)
                .map(|(i, _)| i)
        };
        hit(overlays)
            .map(|i| (1, i))
            .or_else(|| hit(main).map(|i| (0, i)))
    };
    let mut times: Vec<f64> = main
        .iter()
        .chain(overlays)
        .flat_map(|l| [l.start, l.end])
        .filter(|t| *t > 1e-3 && *t < duration - 1e-3)
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let eps = 1e-4;
    times
        .into_iter()
        .filter(|t| visible(t - eps) != visible(t + eps))
        .collect()
}

/// The picture cuts of a project as a viewer sees them: the main track plus
/// full-frame B-roll on the tracks above it.
pub fn project_picture_cuts(p: &Project) -> Vec<f64> {
    let layer = |c: &Clip| Layer {
        start: c.start.as_f64(),
        end: (c.start + c.duration).as_f64(),
        full_frame: c.opacity >= 0.99 && c.transform.scale >= 0.98,
    };
    let main_id = p.main_track().map(|t| t.id.clone());
    let main: Vec<Layer> = p
        .main_track()
        .map(|t| t.clips.iter().map(layer).collect())
        .unwrap_or_default();
    let over: Vec<Layer> = p
        .tracks
        .iter()
        .filter(|t| {
            matches!(t.kind, TrackKind::Video | TrackKind::Overlay)
                && Some(&t.id) != main_id.as_ref()
                && !t.hidden
        })
        .flat_map(|t| t.clips.iter().map(layer))
        .collect();
    picture_cuts(&main, &over, p.duration().as_f64())
}
