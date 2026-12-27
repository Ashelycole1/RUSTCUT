//! # cm-media
//!
//! Probe, proxies, thumbnails, frame grabs, contact sheets, and the
//! timeline renderer. FFmpeg is used as a codec backend through its CLI;
//! every editing decision (graph layout, transitions, fit, grading, mixing)
//! is made here in Rust.
#![forbid(unsafe_code)]

pub mod ass;
pub mod cache;
pub mod encoder;
pub mod ffmpeg;
pub mod fx;
pub mod probe;
pub mod render;
pub mod sfx;

pub use cache::Cached;
pub use ffmpeg::{has_filter, tools, version, MediaError, MediaResult};
pub use probe::{probe, see_through};
pub use render::{render, render_key, Codec, Output, Quality, RenderRequest, RenderResult};

use cm_core::{Project, Rational};
use std::path::{Path, PathBuf};

fn st(s: &str) -> String {
    s.to_string()
}

/// Do independent work on every item, a few at a time, and return the results in
/// the order of the items. Meant for work that is mostly FFmpeg processes: one
/// fewer at once than the machine has threads, and never more than three.
pub fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    in_parallel_at_most(3, items, f)
}

fn in_parallel_at_most<T: Sync, R: Send>(
    most: usize,
    items: &[T],
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let n = workers().min(most).min(items.len());
    if n <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..n)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(x) = items.get(i) else { return mine };
                        mine.push((i, f(x)));
                    }
                })
            })
            .collect();
        hs.into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// How many FFmpeg processes to run at once. More than a few adds memory, not
/// speed: each already uses several threads.
fn workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1))
        .unwrap_or(1)
        .clamp(1, 3)
}

/// Make a 540p H.264 proxy capped at 30 fps and, from the same decode, score
/// every frame for shot changes. Decoding is the slow part of both jobs (a
/// 1080p60 VP9 film decodes at about 2x real time), so doing them in one pass
/// halves the work. Returns `(time, scene score)` for frames scoring above 0.1;
/// [`cuts_from_scores`] turns them into cuts at any threshold. The proxy appears
/// at `out` only once it is complete and as long as its source.
///
/// Proxies are made one at a time, whoever asks: one already keeps the whole
/// processor busy, so importing 50 files must not start 50 encoders.
pub fn make_proxy(src: &Path, out: &Path) -> MediaResult<Vec<(f64, f64)>> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let info = probe(src)?;
    let _turn = ONE.lock().unwrap_or_else(|e| e.into_inner());
    atomically(out, |part| {
        encoder::with_draft_encoder(|e| encode_proxy(src, &info, e, part))
    })
}

/// The container a preview copy of `src` goes in: H.264 in MP4, or, for a
/// cut-out, one that keeps what is see-through.
pub fn proxy_ext(src: &Path) -> &'static str {
    if see_through(src) {
        "mov"
    } else {
        "mp4"
    }
}

fn is_clear(proxy: &Path) -> bool {
    proxy.extension().is_some_and(|e| e == "mov")
}

fn encode_proxy(
    src: &Path,
    info: &cm_core::Asset,
    encoder: encoder::Encoder,
    out: &Path,
) -> MediaResult<Vec<(f64, f64)>> {
    let src_fps = info.fps.map(|f| f.as_f64()).unwrap_or(30.0);
    let cap = if src_fps > 30.5 { "fps=30," } else { "" };
    // Every frame reaches the null output and only the log is filtered: an output
    // that receives no frames (footage without a single cut) is an error in
    // FFmpeg 8 and later, and it would take the finished proxy down with it.
    let clear = is_clear(out);
    let pix = if clear { "yuva444p10le" } else { "yuv420p" };
    let graph = format!(
        "[0:v]{cap}split=2[p][s];\
         [p]scale='if(gt(iw,ih),-2,540)':'if(gt(iw,ih),540,-2)':flags=bilinear,format={pix}[pv];\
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
    if clear {
        args.extend(
            "-c:v prores_ks -profile:v 4444 -alpha_bits 8 -qscale:v 13"
                .split(' ')
                .map(st),
        );
    } else {
        args.extend(encoder.draft_args());
        args.extend([st("-g"), st("15")]);
    }
    args.extend([
        st("-movflags"),
        st("+faststart"),
        out.to_string_lossy().into(),
        st("-map"),
        st("[sv]"),
        st("-f"),
        st("null"),
        st("-"),
    ]);
    let log = ffmpeg::run_in_background(&args)?;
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
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let part = part_name(out);
    let made = make(&part).and_then(|v| {
        std::fs::rename(&part, out)?;
        Ok(v)
    });
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}

/// A temporary name beside `out` that no one else uses.
fn part_name(out: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let name = |x: Option<&std::ffi::OsStr>| x.unwrap_or_default().to_string_lossy().into_owned();
    out.with_file_name(format!(
        "{}.{}-{}.part.{}",
        name(out.file_stem()),
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        name(out.extension())
    ))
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
    // Seeking past the last frame, or at all in a JPEG, is not an error to
    // FFmpeg: it writes nothing. Then the first frame has to do.
    let _ = std::fs::remove_file(out);
    still(src, Some(at.max(0.0)), out, width)?;
    if !out.is_file() {
        still(src, None, out, width)?;
    }
    if !out.is_file() {
        return Err(MediaError::Other(format!(
            "no picture in {}",
            src.display()
        )));
    }
    Ok(())
}

fn still(src: &Path, at: Option<f64>, out: &Path, width: u32) -> MediaResult<()> {
    let mut args = vec![st("-y")];
    if let Some(at) = at {
        args.extend([st("-ss"), format!("{at:.3}")]);
    }
    args.extend([
        st("-i"),
        src.to_string_lossy().into(),
        st("-frames:v"),
        st("1"),
        st("-vf"),
        format!("scale={width}:-2"),
        st("-q:v"),
        st("4"),
        out.to_string_lossy().into(),
    ]);
    ffmpeg::run(&args).map(|_| ())
}

/// How a filmstrip divides a source: `count` tiles, tile `i` showing the source
/// at `i * every` seconds.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct StripLayout {
    pub tile_w: u32,
    pub tile_h: u32,
    pub count: u32,
    pub every: f64,
}

/// The filmstrip layout for a source of this length and shape: a tile every half
/// second, spaced out further on long footage so the strip stays under 100 tiles.
pub fn strip_layout(duration: f64, aspect: f64) -> StripLayout {
    let tile_h = 54;
    let every = ((duration / 100.0 * 10.0).ceil() / 10.0).max(0.5);
    StripLayout {
        tile_w: ((tile_h as f64 * aspect.clamp(0.1, 5.0) / 2.0).round() as u32 * 2).max(2),
        tile_h,
        count: ((duration / every - 1e-6).ceil() as u32).clamp(1, 100),
        every,
    }
}

/// A row of source frames side by side, for drawing a clip on the timeline.
pub fn filmstrip(src: &Path, l: StripLayout, out: &Path) -> MediaResult<()> {
    let dir = out.with_extension("tiles");
    std::fs::create_dir_all(&dir)?;
    let r = strip_tiles(src, l, &dir).and_then(|cells| tile(&cells, l.count, 0, out));
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn strip_tiles(src: &Path, l: StripLayout, dir: &Path) -> MediaResult<Vec<PathBuf>> {
    let cell = |i: u32| dir.join(format!("{i}.jpg"));
    let all: Vec<u32> = (0..l.count).collect();
    // Up to a minute, reading straight through beats seeking to every tile:
    // phone and web footage has a key frame only every few seconds.
    let length = l.count as f64 * l.every;
    let one_pass = l.count > 4 && length <= 60.0;
    if one_pass {
        let r = ffmpeg::run_in_background(&[
            st("-y"),
            st("-threads"),
            st("2"),
            st("-an"),
            st("-i"),
            src.to_string_lossy().into(),
            st("-map"),
            st("0:v:0"),
            st("-vf"),
            format!(
                "fps=1/{}:start_time=0:round=up,scale={}:{}:flags=bilinear,setsar=1",
                l.every, l.tile_w, l.tile_h
            ),
            st("-pix_fmt"),
            st("yuvj420p"),
            st("-frames:v"),
            l.count.to_string(),
            st("-start_number"),
            st("0"),
            st("-q:v"),
            st("5"),
            dir.join("%d.jpg").to_string_lossy().into(),
        ]);
        return kept_tiles(&all, dir, r.err());
    }
    // Many seeks per process, a few processes: see `render_stills`.
    let size = all.len().div_ceil(workers()).clamp(4, 34);
    let parts: Vec<&[u32]> = all.chunks(size).collect();
    let ran = in_parallel(&parts, |part| {
        let mut args = vec![st("-y")];
        for i in *part {
            args.extend([st("-threads"), st("1")]);
            if *i > 0 {
                args.extend([st("-ss"), format!("{:.3}", *i as f64 * l.every)]);
            }
            args.extend([st("-an"), st("-i"), src.to_string_lossy().into()]);
        }
        for (n, i) in part.iter().enumerate() {
            args.extend([
                st("-map"),
                format!("{n}:v:0"),
                st("-vf"),
                format!("scale={}:{}:flags=bilinear,setsar=1", l.tile_w, l.tile_h),
                st("-pix_fmt"),
                st("yuvj420p"),
                st("-frames:v"),
                st("1"),
                st("-update"),
                st("1"),
                st("-threads"),
                st("1"),
                st("-q:v"),
                st("5"),
                cell(*i).to_string_lossy().into(),
            ]);
        }
        ffmpeg::run_in_background(&args).err()
    });
    kept_tiles(&all, dir, ran.into_iter().flatten().next())
}

/// The tile files in order. Sound can outlast the picture: a tile past the last
/// frame repeats it.
fn kept_tiles(all: &[u32], dir: &Path, error: Option<MediaError>) -> MediaResult<Vec<PathBuf>> {
    let cell = |i: u32| dir.join(format!("{i}.jpg"));
    let good = |i: u32| std::fs::metadata(cell(i)).is_ok_and(|m| m.len() > 0);
    if !good(0) {
        return Err(error.unwrap_or_else(|| MediaError::Other("no picture to show".into())));
    }
    let mut last = 0;
    Ok(all
        .iter()
        .map(|&i| {
            if good(i) {
                last = i;
            }
            cell(last)
        })
        .collect())
}

/// Audio waveform peaks (0..1), `rate` of them per second of source.
pub fn waveform(src: &Path, rate: u32) -> MediaResult<Vec<f32>> {
    const SR: u32 = 8000;
    let raw = ffmpeg::run_stdout(&[
        st("-vn"),
        st("-i"),
        src.to_string_lossy().into(),
        st("-map"),
        st("0:a:0"),
        st("-ac"),
        st("1"),
        st("-ar"),
        SR.to_string(),
        st("-f"),
        st("s16le"),
        st("-"),
    ])?;
    let per = (SR / rate.clamp(1, SR)) as usize;
    Ok(raw
        .chunks(per * 2)
        .map(|c| {
            let peak = c
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b).unsigned_abs())
                .max()
                .unwrap_or(0);
            // Three decimals are plenty for drawing and keep the JSON small.
            (peak as f32 / 32.768).round().min(1000.0) / 1000.0
        })
        .collect())
}

/// The request for the composite frame shown at timeline time `t`.
fn frame_request(
    p: &Project,
    project_dir: &Path,
    t: Rational,
    out: PathBuf,
    scale: f64,
    fonts_dir: Option<PathBuf>,
) -> RenderRequest {
    let fps = p.settings.fps;
    let t = t
        .max(Rational::ZERO)
        .min((p.duration() - Rational::from_frames(1, fps)).max(Rational::ZERO));
    // The frame on screen at `t` is the one that began at or before it. A time
    // that came from a rounded decimal (1.0333 for frame 31) means that frame.
    let near = t.snap_to_frame(fps);
    let t = if (near - t).abs() < Rational::new(1, 1000) {
        near
    } else {
        Rational::from_frames(t.to_frames(fps), fps)
    };
    RenderRequest {
        range: Some((t, t)),
        output: out,
        kind: Output::Frame,
        scale,
        loudnorm: false,
        project_dir: project_dir.to_path_buf(),
        fonts_dir,
    }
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
    let out = out.to_path_buf();
    render(p, &frame_request(p, project_dir, t, out, scale, fonts_dir))
}

/// The composite frame at timeline time `t`, from the render cache.
pub fn cached_frame(
    p: &Project,
    project_dir: &Path,
    t: Rational,
    scale: f64,
    fonts_dir: Option<PathBuf>,
) -> MediaResult<Cached> {
    let req = frame_request(p, project_dir, t, PathBuf::new(), scale, fonts_dir);
    cached_render(p, &req)
}

/// What `req` renders to, from the render cache. `req.output` is not used: the
/// file's place follows from its content.
pub fn cached_render(p: &Project, req: &RenderRequest) -> MediaResult<Cached> {
    let kind = match req.kind {
        Output::Frame => cache::Kind::Frame,
        Output::Video {
            codec: Codec::H264, ..
        } => cache::Kind::Clip,
        _ => {
            return Err(MediaError::Other(
                "only frames and H.264 previews are cached".into(),
            ))
        }
    };
    cache::get_or_make(&req.project_dir, kind, &render_key(p, req)?, |f| {
        let mut req = req.clone();
        req.output = f.to_path_buf();
        render(p, &req).map(|_| ())
    })
}

/// Several composite frames from the render cache, in the order asked for.
/// Missing ones are rendered together.
pub fn cached_frames(
    p: &Project,
    project_dir: &Path,
    times: &[Rational],
    scale: f64,
    fonts_dir: Option<PathBuf>,
) -> MediaResult<Vec<Cached>> {
    let mut files = vec![];
    let (mut leads, mut reqs, mut waits) = (vec![], vec![], vec![]);
    for t in times {
        let out = PathBuf::new();
        let mut req = frame_request(p, project_dir, *t, out, scale, fonts_dir.clone());
        let path = cache::path(project_dir, cache::Kind::Frame, &render_key(p, &req)?);
        let mut hit = true;
        if !files.iter().any(|f: &Cached| f.path == path) {
            match cache::claim(&path) {
                cache::Claim::Ready => {}
                cache::Claim::Wait(w) => waits.push(w),
                cache::Claim::Lead(l) => {
                    req.output = part_name(&path);
                    leads.push(l);
                    reqs.push(req);
                    hit = false;
                }
            }
        }
        files.push(Cached { path, hit });
    }
    if let Some(r) = reqs.first() {
        std::fs::create_dir_all(r.output.parent().unwrap_or(project_dir))?;
    }
    let mut first_error = None;
    let made = render::render_stills(p, &reqs);
    for ((lead, req), made) in leads.into_iter().zip(&reqs).zip(made) {
        let r =
            made.and_then(|()| cache::store(&lead.path, |f| Ok(std::fs::rename(&req.output, f)?)));
        if r.is_err() {
            let _ = std::fs::remove_file(&req.output);
        }
        lead.finish(r.as_ref().map(|_| ()).map_err(|e| e.to_string()));
        first_error = first_error.or(r.err());
    }
    // Wait last: ours are done by now, so two sheets never wait for each other.
    for w in waits {
        first_error = first_error.or(w.wait().err());
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(files),
    }
}

/// Lay out JPEGs of one size in a grid, in order, `gap` pixels apart.
fn tile(cells: &[PathBuf], cols: u32, gap: u32, out: &Path) -> MediaResult<()> {
    let rows = (cells.len() as u32).div_ceil(cols);
    // The image reader wants numbered names, and links would need rights that
    // Windows users lack: join the files into one stream of JPEGs instead.
    let all = out.with_extension("cells");
    let bytes: Vec<u8> = cells
        .iter()
        .map(std::fs::read)
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    std::fs::write(&all, bytes)?;
    let r = ffmpeg::run(&[
        st("-y"),
        st("-f"),
        st("image2pipe"),
        st("-c:v"),
        st("mjpeg"),
        st("-i"),
        all.to_string_lossy().into(),
        st("-vf"),
        format!("tile={cols}x{rows}:padding={gap}:margin={gap}:color=0x121214"),
        st("-frames:v"),
        st("1"),
        st("-update"),
        st("1"),
        st("-q:v"),
        st("3"),
        out.to_string_lossy().into(),
    ]);
    let _ = std::fs::remove_file(&all);
    r.map(|_| ())
}

/// Grid of composite frames at the given times (e.g. cut points), so an agent
/// can see its edit at a glance. Both the grid and each frame in it come from
/// the render cache: after an edit only the frames it changed are rendered.
pub fn cached_sheet(
    p: &Project,
    project_dir: &Path,
    times: &[Rational],
    fonts_dir: Option<PathBuf>,
) -> MediaResult<Cached> {
    use sha2::{Digest, Sha256};
    let scale = (360.0 / p.settings.width.max(p.settings.height) as f64).min(1.0);
    let times = &times[..times.len().min(36)];
    if times.is_empty() {
        return Err(MediaError::Other("no frames: timeline is empty".into()));
    }
    let mut h = Sha256::new();
    for t in times {
        let out = PathBuf::new();
        let req = frame_request(p, project_dir, *t, out, scale, fonts_dir.clone());
        h.update(render_key(p, &req)?);
    }
    let key = hex::encode(&h.finalize()[..16]);
    cache::get_or_make(project_dir, cache::Kind::Sheet, &key, |f| {
        let cells: Vec<PathBuf> = cached_frames(p, project_dir, times, scale, fonts_dir)?
            .into_iter()
            .map(|c| c.path)
            .collect();
        tile(&cells, (cells.len() as f64).sqrt().ceil() as u32, 6, f)
    })
}

/// A contact sheet at a path of the caller's choosing. Returns that path.
pub fn contact_sheet(
    p: &Project,
    project_dir: &Path,
    times: &[Rational],
    out: &Path,
    fonts_dir: Option<PathBuf>,
) -> MediaResult<PathBuf> {
    let sheet = cached_sheet(p, project_dir, times, fonts_dir)?;
    atomically(out, |f| Ok(std::fs::copy(&sheet.path, f).map(|_| ())?))?;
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
    // Seek-and-grab per frame: each is an independent, short decode.
    let numbered: Vec<(usize, f64)> = times.iter().copied().enumerate().collect();
    in_parallel(&numbered, |(i, t)| {
        thumbnail(src, *t, &tmp.join(format!("f-{i:03}.jpg")), width)
    })
    .into_iter()
    .collect::<MediaResult<Vec<()>>>()?;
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
        // Its direction is random unless given, and a test clip has to repeat.
        "gradient" => format!("gradients=s={w}x{h}:r=30:speed=0.02:c0=0x1d2b64:c1=0xf8cdda:c2=0xff6a3d:nb_colors=3:x0=0:y0=0:x1={w}:y1={h}:seed=1"),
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

/// Meters integrated loudness as audio passes through, without true peak (which
/// costs an oversampled second look) and without a log line every 100 ms.
pub(crate) const METER: &str = "ebur128=framelog=verbose";

/// The integrated loudness (LUFS) a [`METER`] reported at the end of a run.
pub(crate) fn integrated_loudness(log: &str) -> Option<f64> {
    let (_, summary) = log.rsplit_once("Summary:")?;
    summary
        .lines()
        .find_map(|l| l.trim().strip_prefix("I:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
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
