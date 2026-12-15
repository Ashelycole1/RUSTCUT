//! Reference videos: measure the style of something the user wants to follow
//! (pacing, cut rhythm, beat sync, look, loudness) and compare an edit to it.
//!
//! References are for study, never footage: they are imported with a
//! `Reference` license, the timeline refuses them and the legal check blocks an
//! export that uses one.

use serde_json::{json, Value};

/// License id that marks an asset as a reference.
pub const REFERENCE_LICENSE: &str = "Reference";

fn shot_lengths(duration: f64, cuts: &[f64]) -> Vec<f64> {
    let mut edges = vec![0.0];
    let mut cs: Vec<f64> = cuts
        .iter()
        .copied()
        .filter(|c| *c > 0.05 && *c < duration - 0.05)
        .collect();
    cs.sort_by(f64::total_cmp);
    cs.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    edges.extend(cs);
    edges.push(duration);
    edges.windows(2).map(|w| w[1] - w[0]).collect()
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    match s.len() {
        0 => 0.0,
        n if n % 2 == 1 => s[n / 2],
        n => (s[n / 2 - 1] + s[n / 2]) / 2.0,
    }
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Average shot length per quarter of the running time.
fn quarters(duration: f64, cuts: &[f64]) -> Vec<f64> {
    (0..4)
        .map(|q| {
            let (a, b) = (duration * q as f64 / 4.0, duration * (q + 1) as f64 / 4.0);
            let n = cuts.iter().filter(|c| **c >= a && **c < b).count();
            (b - a) / (n as f64 + 1.0)
        })
        .collect()
}

/// The style of a video, from its duration, cut times, beats and measurements.
pub fn profile(
    duration: f64,
    cuts: &[f64],
    beats: &[f64],
    bpm: Option<f64>,
    lufs: Option<f64>,
    look: Option<(f64, f64)>,
) -> Value {
    let lens = shot_lengths(duration, cuts);
    let inner: Vec<f64> = {
        let mut acc = 0.0;
        lens.iter()
            .take(lens.len().saturating_sub(1))
            .map(|l| {
                acc += l;
                acc
            })
            .collect()
    };
    let n = lens.len();
    let avg = duration / n as f64;
    let q = quarters(duration, &inner);
    let pace = if n < 4 {
        "steady"
    } else if q[3] < q[0] * 0.7 {
        "speeds up"
    } else if q[3] > q[0] * 1.4 {
        "slows down"
    } else {
        "steady"
    };
    let on_beat = (!beats.is_empty() && !inner.is_empty()).then(|| {
        let hit = inner
            .iter()
            .filter(|c| beats.iter().any(|b| (*b - **c).abs() <= 0.08))
            .count();
        r2(hit as f64 / inner.len() as f64)
    });
    let mut d = format!(
        "{n} shots in {:.1} s (avg {:.2} s, median {:.2} s, shortest {:.2} s, longest {:.2} s)",
        duration,
        avg,
        median(&lens),
        lens.iter().copied().fold(f64::MAX, f64::min),
        lens.iter().copied().fold(0.0, f64::max),
    );
    if let Some(f) = inner.first() {
        d += &format!("; first cut at {f:.1} s");
    }
    d += &format!("; pace {pace}");
    if let Some(b) = bpm {
        d += &format!("; music at {b:.0} BPM");
        if let Some(o) = on_beat {
            d += &format!(" with {:.0}% of cuts on the beat", o * 100.0);
        }
    }
    if let Some((br, sat)) = look {
        let b = if br > 0.55 {
            "bright"
        } else if br < 0.3 {
            "dark"
        } else {
            "mid-key"
        };
        let s = if sat > 0.45 {
            "saturated"
        } else if sat < 0.2 {
            "muted"
        } else {
            "natural colour"
        };
        d += &format!("; {b}, {s} look");
    }
    if let Some(l) = lufs {
        d += &format!("; mastered at {l:.0} LUFS");
    }
    d.push('.');
    json!({
        "duration": r2(duration),
        "shots": n,
        "avg_shot": avg,
        "median_shot": r2(median(&lens)),
        "first_cut": inner.first().map(|f| r2(*f)),
        "cuts_per_10s": r2(inner.len() as f64 / duration * 10.0),
        "pace": pace,
        "quarter_avg_shot": q.iter().map(|x| r2(*x)).collect::<Vec<_>>(),
        "bpm": bpm.map(r2),
        "on_beat": on_beat,
        "lufs": lufs.map(r2),
        "brightness": look.map(|l| r2(l.0)),
        "saturation": look.map(|l| r2(l.1)),
        "description": d,
    })
}

/// Measure an edit (duration and cut times) against a reference profile.
pub use cm_critic::{picture_cuts, Layer};

pub fn compare(reference: &Value, duration: f64, cuts: &[f64]) -> Value {
    compare_with_music(reference, duration, cuts, &[], None)
}

/// Compare, knowing the edit's music: its beats (timeline seconds) and tempo,
/// so on-beat cutting and tempo are compared too.
pub fn compare_with_music(
    reference: &Value,
    duration: f64,
    cuts: &[f64],
    beats: &[f64],
    bpm: Option<f64>,
) -> Value {
    let edit = profile(duration, cuts, beats, bpm, None, None);
    let ref_avg = reference["avg_shot"].as_f64().unwrap_or(1.0).max(0.01);
    let edit_avg = edit["avg_shot"].as_f64().unwrap_or(1.0);
    let ratio = edit_avg / ref_avg;
    let target = (duration / ref_avg).round().max(1.0) as u64;
    let mut advice = vec![];
    if ratio > 1.25 {
        advice.push(format!(
            "Cut {ratio:.1}x faster: the reference averages {ref_avg:.2} s a shot, this edit {edit_avg:.2} s. About {target} shots fit this length."
        ));
    } else if ratio < 0.8 {
        advice.push(format!(
            "Let shots breathe: the reference averages {ref_avg:.2} s a shot, this edit {edit_avg:.2} s. About {target} shots fit this length."
        ));
    } else {
        advice.push(format!(
            "Shot length matches the reference ({edit_avg:.2} s vs {ref_avg:.2} s)."
        ));
    }
    if let (Some(rf), Some(ef)) = (reference["first_cut"].as_f64(), edit["first_cut"].as_f64()) {
        if ef > rf * 1.5 + 0.3 {
            advice.push(format!("The reference cuts first at {rf:.1} s; this edit holds until {ef:.1} s. Tighten the opening."));
        }
    }
    if reference["pace"] != edit["pace"] && reference["pace"] != "steady" {
        advice.push(format!(
            "The reference's pace {}; this edit's is {}.",
            reference["pace"].as_str().unwrap_or(""),
            edit["pace"].as_str().unwrap_or("")
        ));
    }
    if let Some(o) = reference["on_beat"].as_f64().filter(|o| *o >= 0.5) {
        advice.push(format!(
            "{:.0}% of the reference's cuts land on the beat: cut on beats (analyze_beats).",
            o * 100.0
        ));
    }
    json!({
        "edit": edit,
        "reference": reference,
        "shot_length_ratio": ratio,
        "target_shots": target,
        "advice": advice,
    })
}
