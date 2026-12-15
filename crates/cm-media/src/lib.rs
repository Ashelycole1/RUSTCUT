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

use cm_core::{Project, Rational};
use std::path::{Path, PathBuf};

fn st(s: &str) -> String {
    s.to_string()
}

/// Make a 540p H.264 proxy for smooth browser preview and scrubbing.
pub fn make_proxy(src: &Path, out: &Path) -> MediaResult<()> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let args = vec![
        st("-y"),
        st("-i"),
        src.to_string_lossy().into(),
        st("-vf"),
        st("scale='if(gt(iw,ih),-2,540)':'if(gt(iw,ih),540,-2)':flags=bilinear,format=yuv420p"),
        st("-c:v"),
        st("libx264"),
        st("-preset"),
        st("veryfast"),
        st("-crf"),
        st("26"),
        st("-g"),
        st("15"),
        st("-c:a"),
        st("aac"),
        st("-b:a"),
        st("128k"),
        st("-movflags"),
        st("+faststart"),
        out.to_string_lossy().into(),
    ];
    ffmpeg::run(&args).map(|_| ())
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
