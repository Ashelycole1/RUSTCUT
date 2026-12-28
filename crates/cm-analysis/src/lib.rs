//! # cm-analysis
//!
//! Measurements an editor makes by eye and ear, made available to agents:
//! silence, scene cuts, loudness, black frames, beats, and speech.
#![forbid(unsafe_code)]

pub mod beats;
pub mod transcribe;

use cm_media::ffmpeg::{run, run_stdout};
use cm_media::MediaResult;
use serde::Serialize;
use std::path::Path;

fn s(v: &str) -> String {
    v.to_string()
}

fn num_after(line: &str, key: &str) -> Option<f64> {
    let i = line.find(key)? + key.len();
    let rest = line[i..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == '+'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[derive(Clone, Debug, Serialize)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}

/// Silent stretches quieter than `noise_db` lasting at least `min_dur` seconds.
pub fn silence(path: &Path, noise_db: f64, min_dur: f64) -> MediaResult<Vec<Range>> {
    let log = run(&[
        s("-i"),
        path.to_string_lossy().into(),
        s("-vn"),
        s("-af"),
        // One channel at speech bandwidth: hiss and room noise that differ
        // between the two microphones no longer hide a pause.
        format!("aresample=16000,aformat=channel_layouts=mono,silencedetect=noise={noise_db}dB:d={min_dur}"),
        s("-f"),
        s("null"),
        s("-"),
    ])?;
    let mut out = vec![];
    let mut start = None;
    for l in log.lines() {
        if let Some(v) = num_after(l, "silence_start:") {
            start = Some(v.max(0.0));
        } else if let Some(v) = num_after(l, "silence_end:") {
            out.push(Range {
                start: start.take().unwrap_or(0.0),
                end: v,
            });
        }
    }
    if let Some(st) = start {
        // Silence until the end of file.
        out.push(Range {
            start: st,
            end: f64::INFINITY,
        });
    }
    Ok(out)
}

/// Shot boundaries (hard cuts) in seconds, using frame-difference scene scores.
pub fn scenes(path: &Path, threshold: f64) -> MediaResult<Vec<f64>> {
    let log = run(&[
        s("-i"),
        path.to_string_lossy().into(),
        s("-an"),
        s("-vf"),
        format!("scale=320:-2,select='gt(scene,{threshold})',showinfo"),
        s("-f"),
        s("null"),
        s("-"),
    ])?;
    Ok(log
        .lines()
        .filter(|l| l.contains("Parsed_showinfo"))
        .filter_map(|l| num_after(l, "pts_time:"))
        .collect())
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Loudness {
    /// Integrated loudness, LUFS.
    pub integrated: f64,
    /// Loudness range, LU.
    pub lra: f64,
    /// True peak, dBTP.
    pub true_peak: f64,
}

/// EBU R128 / BS.1770 loudness of a file.
pub fn loudness(path: &Path) -> MediaResult<Loudness> {
    let log = run(&[
        s("-i"),
        path.to_string_lossy().into(),
        s("-vn"),
        s("-af"),
        s("ebur128=peak=true"),
        s("-f"),
        s("null"),
        s("-"),
    ])?;
    let summary = log.rsplit("Summary:").next().unwrap_or("");
    let mut l = Loudness {
        integrated: -70.0,
        lra: 0.0,
        true_peak: -70.0,
    };
    for line in summary.lines() {
        let t = line.trim();
        if t.starts_with("I:") {
            l.integrated = num_after(t, "I:").unwrap_or(-70.0);
        } else if t.starts_with("LRA:") {
            l.lra = num_after(t, "LRA:").unwrap_or(0.0);
        } else if t.starts_with("Peak:") {
            l.true_peak = num_after(t, "Peak:").unwrap_or(-70.0);
        }
    }
    Ok(l)
}

/// Black stretches of at least `min_dur` seconds.
pub fn black_frames(path: &Path, min_dur: f64) -> MediaResult<Vec<Range>> {
    let log = run(&[
        s("-i"),
        path.to_string_lossy().into(),
        s("-an"),
        s("-vf"),
        format!("blackdetect=d={min_dur}:pix_th=0.08"),
        s("-f"),
        s("null"),
        s("-"),
    ])?;
    Ok(log
        .lines()
        .filter_map(|l| {
            Some(Range {
                start: num_after(l, "black_start:")?,
                end: num_after(l, "black_end:")?,
            })
        })
        .collect())
}

/// Loudness and black stretches of a finished render, both at once. The answer
/// is remembered for as long as the file does not change, so reviewing the same
/// render again is immediate.
pub fn review(path: &Path, min_black: f64) -> (Result<Loudness, String>, Vec<Range>) {
    use std::sync::Mutex;
    type Seen = (String, (Result<Loudness, String>, Vec<Range>));
    static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
    let key = cm_media::cache::source_key(&format!("review {min_black}"), path);
    let seen = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, r)) = seen().iter().find(|(k, _)| *k == key) {
        return r.clone();
    }
    let r = std::thread::scope(|sc| {
        let black = sc.spawn(|| black_frames(path, min_black).unwrap_or_default());
        (
            loudness(path).map_err(|e| e.to_string()),
            black.join().unwrap_or_default(),
        )
    });
    if r.0.is_ok() {
        let mut s = seen();
        if s.len() >= 16 {
            drop(s.remove(0));
        }
        s.push((key, r.clone()));
    }
    r
}

/// Average luma (0..1) and saturation per sampled frame, for continuity checks.
pub fn color_stats(path: &Path, at: &[f64]) -> MediaResult<Vec<(f64, f64)>> {
    let mut out = vec![];
    for t in at {
        let log = run(&[
            s("-ss"),
            format!("{t:.3}"),
            s("-i"),
            path.to_string_lossy().into(),
            s("-frames:v"),
            s("1"),
            s("-vf"),
            s("scale=160:-2,signalstats,metadata=print"),
            s("-f"),
            s("null"),
            s("-"),
        ])?;
        let y = log
            .lines()
            .find_map(|l| num_after(l, "lavfi.signalstats.YAVG="))
            .unwrap_or(0.0)
            / 255.0;
        let sat = log
            .lines()
            .find_map(|l| num_after(l, "lavfi.signalstats.SATAVG="))
            .unwrap_or(0.0)
            / 128.0;
        out.push((y, sat));
    }
    Ok(out)
}

/// Decode mono PCM at `sr` Hz for analysis.
pub fn pcm_mono(path: &Path, sr: u32) -> MediaResult<Vec<f32>> {
    let raw = run_stdout(&[
        s("-i"),
        path.to_string_lossy().into(),
        s("-vn"),
        s("-ac"),
        s("1"),
        s("-ar"),
        sr.to_string(),
        s("-f"),
        s("f32le"),
        s("-"),
    ])?;
    Ok(raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// Beat grid, tempo, downbeats and drops of a music file.
pub fn beats(path: &Path) -> MediaResult<beats::BeatAnalysis> {
    let sr = 11025;
    Ok(beats::analyze(&pcm_mono(path, sr)?, sr))
}

/// Move a cut's edges to the quietest moment close by, so it never lands in the
/// middle of a word. Word times from speech recognition are only near the truth.
pub fn quiet_edges(pcm: &[f32], sr: u32, start: f64, end: f64) -> (f64, f64) {
    let win = (sr as f64 * 0.02) as usize;
    let quietest = |from: f64, to: f64, near: f64| {
        let mut best = (f64::INFINITY, near);
        let mut t = from.max(0.0);
        while t <= to {
            let i = ((t - 0.01).max(0.0) * sr as f64) as usize;
            if let Some(w) = pcm.get(i..i + win) {
                let e: f64 = w.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / win as f64;
                // Level first; between equals, the nearer one.
                let score = (e.max(1e-9)).log10() * 10.0 + (t - near).abs() * 20.0;
                if score < best.0 {
                    best = (score, t);
                }
            }
            t += 0.01;
        }
        best.1
    };
    let half = (end - start) / 2.0;
    let a = quietest(start - 0.15, start + half.min(0.1), start);
    let b = quietest(end - half.min(0.1), end + 0.15, end);
    (a, b.max(a))
}

/// Which pauses to cut: `silence` in, what to remove out. Leaves `pad` of quiet
/// on both sides, skips cuts too small to notice, and never leaves a shot
/// between two cuts so short that it flashes by.
pub fn pause_cuts(silence: &[(f64, f64)], pad: f64) -> Vec<(f64, f64)> {
    const WORTH: f64 = 0.2;
    const SHOT: f64 = 0.7;
    let mut quiet: Vec<(f64, f64)> = vec![];
    for &(a, b) in silence {
        match quiet.last_mut() {
            // One tick of noise in a pause does not make it two.
            Some(l) if a - l.1 < 0.03 => l.1 = l.1.max(b),
            _ => quiet.push((a, b)),
        }
    }
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in quiet {
        let cut = (if a <= 0.0 { 0.0 } else { a + pad }, b - pad);
        if cut.1 - cut.0 < WORTH {
            continue;
        }
        match out.last_mut() {
            Some(l) if cut.0 - l.1 < SHOT => {
                if cut.1 - cut.0 > l.1 - l.0 {
                    *l = cut;
                }
            }
            _ => out.push(cut),
        }
    }
    out
}

/// Filler words worth removing from speech.
pub const FILLERS: &[&str] = &["um", "uh", "erm", "er", "ah", "hmm", "mm", "uhm", "umm"];

/// Time ranges of filler words in a transcript.
pub fn filler_ranges(words: &[transcribe::TWord]) -> Vec<Range> {
    words
        .iter()
        .filter(|w| {
            let t = w
                .text
                .trim()
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            FILLERS.contains(&t.as_str())
        })
        .map(|w| Range {
            start: w.start,
            end: w.end,
        })
        .collect()
}

/// Estimate the point of visual interest in a frame (0..1, 0..1) from
/// gradient energy, weighted toward the center. Used for auto-reframing.
pub fn interest_point(path: &Path, at: f64) -> MediaResult<(f64, f64)> {
    const W: usize = 96;
    const H: usize = 54;
    let raw = run_stdout(&[
        s("-ss"),
        format!("{:.3}", at.max(0.0)),
        s("-i"),
        path.to_string_lossy().into(),
        s("-frames:v"),
        s("1"),
        s("-vf"),
        format!("scale={W}:{H},format=gray"),
        s("-f"),
        s("rawvideo"),
        s("-"),
    ])?;
    if raw.len() < W * H {
        return Ok((0.5, 0.5));
    }
    let px = |x: usize, y: usize| raw[y * W + x] as f64;
    let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
    for y in 1..H - 1 {
        for x in 1..W - 1 {
            let gx = px(x + 1, y) - px(x - 1, y);
            let gy = px(x, y + 1) - px(x, y - 1);
            let g = (gx * gx + gy * gy).sqrt();
            let (nx, ny) = (x as f64 / W as f64, y as f64 / H as f64);
            // Mild center prior: subjects are usually framed near center.
            let prior = 1.0 - 0.6 * ((nx - 0.5).powi(2) + (ny - 0.45).powi(2)).sqrt();
            let w = g * g * prior.max(0.1);
            sx += w * nx;
            sy += w * ny;
            sw += w;
        }
    }
    if sw < 1e-6 {
        return Ok((0.5, 0.5));
    }
    // Pull halfway back toward center to avoid jittery, edge-hugging crops.
    let (fx, fy) = (sx / sw, sy / sw);
    Ok((
        (0.5 + (fx - 0.5) * 1.4).clamp(0.0, 1.0),
        (0.45 + (fy - 0.45) * 1.2).clamp(0.0, 1.0),
    ))
}
