//! # cm-media
//!
//! Probe, proxies, thumbnails, frame grabs, contact sheets, and the
//! timeline renderer. FFmpeg is used as a codec backend through its CLI;
//! every editing decision (graph layout, transitions, fit, grading, mixing)
//! is made here in Rust.
#![forbid(unsafe_code)]

pub mod ass;
pub mod ffmpeg;
pub mod fx;
pub mod probe;
pub mod render;

pub use ffmpeg::{has_filter, tools, version, MediaError, MediaResult};
pub use probe::probe;
pub use render::{render, Codec, Output, Quality, RenderRequest, RenderResult};

use cm_core::{ClipSource, Project, Rational};
use std::path::{Path, PathBuf};

fn st(s: &str) -> String {
    s.to_string()
}

/// Make a 540p H.264 proxy capped at 30 fps and, from the same decode, score
/// every frame for shot changes. Decoding is the slow part of both jobs (a
/// 1080p60 VP9 film decodes at about 2x real time), so doing them in one pass
/// halves the work. Returns `(time, scene score)` for frames scoring above 0.1;
/// [`cuts_from_scores`] turns them into cuts at any threshold. The proxy appears
/// at `out` only once it is complete and as long as its source.
pub fn make_proxy(src: &Path, out: &Path) -> MediaResult<Vec<(f64, f64)>> {
    let info = probe(src)?;
    atomically(out, |part| encode_proxy(src, &info, part))
}

fn encode_proxy(src: &Path, info: &cm_core::Asset, out: &Path) -> MediaResult<Vec<(f64, f64)>> {
    let src_fps = info.fps.map(|f| f.as_f64()).unwrap_or(30.0);
    let cap = if src_fps > 30.5 { "fps=30," } else { "" };
    // Every frame reaches the null output and only the log is filtered: an output
    // that receives no frames (footage without a single cut) is an error in
    // FFmpeg 8 and later, and it would take the finished proxy down with it.
    let graph = format!(
        "[0:v]{cap}split=2[p][s];\
         [p]scale='if(gt(iw,ih),-2,540)':'if(gt(iw,ih),540,-2)':flags=bilinear,format=yuv420p[pv];\
         [s]scale=160:-2,select='gte(scene,0)',\
         metadata=mode=print:key=lavfi.scene_score:value=0.1:function=greater[sv]"
    );
    let mut args = vec![
        st("-y"),
        st("-threads"),
        st("0"),
        st("-i"),
        src.to_string_lossy().into(),
        st("-filter_complex"),
        graph,
        st("-map"),
        st("[pv]"),
    ];
    if info.has_audio {
        args.extend([
            st("-map"),
            st("0:a:0"),
            st("-c:a"),
            st("aac"),
            st("-b:a"),
            st("128k"),
        ]);
    }
    args.extend([
        st("-c:v"),
        st("libx264"),
        st("-preset"),
        st("veryfast"),
        st("-crf"),
        st("26"),
        st("-g"),
        st("15"),
        st("-movflags"),
        st("+faststart"),
        out.to_string_lossy().into(),
        st("-map"),
        st("[sv]"),
        st("-f"),
        st("null"),
        st("-"),
    ]);
    let log = ffmpeg::run(&args)?;
    // FFmpeg reports success on footage that breaks off half way. A proxy that
    // stops early would show the wrong pictures, so compare lengths.
    let len = |a: &cm_core::Asset| a.duration.map(|d| d.as_f64()).unwrap_or(0.0);
    let (want, got) = (len(info), len(&probe(out)?));
    if got < want - (want * 0.05).max(1.0) {
        return Err(MediaError::Probe {
            path: src.display().to_string(),
            reason: format!("the file is damaged: only {got:.1} of {want:.1} seconds decode"),
        });
    }
    Ok(parse_scene_scores(&log))
}

/// Write a file through `make(temporary path)` and move it into place only when
/// that succeeds, so no reader ever sees half a file and a failure leaves none.
/// The temporary sits beside `out` with the same extension (FFmpeg picks the
/// container from it).
pub fn atomically<T>(out: &Path, make: impl FnOnce(&Path) -> MediaResult<T>) -> MediaResult<T> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let name = |x: Option<&std::ffi::OsStr>| x.unwrap_or_default().to_string_lossy().into_owned();
    let part = out.with_file_name(format!(
        "{}.{}-{}.part.{}",
        name(out.file_stem()),
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        name(out.extension())
    ));
    let made = make(&part).and_then(|v| {
        std::fs::rename(&part, out)?;
        Ok(v)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}

/// `metadata=print` log lines → `(pts_time, lavfi.scene_score)`.
pub fn parse_scene_scores(log: &str) -> Vec<(f64, f64)> {
    let mut out = vec![];
    let mut t = None;
    for line in log.lines() {
        if let Some(i) = line.find("pts_time:") {
            t = line[i + 9..]
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok());
        } else if let Some(i) = line.find("lavfi.scene_score=") {
            if let (Some(time), Ok(score)) = (t.take(), line[i + 18..].trim().parse::<f64>()) {
                out.push((time, score));
            }
        }
    }
    out
}

/// Cut times from frame scene scores at a threshold.
pub fn cuts_from_scores(scores: &[(f64, f64)], threshold: f64) -> Vec<f64> {
    scores
        .iter()
        .filter(|(_, s)| *s > threshold)
        .map(|(t, _)| *t)
        .collect()
}

/// A single source frame (not the composite) as JPEG, for asset thumbnails.
pub fn thumbnail(src: &Path, at: f64, out: &Path, width: u32) -> MediaResult<()> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let args = vec![
        st("-y"),
        st("-ss"),
        format!("{:.3}", at.max(0.0)),
        st("-i"),
        src.to_string_lossy().into(),
        st("-frames:v"),
        st("1"),
        st("-vf"),
        format!("scale={width}:-2"),
        st("-q:v"),
        st("4"),
        out.to_string_lossy().into(),
    ];
    ffmpeg::run(&args).map(|_| ())
}

/// A filmstrip of `n` source frames side by side (timeline clip thumbnails).
pub fn filmstrip(src: &Path, duration: f64, n: u32, height: u32, out: &Path) -> MediaResult<()> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let n = n.clamp(1, 40);
    let rate = n as f64 / duration.max(0.1);
    let args = vec![
        st("-y"),
        st("-i"),
        src.to_string_lossy().into(),
        st("-vf"),
        format!("fps={rate:.5},scale=-2:{height},tile={n}x1"),
        st("-frames:v"),
        st("1"),
        st("-q:v"),
        st("5"),
        out.to_string_lossy().into(),
    ];
    ffmpeg::run(&args).map(|_| ())
}

/// Audio waveform peaks (0..1), `buckets` values, for timeline drawing.
pub fn waveform(src: &Path, buckets: usize) -> MediaResult<Vec<f32>> {
    let raw = ffmpeg::run_stdout(&[
        st("-i"),
        src.to_string_lossy().into(),
        st("-ac"),
        st("1"),
        st("-ar"),
        st("4000"),
        st("-f"),
        st("f32le"),
        st("-"),
    ])?;
    let samples: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let buckets = buckets.max(1);
    let per = (samples.len() / buckets).max(1);
    Ok(samples
        .chunks(per)
        .take(buckets)
        .map(|c| c.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0))
        .collect())
}

/// Render the composite frame at timeline time `t` to a PNG/JPEG.
pub fn render_frame(
    p: &Project,
    project_dir: &Path,
    t: Rational,
    out: &Path,
    scale: f64,
    fonts_dir: Option<PathBuf>,
) -> MediaResult<RenderResult> {
    let t = t
        .max(Rational::ZERO)
        .min((p.duration() - Rational::from_frames(1, p.settings.fps)).max(Rational::ZERO));
    render(
        p,
        &RenderRequest {
            range: Some((t, t)),
            output: out.to_path_buf(),
            kind: Output::Frame,
            scale,
            loudnorm: false,
            project_dir: project_dir.to_path_buf(),
            fonts_dir,
        },
    )
}

/// Grid of composite frames at the given times (e.g. cut points), so an agent
/// can see its edit at a glance. Returns the image path.
pub fn contact_sheet(
    p: &Project,
    project_dir: &Path,
    times: &[Rational],
    out: &Path,
    fonts_dir: Option<PathBuf>,
) -> MediaResult<PathBuf> {
    let tmp = project_dir
        .join(".cinemind")
        .join("tmp")
        .join(format!("cs-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let scale = (360.0 / p.settings.width.max(p.settings.height) as f64).min(1.0);
    let times: Vec<Rational> = times.iter().take(36).copied().collect();
    if times.is_empty() {
        return Err(MediaError::Other("no frames: timeline is empty".into()));
    }
    for (i, t) in times.iter().enumerate() {
        render_frame(
            p,
            project_dir,
            *t,
            &tmp.join(format!("cs-{i:03}.png")),
            scale,
            fonts_dir.clone(),
        )?;
    }
    let n = times.len() as u32;
    let cols = (n as f64).sqrt().ceil() as u32;
    let rows = n.div_ceil(cols);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ffmpeg::run(&[
        st("-y"),
        st("-start_number"),
        st("0"),
        st("-i"),
        tmp.join("cs-%03d.png").to_string_lossy().into(),
        st("-vf"),
        format!("tile={cols}x{rows}:padding=6:margin=6:color=0x121214"),
        st("-frames:v"),
        st("1"),
        st("-update"),
        st("1"),
        out.to_string_lossy().into(),
    ])?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(out.to_path_buf())
}

/// Grid of frames from one source file at the given times (e.g. the middle of
/// each shot of a reference video), so an agent can see its look and framing.
pub fn source_sheet(src: &Path, times: &[f64], out: &Path, width: u32) -> MediaResult<()> {
    if times.is_empty() {
        return Err(MediaError::Other("no frames to show".into()));
    }
    let tmp = out.with_extension("frames");
    std::fs::create_dir_all(&tmp)?;
    let times: Vec<f64> = times.iter().take(36).copied().collect();
    // Seek-and-grab per frame, in parallel: each is an independent, short decode.
    let results: Vec<MediaResult<()>> = std::thread::scope(|sc| {
        let hs: Vec<_> = times
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let f = tmp.join(format!("f-{i:03}.jpg"));
                sc.spawn(move || thumbnail(src, *t, &f, width))
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    results.into_iter().collect::<MediaResult<Vec<()>>>()?;
    let n = times.len() as u32;
    let cols = (n as f64).sqrt().ceil() as u32;
    let rows = n.div_ceil(cols);
    ffmpeg::run(&[
        st("-y"),
        st("-start_number"),
        st("0"),
        st("-i"),
        tmp.join("f-%03d.jpg").to_string_lossy().into(),
        st("-vf"),
        format!("tile={cols}x{rows}:padding=6:margin=6:color=0x121214"),
        st("-frames:v"),
        st("1"),
        st("-update"),
        st("1"),
        out.to_string_lossy().into(),
    ])?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

/// Average brightness and saturation (0..1) of a video, sampled once a second.
pub fn look(src: &Path) -> MediaResult<(f64, f64)> {
    let log = ffmpeg::run(&[
        st("-i"),
        src.to_string_lossy().into(),
        st("-an"),
        st("-vf"),
        st("fps=1,scale=160:-2,signalstats,metadata=print"),
        st("-f"),
        st("null"),
        st("-"),
    ])?;
    let avg = |key: &str| {
        let v: Vec<f64> = log
            .lines()
            .filter_map(|l| l.split_once(key).map(|(_, r)| r))
            .filter_map(|r| r.trim().parse::<f64>().ok())
            .collect();
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    // 8-bit stats: luma 16..235 nominal; saturation up to ~181.
    Ok((
        ((avg("lavfi.signalstats.YAVG=") - 16.0) / 219.0).clamp(0.0, 1.0),
        (avg("lavfi.signalstats.SATAVG=") / 128.0).clamp(0.0, 1.0),
    ))
}

/// Generate a synthetic test clip (color bars + tone). Used by tests and the demo.
pub fn generate_test_clip(
    out: &Path,
    seconds: f64,
    w: u32,
    h: u32,
    pattern: &str,
    freq: u32,
) -> MediaResult<()> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let src = match pattern {
        "mandelbrot" => format!("mandelbrot=s={w}x{h}:r=30"),
        "life" => format!("life=s={w}x{h}:r=30:mold=10:ratio=0.1:death_color=#1a1030:life_color=#ff9a3c,scale={w}:{h}:flags=neighbor"),
        "gradient" => format!("gradients=s={w}x{h}:r=30:speed=0.02:c0=0x1d2b64:c1=0xf8cdda:c2=0xff6a3d:nb_colors=3"),
        "cells" => format!("cellauto=s={w}x{h}:r=30:rule=110,negate,colorize=hue=200:saturation=0.6"),
        _ => format!("testsrc2=s={w}x{h}:r=30"),
    };
    let args = vec![
        st("-y"),
        st("-f"),
        st("lavfi"),
        st("-i"),
        format!("{src},format=yuv420p"),
        st("-f"),
        st("lavfi"),
        st("-i"),
        format!("sine=frequency={freq}:sample_rate=48000,volume=0.3"),
        st("-t"),
        format!("{seconds:.3}"),
        st("-c:v"),
        st("libx264"),
        st("-preset"),
        st("veryfast"),
        st("-crf"),
        st("23"),
        st("-g"),
        st("30"),
        st("-c:a"),
        st("aac"),
        st("-shortest"),
        out.to_string_lossy().into(),
    ];
    ffmpeg::run(&args).map(|_| ())
}

/// Change a finished file's audio level by `gain_db`, with a -1.5 dBTP limiter,
/// copying the video stream untouched. Used to land exports on their loudness
/// target after a measurement. Files without audio (GIF) are left alone.
pub fn apply_audio_gain(path: &Path, gain_db: f64) -> MediaResult<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (codec, bitrate) = match ext.as_str() {
        "mp4" | "m4v" | "m4a" => ("aac", Some("256k")),
        "webm" | "mkv" => ("libopus", Some("192k")),
        "mov" => ("pcm_s16le", None),
        _ => return Ok(()),
    };
    let tmp = path.with_extension(format!("gain.{ext}"));
    let mut args: Vec<String> = [
        "-y",
        "-i",
        &path.to_string_lossy(),
        "-map",
        "0",
        "-c",
        "copy",
        "-af",
        &format!("volume={gain_db:.2}dB,alimiter=limit=0.84:level=false"),
        "-c:a",
        codec,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(b) = bitrate {
        args.extend(["-b:a".to_string(), b.to_string()]);
    }
    if ext == "mp4" || ext == "m4v" {
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }
    args.push(tmp.to_string_lossy().into());
    ffmpeg::run(&args)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// A key for what timeline `[a, b)` looks and sounds like: the clips, captions
/// and assets that touch it (with a second of margin), plus the settings. An
/// edit elsewhere leaves it unchanged, so cached preview chunks survive edits
/// they don't touch.
pub fn range_key(p: &Project, a: f64, b: f64) -> String {
    use sha2::{Digest, Sha256};
    let (lo, hi) = (a - 1.0, b + 1.0);
    let touches = |s: Rational, d: Rational| s.as_f64() < hi && (s + d).as_f64() > lo;
    let mut used = std::collections::BTreeSet::new();
    let tracks: Vec<serde_json::Value> = p
        .tracks
        .iter()
        .map(|t| {
            let mut t = t.clone();
            t.clips.retain(|c| touches(c.start, c.duration));
            for c in &t.clips {
                if let ClipSource::Media { asset_id, .. } = &c.source {
                    used.insert(asset_id.clone());
                }
            }
            serde_json::to_value(&t).unwrap_or_default()
        })
        .collect();
    let captions: Vec<serde_json::Value> = p
        .captions
        .iter()
        .map(|c| {
            let mut c = c.clone();
            c.words.retain(|w| touches(w.start, w.end - w.start));
            serde_json::to_value(&c).unwrap_or_default()
        })
        .collect();
    let assets: Vec<serde_json::Value> = used
        .iter()
        .filter_map(|id| p.assets.get(id))
        .map(|x| serde_json::json!([x.id, x.path, x.proxy, x.kind, x.width, x.height]))
        .collect();
    let v = serde_json::json!({
        "settings": p.settings,
        "tracks": tracks,
        "captions": captions,
        "assets": assets,
    });
    hex::encode(&Sha256::digest(serde_json::to_vec(&v).unwrap_or_default())[..10])
}

#[cfg(test)]
mod range_key_tests {
    use super::*;
    use cm_core::{Aspect, Clip, Settings};

    #[test]
    fn an_edit_elsewhere_keeps_the_key_and_an_edit_here_changes_it() {
        let s = Rational::from_secs;
        let mut p = Project::new("k", Settings::preset(Aspect::Vertical));
        for (i, c) in ["#111111", "#222222"].iter().enumerate() {
            p.tracks[0].clips.push(Clip::with_source(
                ClipSource::Color {
                    color: c.to_string(),
                },
                s(i as i64 * 40),
                s(5),
            ));
        }
        let k = range_key(&p, 0.0, 3.0);
        p.tracks[0].clips[1].opacity = 0.5; // at 40 s
        assert_eq!(range_key(&p, 0.0, 3.0), k);
        p.tracks[0].clips[0].opacity = 0.5; // at 0 s
        assert_ne!(range_key(&p, 0.0, 3.0), k);
    }
}
