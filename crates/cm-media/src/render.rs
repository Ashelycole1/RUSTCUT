//! Timeline compiler: turns a [`Project`] (or a time range of it) into one
//! FFmpeg invocation with a filter graph. Frame-accurate, deterministic, and
//! range-aware so preview frames only decode the clips they need.

use crate::ass::AssBuilder;
use crate::ffmpeg::{self, filter_path, MediaError, MediaResult};
use crate::fx;
use cm_core::*;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    H265,
    Av1,
    Vp9,
    Prores,
    Gif,
}

impl Codec {
    pub fn parse(s: &str) -> Option<Codec> {
        Some(match s.to_lowercase().as_str() {
            "h264" | "avc" | "mp4" => Codec::H264,
            "h265" | "hevc" => Codec::H265,
            "av1" => Codec::Av1,
            "vp9" | "webm" => Codec::Vp9,
            "prores" | "mov" => Codec::Prores,
            "gif" => Codec::Gif,
            _ => return None,
        })
    }
    pub fn extension(self) -> &'static str {
        match self {
            Codec::H264 | Codec::H265 | Codec::Av1 => "mp4",
            Codec::Vp9 => "webm",
            Codec::Prores => "mov",
            Codec::Gif => "gif",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Draft,
    Standard,
    High,
}

#[derive(Clone, Debug)]
pub enum Output {
    Video {
        codec: Codec,
        quality: Quality,
    },
    /// One PNG/JPEG frame at the range start.
    Frame,
}

#[derive(Clone, Debug)]
pub struct RenderRequest {
    /// `[start, end)` on the timeline. `None` = whole project.
    pub range: Option<(Rational, Rational)>,
    pub output: PathBuf,
    pub kind: Output,
    /// Downscale factor for previews (1.0 = full resolution).
    pub scale: f64,
    /// Normalise loudness to the project target (export only).
    pub loudnorm: bool,
    /// Folder that relative asset paths resolve against; also where temp files go.
    pub project_dir: PathBuf,
    /// Optional folder with bundled fonts for libass.
    pub fonts_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct RenderResult {
    pub output: PathBuf,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub seconds_taken: f64,
}

/// Bump whenever a change to this crate alters the pixels or samples a render
/// produces: cached renders made by an older renderer are then never served.
pub const RENDERER_VERSION: u32 = 2;

/// A filter graph under construction, with everything it reads from disk.
#[derive(Default)]
struct G {
    inputs: Vec<Vec<String>>,
    chains: Vec<String>,
    /// ASS scripts. Chains name them by [`ass_mark`] until they are written out.
    ass: Vec<String>,
    /// Files the chains read besides the inputs (LUTs, fonts).
    files: Vec<PathBuf>,
    n: usize,
}

/// Stands for ASS script `i` in a chain, so a graph is the same text wherever
/// its temporary files end up.
fn ass_mark(i: usize) -> String {
    format!("\u{1}ass{i}\u{1}")
}

impl G {
    fn input(&mut self, args: Vec<String>) -> usize {
        self.inputs.push(args);
        self.inputs.len() - 1
    }
    fn lbl(&mut self, p: &str) -> String {
        self.n += 1;
        format!("{p}{}", self.n)
    }
    fn chain(&mut self, s: String) {
        self.chains.push(s);
    }
}

/// A concat run of segment labels, the transition into it (kind, duration) and its length.
type Run = (Vec<String>, Option<(&'static str, Rational)>, Rational);
fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(16)
}

fn resolve(dir: &Path, p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() {
        pb
    } else {
        dir.join(pb)
    }
}

fn hex_color(c: &str) -> String {
    format!("0x{}", c.trim_start_matches('#'))
}

/// Piecewise keyframe expression in variable `var` (seconds since clip start).
fn kf_expr(kfs: &[&Keyframe], var: &str, default: f64) -> String {
    if kfs.is_empty() {
        return format!("{default}");
    }
    let mut ks: Vec<&&Keyframe> = kfs.iter().collect();
    ks.sort_by_key(|k| k.time);
    let mut expr = format!("{}", ks.last().unwrap().value);
    for i in (0..ks.len().saturating_sub(1)).rev() {
        let (a, b) = (ks[i], ks[i + 1]);
        let p = fx::ease_expr(var, a.time.as_f64(), b.time.as_f64(), b.easing);
        let seg = format!("({}+({}-{})*{p})", a.value, b.value, a.value);
        expr = format!("if(lt({var},{}),{seg},{expr})", b.time.as_f64());
    }
    format!(
        "if(lt({var},{}),{},{expr})",
        ks[0].time.as_f64(),
        ks[0].value
    )
}

fn atempo_chain(speed: f64) -> Vec<String> {
    let mut v = vec![];
    let mut s = speed;
    while s > 2.0 {
        v.push("atempo=2".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        v.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    if (s - 1.0).abs() > 1e-4 {
        v.push(format!("atempo={s:.5}"));
    }
    v
}

struct Seg<'a> {
    a: Rational,
    b: Rational,
    clip: Option<&'a Clip>,
    trans: Option<(&'static str, Rational)>,
}

struct Ctx<'a> {
    p: &'a Project,
    dir: &'a Path,
    w: u32,
    h: u32,
    fps: Rational,
    /// Read video from 540p proxies (previews, contact sheets, check renders).
    proxies: bool,
    /// A preview: animated zooms skip 2x supersampling (it only removes a
    /// sub-pixel shimmer no one sees at preview size, and costs ~2x).
    draft: bool,
}

impl Ctx<'_> {
    /// Build one clip segment covering timeline `[a, b)` as a W×H yuva stream.
    fn clip_stream(&self, g: &mut G, c: &Clip, a: Rational, b: Rational) -> MediaResult<String> {
        let (w, h, fps) = (self.w, self.h, self.fps);
        let len = b - a;
        let lenf = len.as_f64();
        let offset = (a - c.start).as_f64(); // seconds into the clip (may be negative: lead handle)
        let mut pre = String::new();
        let src_label: String;
        let src_dims: Option<(u32, u32)>;
        match &c.source {
            ClipSource::Media { asset_id, .. } => {
                let asset = self
                    .p
                    .assets
                    .get(asset_id)
                    .ok_or_else(|| MediaError::Other(format!("missing asset {asset_id}")))?;
                let path = asset
                    .proxy
                    .as_deref()
                    .filter(|_| self.proxies && asset.kind == AssetKind::Video)
                    .map(|q| resolve(self.dir, q))
                    .filter(|q| q.is_file())
                    .unwrap_or_else(|| resolve(self.dir, &asset.path));
                src_dims = asset.width.zip(asset.height);
                if asset.kind == AssetKind::Image {
                    let i = g.input(vec![
                        "-loop".into(),
                        "1".into(),
                        "-framerate".into(),
                        fps.to_string(),
                        "-t".into(),
                        format!("{:.6}", lenf + 0.2),
                        "-i".into(),
                        path.to_string_lossy().into(),
                    ]);
                    src_label = format!("[{i}:v]");
                    pre.push_str("setpts=PTS-STARTPTS");
                } else {
                    let sp = c.speed;
                    let sdur = (len * speed_rational(sp)).as_f64();
                    let (mut s0, lead_missing) = if c.reverse {
                        let s = c.source_out().as_f64() - (b - c.start).as_f64() * sp;
                        (s, 0.0)
                    } else {
                        let s = c.source_in().as_f64() + offset * sp;
                        if s < 0.0 {
                            (s, -s / sp)
                        } else {
                            (s, 0.0)
                        }
                    };
                    s0 = s0.max(0.0);
                    let i = g.input(vec![
                        "-ss".into(),
                        format!("{s0:.6}"),
                        "-t".into(),
                        format!("{:.6}", sdur + 0.25),
                        "-i".into(),
                        path.to_string_lossy().into(),
                    ]);
                    src_label = format!("[{i}:v]");
                    pre.push_str("setpts=PTS-STARTPTS");
                    if c.reverse {
                        pre.push_str(&format!(",trim=duration={sdur:.6},reverse"));
                    }
                    if (sp - 1.0).abs() > 1e-4 {
                        pre.push_str(&format!(",setpts=PTS/{sp:.5}"));
                    }
                    if lead_missing > 0.0 {
                        pre.push_str(&format!(
                            ",tpad=start_duration={lead_missing:.6}:start_mode=clone"
                        ));
                    }
                }
            }
            ClipSource::Color { color } => {
                let l = g.lbl("col");
                g.chain(format!(
                    "color=c={}:s={w}x{h}:r={fps}:d={lenf:.6}[{l}]",
                    hex_color(color)
                ));
                src_label = format!("[{l}]");
                pre.push_str("setpts=PTS-STARTPTS");
                src_dims = Some((w, h));
            }
            ClipSource::Text(_) => {
                // Text on a visual track renders as transparent; titles go through libass.
                let l = g.lbl("txt");
                g.chain(format!(
                    "color=c=black@0.0:s={w}x{h}:r={fps}:d={lenf:.6},format=yuva420p[{l}]"
                ));
                return Ok(format!("[{l}]"));
            }
        }
        let mut f: Vec<String> = vec![pre, format!("fps={fps}"), "format=yuva420p".into()];
        let t = &c.transform;
        let [cl, ct, cr, cb] = t.crop;
        if cl + ct + cr + cb > 1e-4 {
            f.push(format!(
                "crop=iw*{:.5}:ih*{:.5}:iw*{cl:.5}:ih*{ct:.5}",
                (1.0 - cl - cr).max(0.05),
                (1.0 - ct - cb).max(0.05)
            ));
        }
        if t.flip_h {
            f.push("hflip".into());
        }
        if t.flip_v {
            f.push("vflip".into());
        }
        let [fx_, fy_] = t.focus;
        let main_chain = f.join(",");
        let lin = g.lbl("s");
        g.chain(format!("{src_label}{main_chain}[{lin}]"));
        // Fit into the frame.
        let fitted = g.lbl("fit");
        let full_frame = matches!(c.fit, Fit::Fill | Fit::Stretch | Fit::BlurFill)
            || src_dims
                .map(|(sw, sh)| (sw as f64 / sh as f64 - w as f64 / h as f64).abs() < 0.01)
                .unwrap_or(false);
        match c.fit {
            Fit::Fill => g.chain(format!(
                "[{lin}]scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h}:x='(iw-ow)*{fx_:.4}':y='(ih-oh)*{fy_:.4}',setsar=1[{fitted}]"
            )),
            Fit::Stretch => g.chain(format!("[{lin}]scale={w}:{h}:flags=lanczos,setsar=1[{fitted}]")),
            Fit::Fit => g.chain(format!("[{lin}]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,setsar=1[{fitted}]")),
            Fit::BlurFill => {
                let (x1, x2, bg, fg) = (g.lbl("bf"), g.lbl("bf"), g.lbl("bf"), g.lbl("bf"));
                g.chain(format!("[{lin}]split[{x1}][{x2}]"));
                g.chain(format!(
                    "[{x1}]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},gblur=sigma=12,eq=brightness=-0.06:saturation=1.1,scale={w}:{h},setsar=1[{bg}]",
                    sw = (w / 4).max(16) & !1,
                    sh = (h / 4).max(16) & !1
                ));
                g.chain(format!("[{x2}]scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,setsar=1[{fg}]"));
                g.chain(format!("[{bg}][{fg}]overlay=x=(W-w)/2:y=(H-h)/2:format=auto,format=yuva420p[{fitted}]"));
            }
        }
        // Effects on the fitted picture.
        let mut cur = fitted;
        let clip_dur = c.duration.as_f64();
        for e in &c.effects {
            if let Effect::Lut { path } = e {
                g.files.push(PathBuf::from(path));
            }
            if let Some(chain) = fx::video_chain(e, clip_dur, fps.as_f64(), w, h) {
                let chain = chain.replace("in_time", &format!("(in_time+{:.6})", offset.max(0.0)));
                let out = g.lbl("e");
                if chain.contains("[lka]") {
                    let (a1, b1, c1) = (g.lbl("lk"), g.lbl("lk"), g.lbl("lk"));
                    let chain = chain
                        .replace("[lka]", &format!("[{a1}]"))
                        .replace("[lkb]", &format!("[{b1}]"))
                        .replace("[lkc]", &format!("[{c1}]"));
                    g.chain(format!("[{cur}]{chain},format=yuva420p[{out}]"));
                } else {
                    g.chain(format!("[{cur}]{chain},format=yuva420p[{out}]"));
                }
                cur = out;
            }
        }
        // Transform: scale, rotation, opacity, position (with keyframes).
        let kf = |prop: &str| {
            c.keyframes
                .iter()
                .filter(|k| k.property == prop)
                .collect::<Vec<_>>()
        };
        let tvar = format!("(t+{offset:.6})");
        let mut tf: Vec<String> = vec![];
        let scale_kf = kf("scale");
        if !scale_kf.is_empty() {
            // Animated scale ≥ 1 via smooth supersampled zoom.
            let z = kf_expr(
                &scale_kf,
                &format!("(in_time+{:.6})", offset.max(0.0)),
                t.scale,
            );
            let ss = if self.draft { 1 } else { 2 };
            let flags = if self.draft { "bilinear" } else { "lanczos" };
            tf.push(format!(
                "scale={}:{}:flags={flags},zoompan=z='max(1,{z})':x='(iw-iw/zoom)/2':y='(ih-ih/zoom)/2':d=1:s={w}x{h}:fps={fps}",
                w * ss,
                h * ss
            ));
        } else if (t.scale - 1.0).abs() > 1e-4 {
            tf.push(format!(
                "scale=iw*{s:.5}:ih*{s:.5}:flags=lanczos",
                s = t.scale.clamp(0.01, 20.0)
            ));
        }
        let rot_kf = kf("rotation");
        if t.rotation.abs() > 1e-3 || !rot_kf.is_empty() {
            let a = kf_expr(&rot_kf, &tvar, t.rotation);
            tf.push(format!(
                "format=yuva420p,rotate=a='({a})*PI/180':ow='hypot(iw,ih)':oh=ow:c=none"
            ));
        }
        if c.opacity < 0.999 {
            tf.push(format!(
                "format=yuva420p,colorchannelmixer=aa={:.4}",
                c.opacity
            ));
        }
        if c.fade_in.is_positive() && offset <= 0.0 {
            tf.push(format!(
                "fade=t=in:st={:.6}:d={:.6}:alpha=1",
                (-offset).max(0.0),
                c.fade_in.as_f64()
            ));
        }
        if c.fade_out.is_positive() {
            let st = clip_dur - c.fade_out.as_f64() - offset;
            if st >= 0.0 {
                tf.push(format!(
                    "fade=t=out:st={st:.6}:d={:.6}:alpha=1",
                    c.fade_out.as_f64()
                ));
            }
        }
        if !tf.is_empty() {
            let out = g.lbl("tf");
            g.chain(format!("[{cur}]{}[{out}]", tf.join(",")));
            cur = out;
        }
        let xk = kf("x");
        let yk = kf("y");
        let needs_canvas = !full_frame
            || (t.scale - 1.0).abs() > 1e-4
            || t.rotation.abs() > 1e-3
            || !rot_kf.is_empty()
            || t.x.abs() > 1e-4
            || t.y.abs() > 1e-4
            || !xk.is_empty()
            || !yk.is_empty();
        let out = g.lbl("clip");
        if needs_canvas {
            let cv = g.lbl("cv");
            g.chain(format!(
                "color=c=black@0.0:s={w}x{h}:r={fps}:d={lenf:.6},format=yuva420p[{cv}]"
            ));
            let xe = kf_expr(&xk, &tvar, t.x);
            let ye = kf_expr(&yk, &tvar, t.y);
            g.chain(format!(
                "[{cv}][{cur}]overlay=x='(W-w)/2+({xe})*W':y='(H-h)/2+({ye})*H':eval=frame:format=auto:eof_action=pass,format=yuva420p,tpad=stop_mode=clone:stop_duration={lenf:.6},trim=duration={lenf:.6},setpts=PTS-STARTPTS,settb=AVTB,setsar=1[{out}]"
            ));
        } else {
            g.chain(format!("[{cur}]format=yuva420p,tpad=stop_mode=clone:stop_duration={lenf:.6},trim=duration={lenf:.6},setpts=PTS-STARTPTS,settb=AVTB,setsar=1[{out}]"));
        }
        Ok(format!("[{out}]"))
    }

    fn gap(&self, g: &mut G, len: Rational) -> String {
        let l = g.lbl("gap");
        g.chain(format!(
            "color=c=black@0.0:s={}x{}:r={}:d={:.6},format=yuva420p,settb=AVTB,setsar=1[{l}]",
            self.w,
            self.h,
            self.fps,
            len.as_f64()
        ));
        format!("[{l}]")
    }

    /// One visual track as a W×H stream covering `[r0, r1)`, or None if empty there.
    fn track_stream(
        &self,
        g: &mut G,
        track: &Track,
        r0: Rational,
        r1: Rational,
    ) -> MediaResult<Option<String>> {
        let clips: Vec<&Clip> = track
            .clips
            .iter()
            .filter(|c| !matches!(c.source, ClipSource::Text(_)))
            .collect();
        if clips.is_empty() {
            return Ok(None);
        }
        // Transition handles.
        let n = clips.len();
        let mut lead = vec![Rational::ZERO; n];
        let mut tail = vec![Rational::ZERO; n];
        let mut trans: Vec<Option<(&'static str, Rational)>> = vec![None; n];
        for i in 1..n {
            if let Some(tr) = &clips[i].transition_in {
                if clips[i - 1].end() == clips[i].start {
                    let d = tr
                        .duration
                        .min(clips[i].duration)
                        .min(clips[i - 1].duration)
                        .snap_to_frame(self.fps);
                    if d.is_positive() {
                        let half = Rational::new(d.num(), d.den() * 2).snap_to_frame(self.fps);
                        let d = half + half;
                        lead[i] = half;
                        tail[i - 1] = half;
                        trans[i] = Some((fx::xfade_name(&tr.kind), d));
                    }
                }
            }
        }
        let sel: Vec<usize> = (0..n)
            .filter(|&i| clips[i].start - lead[i] < r1 && clips[i].end() + tail[i] > r0)
            .collect();
        if sel.is_empty() {
            return Ok(None);
        }
        // Drop transitions whose partner is not selected.
        for (k, &i) in sel.iter().enumerate() {
            if trans[i].is_some() && (k == 0 || sel[k - 1] != i - 1) {
                trans[i] = None;
                lead[i] = Rational::ZERO;
            }
            if i + 1 < n && trans[i + 1].is_some() && !sel.contains(&(i + 1)) {
                tail[i] = Rational::ZERO;
            }
        }
        // A segment starts and ends inside the range unless a transition needs
        // its handles: a range deep into a long clip seeks there instead of
        // decoding (and discarding) everything before it.
        let seg_a = |i: usize| {
            let a = clips[i].start - lead[i];
            if trans[i].is_none() && lead[i].is_zero() {
                a.max(r0)
            } else {
                a
            }
        };
        let seg_b = |i: usize| {
            let b = clips[i].end() + tail[i];
            if tail[i].is_zero() {
                b.min(r1)
            } else {
                b
            }
        };
        let first = sel[0];
        let t0 = r0.min(seg_a(first));
        let mut segs: Vec<Seg> = vec![];
        let mut cursor = t0;
        for &i in &sel {
            let c = clips[i];
            let a = seg_a(i);
            let tr = trans[i];
            if tr.is_none() && a > cursor {
                segs.push(Seg {
                    a: cursor,
                    b: a,
                    clip: None,
                    trans: None,
                });
            }
            let b = seg_b(i);
            segs.push(Seg {
                a,
                b,
                clip: Some(c),
                trans: tr,
            });
            cursor = b;
        }
        if cursor < r1 {
            segs.push(Seg {
                a: cursor,
                b: r1,
                clip: None,
                trans: None,
            });
        }
        // Build streams, grouping concat runs split at transitions.
        let mut runs: Vec<Run> = vec![];
        for s in &segs {
            let label = match s.clip {
                Some(c) => self.clip_stream(g, c, s.a, s.b)?,
                None => self.gap(g, s.b - s.a),
            };
            if s.trans.is_some() || runs.is_empty() {
                runs.push((vec![label], s.trans, s.b - s.a));
            } else {
                let r = runs.last_mut().unwrap();
                r.0.push(label);
                r.2 = r.2 + (s.b - s.a);
            }
        }
        let mut acc: Option<(String, Rational)> = None;
        for (labels, tr, len) in runs {
            let joined = if labels.len() == 1 {
                labels[0].clone()
            } else {
                let l = g.lbl("cat");
                g.chain(format!(
                    "{}concat=n={}:v=1:a=0[{l}]",
                    labels.join(""),
                    labels.len()
                ));
                format!("[{l}]")
            };
            acc = Some(match (acc, tr) {
                (None, _) => (joined, len),
                (Some((prev, plen)), Some((name, d))) => {
                    let l = g.lbl("xf");
                    g.chain(format!(
                        "{prev}{joined}xfade=transition={name}:duration={:.6}:offset={:.6}[{l}]",
                        d.as_f64(),
                        (plen - d).as_f64()
                    ));
                    (format!("[{l}]"), plen + len - d)
                }
                (Some((prev, plen)), None) => {
                    let l = g.lbl("cat");
                    g.chain(format!("{prev}{joined}concat=n=2:v=1:a=0[{l}]"));
                    (format!("[{l}]"), plen + len)
                }
            });
        }
        let (label, _) = acc.unwrap();
        let out = g.lbl("trk");
        g.chain(format!(
            "{label}trim=start={:.6}:duration={:.6},setpts=PTS-STARTPTS[{out}]",
            (r0 - t0).as_f64(),
            (r1 - r0).as_f64()
        ));
        Ok(Some(format!("[{out}]")))
    }

    /// Mixed stereo audio for `[r0, r1)`.
    fn audio(&self, g: &mut G, r0: Rational, r1: Rational, loudnorm: bool) -> MediaResult<String> {
        let d = (r1 - r0).as_f64();
        let mut buses: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for track in &self.p.tracks {
            if track.muted || track.kind == TrackKind::Text {
                continue;
            }
            let role = track.role.clone().unwrap_or_else(|| match track.kind {
                TrackKind::Audio => "music".into(),
                _ => "dialogue".into(),
            });
            for c in &track.clips {
                if c.mute || c.end() <= r0 || c.start >= r1 {
                    continue;
                }
                let ClipSource::Media { asset_id, .. } = &c.source else {
                    continue;
                };
                let Some(asset) = self.p.assets.get(asset_id) else {
                    continue;
                };
                if !asset.has_audio || asset.kind == AssetKind::Image {
                    continue;
                }
                let a = c.start.max(r0);
                let b = c.end().min(r1);
                let len = (b - a).as_f64();
                let sp = c.speed;
                let off = (a - c.start).as_f64();
                let sdur = len * sp;
                let s0 = if c.reverse {
                    c.source_out().as_f64() - (b - c.start).as_f64() * sp
                } else {
                    c.source_in().as_f64() + off * sp
                };
                let path = resolve(self.dir, &asset.path);
                let i = g.input(vec![
                    "-ss".into(),
                    format!("{:.6}", s0.max(0.0)),
                    "-t".into(),
                    format!("{:.6}", sdur + 0.1),
                    "-i".into(),
                    path.to_string_lossy().into(),
                ]);
                let mut f = vec![
                    format!("[{i}:a]asetpts=PTS-STARTPTS"),
                    "aresample=48000".into(),
                    "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
                ];
                if c.reverse {
                    f.push(format!("atrim=0:{sdur:.6},areverse"));
                }
                f.extend(atempo_chain(sp));
                for e in &c.effects {
                    if let Some(ch) = fx::audio_chain(e) {
                        f.push(ch);
                    }
                }
                let gain = track.gain_db + c.gain_db;
                let gk: Vec<&Keyframe> = c
                    .keyframes
                    .iter()
                    .filter(|k| k.property == "gain_db")
                    .collect();
                if !gk.is_empty() {
                    let e = kf_expr(&gk, &format!("(t+{off:.6})"), 0.0);
                    f.push(format!("volume='pow(10,({gain:.3}+{e})/20)':eval=frame"));
                } else if gain.abs() > 1e-3 {
                    f.push(format!("volume={gain:.3}dB"));
                }
                // Explicit fades, plus 8 ms anti-click ramps at every edit point.
                let fi = c.fade_in.as_f64().max(0.008);
                if off < fi {
                    f.push(format!("afade=t=in:st=0:d={:.6}", (fi - off).max(0.004)));
                }
                let fo = c.fade_out.as_f64().max(0.008);
                let fo_start = (c.end() - a).as_f64() - fo;
                f.push(format!("apad,atrim=0:{len:.6}"));
                if fo_start < len {
                    f.push(format!(
                        "afade=t=out:st={:.6}:d={:.6}",
                        fo_start.max(0.0),
                        fo.min(len)
                    ));
                }
                let delay = ((a - r0).as_f64() * 1000.0).round() as i64;
                if delay > 0 {
                    f.push(format!("adelay={delay}:all=1"));
                }
                let l = g.lbl("a");
                g.chain(format!("{}[{l}]", f.join(",")));
                buses
                    .entry(role.clone())
                    .or_default()
                    .push(format!("[{l}]"));
            }
        }
        if buses.is_empty() {
            let l = g.lbl("silence");
            g.chain(format!("anullsrc=r=48000:cl=stereo,atrim=0:{d:.6}[{l}]"));
            return Ok(format!("[{l}]"));
        }
        let mut mixed: std::collections::BTreeMap<String, String> = Default::default();
        for (role, ins) in buses {
            let l = g.lbl("bus");
            if ins.len() == 1 {
                g.chain(format!("{}anull[{l}]", ins[0]));
            } else {
                g.chain(format!(
                    "{}amix=inputs={}:normalize=0:duration=longest[{l}]",
                    ins.join(""),
                    ins.len()
                ));
            }
            mixed.insert(role, format!("[{l}]"));
        }
        let ducking = self
            .p
            .metadata
            .get("ducking")
            .map(|v| v != "off")
            .unwrap_or(true);
        if ducking && mixed.contains_key("dialogue") && mixed.contains_key("music") {
            let dlg = mixed.remove("dialogue").unwrap();
            let mus = mixed.remove("music").unwrap();
            let (d1, d2, md) = (g.lbl("dk"), g.lbl("dk"), g.lbl("dk"));
            g.chain(format!("{dlg}asplit[{d1}][{d2}]"));
            g.chain(format!("{mus}[{d2}]sidechaincompress=threshold=0.025:ratio=6:attack=25:release=450:makeup=1[{md}]"));
            mixed.insert("dialogue".into(), format!("[{d1}]"));
            mixed.insert("music".into(), format!("[{md}]"));
        }
        let ins: Vec<String> = mixed.into_values().collect();
        let l = g.lbl("mix");
        if ins.len() == 1 {
            g.chain(format!(
                "{}apad=whole_dur={d:.6},atrim=0:{d:.6}[{l}]",
                ins[0]
            ));
        } else {
            g.chain(format!("{}amix=inputs={}:normalize=0:duration=longest,apad=whole_dur={d:.6},atrim=0:{d:.6}[{l}]", ins.join(""), ins.len()));
        }
        if loudnorm {
            let m = g.lbl("master");
            g.chain(format!(
                "[{l}]loudnorm=I={:.1}:TP=-1.5:LRA=11,aresample=48000,alimiter=limit=0.84:level=false[{m}]",
                self.p.settings.loudness_target
            ));
            return Ok(format!("[{m}]"));
        }
        Ok(format!("[{l}]"))
    }
}

/// The ASS script for text clips and captions in `[r0, r1)`, if there are any.
fn ass_script(p: &Project, w: u32, h: u32, r0: Rational, r1: Rational) -> Option<String> {
    let mut b = AssBuilder::new(w, h);
    let len = (r1 - r0).as_f64();
    for t in p.tracks.iter().filter(|t| !t.hidden) {
        for c in &t.clips {
            if let ClipSource::Text(spec) = &c.source {
                if c.end() > r0 && c.start < r1 {
                    b.text(spec, (c.start - r0).as_f64(), (c.end() - r0).as_f64());
                }
            }
        }
    }
    for cap in p.captions.iter().filter(|c| !c.hidden) {
        b.captions(cap, r0.as_f64(), len);
    }
    (!b.is_empty()).then(|| b.build())
}

/// A path for a temporary file no other render uses.
fn temp_file(dir: &Path, kind: &str, ext: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    dir.join(format!(
        "{kind}-{}-{}.{ext}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Temporary files of one FFmpeg run, deleted when it is over.
#[derive(Default)]
struct Temps(Vec<PathBuf>);

impl Drop for Temps {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// What one request adds to a graph: its output labels, length and frame size.
struct Shot {
    video: String,
    audio: Option<String>,
    d: f64,
    w: u32,
    h: u32,
}

/// Add the graph for `req` to `g`. Reads no media and writes nothing.
fn plan(p: &Project, req: &RenderRequest, g: &mut G) -> MediaResult<Shot> {
    let total = p.duration();
    let (r0, r1) = req.range.unwrap_or((Rational::ZERO, total));
    let r1 = if matches!(req.kind, Output::Frame) {
        r0 + Rational::from_frames(1, p.settings.fps)
    } else {
        r1
    };
    if r1 <= r0 {
        return Err(MediaError::Other("nothing to render: the timeline is empty or the range has zero length. Add clips with timeline.add_clip first.".into()));
    }
    let scale = req.scale.clamp(0.05, 1.0);
    let w = even(p.settings.width as f64 * scale);
    let h = even(p.settings.height as f64 * scale);
    let fps = p.settings.fps;
    let ctx = Ctx {
        p,
        dir: &req.project_dir,
        w,
        h,
        fps,
        // Proxies are 540p: good for any output whose short side is 600 px or less,
        // and they seek and decode several times faster than large originals.
        proxies: w.min(h) <= 600
            && !matches!(req.kind, Output::Video { quality: Quality::High | Quality::Standard, .. } if scale >= 0.99),
        draft: matches!(
            req.kind,
            Output::Video {
                quality: Quality::Draft,
                ..
            }
        ),
    };
    let d = (r1 - r0).as_f64();
    let base = g.lbl("base");
    g.chain(format!(
        "color=c={}:s={w}x{h}:r={fps}:d={d:.6},format=yuva420p,settb=AVTB[{base}]",
        hex_color(&p.settings.background)
    ));
    let mut cur = format!("[{base}]");
    for t in p
        .tracks
        .iter()
        .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Overlay) && !t.hidden)
    {
        if let Some(s) = ctx.track_stream(g, t, r0, r1)? {
            let l = g.lbl("comp");
            g.chain(format!(
                "{cur}{s}overlay=format=auto:eof_action=pass:shortest=0[{l}]"
            ));
            cur = format!("[{l}]");
        }
    }
    let vout = g.lbl("vout");
    let mut tail = format!("{cur}format=yuv420p");
    if let Some(ass) = ass_script(p, w, h, r0, r1) {
        tail.push_str(&format!(",subtitles=f='{}'", ass_mark(g.ass.len())));
        g.ass.push(ass);
        if let Some(fd) = &req.fonts_dir {
            tail.push_str(&format!(":fontsdir='{}'", filter_path(fd)));
            g.files.push(fd.clone());
        }
    }
    if matches!(
        req.kind,
        Output::Video {
            codec: Codec::Gif,
            ..
        }
    ) {
        tail.push_str(",fps=15,split[ga][gb];[ga]palettegen=stats_mode=diff[gp];[gb][gp]paletteuse=dither=bayer:bayer_scale=4");
    }
    g.chain(format!("{tail}[{vout}]"));
    let video_only = matches!(req.kind, Output::Frame)
        || matches!(
            req.kind,
            Output::Video {
                codec: Codec::Gif,
                ..
            }
        );
    let aout = if video_only {
        None
    } else {
        Some(ctx.audio(g, r0, r1, req.loudnorm)?)
    };
    Ok(Shot {
        video: format!("[{vout}]"),
        audio: aout,
        d,
        w,
        h,
    })
}

/// Identity of a file's contents without reading them: size and time of change.
/// A folder (fonts) counts as the files in it.
pub(crate) fn stamp(f: &Path) -> String {
    let Ok(m) = std::fs::metadata(f) else {
        return "missing".into();
    };
    let when = |m: &std::fs::Metadata| {
        m.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    };
    if m.is_dir() {
        let mut v: Vec<String> = std::fs::read_dir(f)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| Some((e.file_name(), e.metadata().ok()?)))
                    .map(|(n, m)| format!("{}:{}:{}", n.to_string_lossy(), m.len(), when(&m)))
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        return v.join("|");
    }
    format!("{}:{}", m.len(), when(&m))
}

/// A name for what `req` renders to: equal keys mean equal pictures and sound.
///
/// It is made from the finished filter graph rather than from the project, so it
/// covers exactly what the renderer reads: clips, their neighbours in
/// transitions, keyframes, captions, ducking, track switches, frame size and
/// loudness, plus the size and time of change of every file opened (originals or
/// proxies, whichever is used, LUTs, fonts) and of FFmpeg itself. Anything the
/// graph does not mention, such as an edit elsewhere, cannot change it. Fonts
/// installed in the system are the one input not covered.
pub fn render_key(p: &Project, req: &RenderRequest) -> MediaResult<String> {
    use sha2::{Digest, Sha256};
    static FFMPEG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let mut g = G::default();
    let shot = plan(p, req, &mut g)?;
    let mut h = Sha256::new();
    // Length-prefixed, so two different lists never run together.
    let mut add = |s: &str| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    };
    add(&format!("cinemind renderer {RENDERER_VERSION}"));
    add(FFMPEG.get_or_init(|| {
        ffmpeg::tools()
            .map(|t| format!("{} {}", t.ffmpeg.display(), stamp(&t.ffmpeg)))
            .unwrap_or_default()
    }));
    add(&format!(
        "{:?} {:?} {} {} {} {}",
        req.kind, shot.audio, p.settings.fps, shot.d, shot.w, shot.h
    ));
    // Many clips share a few files: look at each file once.
    let mut seen: std::collections::HashMap<&str, String> = Default::default();
    for i in &g.inputs {
        for a in i {
            add(a);
        }
        if let Some(f) = i.last() {
            add(seen.entry(f).or_insert_with(|| stamp(Path::new(f))));
        }
    }
    for x in g.chains.iter().chain(&g.ass) {
        add(x);
    }
    for f in &g.files {
        add(&stamp(f));
    }
    Ok(hex::encode(&h.finalize()[..16]))
}

/// The input and filter-graph part of a command line. Temporary files the graph
/// needs are written to `tmp` and recorded in `temps`.
fn graph_args(g: &G, tmp: &Path, temps: &mut Temps) -> MediaResult<Vec<String>> {
    let mut graph = g.chains.join(";\n");
    for (i, script) in g.ass.iter().enumerate() {
        let f = temp_file(tmp, "text", "ass");
        std::fs::write(&f, script)?;
        graph = graph.replace(&ass_mark(i), &filter_path(&f));
        temps.0.push(f);
    }
    let mut args: Vec<String> = vec!["-y".into()];
    for i in &g.inputs {
        args.extend(i.iter().cloned());
    }
    // Short graphs go on the command line: finding out how this FFmpeg reads one
    // from a file costs two process starts.
    if graph.len() < 6000 {
        args.extend(["-filter_complex".into(), graph]);
    } else {
        let f = temp_file(tmp, "graph", "txt");
        std::fs::write(&f, graph)?;
        args.extend([
            ffmpeg::graph_file_option().into(),
            f.to_string_lossy().into(),
        ]);
        temps.0.push(f);
    }
    Ok(args)
}

/// Output options for one rendered picture, by file type.
fn still_args(out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-frames:v", "1", "-update", "1"].map(String::from).into();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    if matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg") {
        a.extend(["-q:v".into(), "3".into()]);
    }
    a.push(out.to_string_lossy().into());
    a
}

/// The full FFmpeg argument list for `req`.
fn build_args(
    p: &Project,
    req: &RenderRequest,
    g: &G,
    shot: &Shot,
    tmp: &Path,
    temps: &mut Temps,
) -> MediaResult<Vec<String>> {
    let (fps, d) = (p.settings.fps, shot.d);
    let mut args = graph_args(g, tmp, temps)?;
    args.extend(["-map".into(), shot.video.clone()]);
    if let Some(a) = &shot.audio {
        args.extend(["-map".into(), a.clone()]);
    }
    match &req.kind {
        Output::Frame => {
            args.extend(still_args(&req.output));
            return Ok(args);
        }
        Output::Video { codec, quality } => {
            let (preset, crf) = match quality {
                // x264's medium is its own default and visually transparent at CRF 17;
                // slower presets cost ~2x for gains no viewer sees.
                // Draft is for previews: ultrafast encodes ~5x faster than veryfast.
                Quality::Draft => ("ultrafast", 26),
                Quality::Standard => ("fast", 19),
                Quality::High => ("medium", 17),
            };
            args.extend(["-r".into(), fps.to_string(), "-t".into(), format!("{d:.6}")]);
            let vc: Vec<String> = match codec {
                Codec::H264 => vec![
                    "-c:v",
                    "libx264",
                    "-preset",
                    preset,
                    "-crf",
                    &crf.to_string(),
                    "-pix_fmt",
                    "yuv420p",
                    "-profile:v",
                    "high",
                    "-movflags",
                    "+faststart",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                Codec::H265 => vec![
                    "-c:v",
                    "libx265",
                    "-preset",
                    preset,
                    "-crf",
                    &(crf + 3).to_string(),
                    "-pix_fmt",
                    "yuv420p",
                    "-tag:v",
                    "hvc1",
                    "-movflags",
                    "+faststart",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                Codec::Av1 => vec![
                    "-c:v",
                    "libsvtav1",
                    "-preset",
                    "8",
                    "-crf",
                    &(crf + 10).to_string(),
                    "-pix_fmt",
                    "yuv420p",
                    "-movflags",
                    "+faststart",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                Codec::Vp9 => vec![
                    "-c:v",
                    "libvpx-vp9",
                    "-b:v",
                    "0",
                    "-crf",
                    &(crf + 12).to_string(),
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                Codec::Prores => vec![
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "3",
                    "-pix_fmt",
                    "yuv422p10le",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                Codec::Gif => vec![],
            };
            if *codec != Codec::Gif {
                args.extend(vc);
                args.extend(
                    [
                        "-colorspace",
                        "bt709",
                        "-color_primaries",
                        "bt709",
                        "-color_trc",
                        "bt709",
                    ]
                    .map(String::from),
                );
                let ac: Vec<&str> = match codec {
                    Codec::Prores => vec!["-c:a", "pcm_s16le"],
                    Codec::Vp9 => vec!["-c:a", "libopus", "-b:a", "160k"],
                    _ => vec![
                        "-c:a",
                        "aac",
                        "-b:a",
                        if *quality == Quality::High {
                            "320k"
                        } else {
                            "192k"
                        },
                    ],
                };
                args.extend(ac.into_iter().map(String::from));
                args.extend(["-ar".into(), "48000".into()]);
            }
        }
    }
    args.push(req.output.to_string_lossy().into());
    Ok(args)
}

/// Render to a file. Blocking; run on a worker thread.
pub fn render(p: &Project, req: &RenderRequest) -> MediaResult<RenderResult> {
    let started = std::time::Instant::now();
    let tmp = req.project_dir.join(".cinemind").join("tmp");
    std::fs::create_dir_all(&tmp)?;
    if let Some(parent) = req.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut g = G::default();
    let shot = plan(p, req, &mut g)?;
    let mut temps = Temps::default();
    ffmpeg::run(&build_args(p, req, &g, &shot, &tmp, &mut temps)?)?;
    Ok(RenderResult {
        output: req.output.clone(),
        duration: shot.d,
        width: shot.w,
        height: shot.h,
        seconds_taken: started.elapsed().as_secs_f64(),
    })
}

/// How many FFmpeg processes to run at once, and at most how many frames each
/// takes. Opening 36 seeked inputs in a few processes is much cheaper than 36
/// process starts; more than a few processes only adds memory.
pub(crate) fn workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1))
        .unwrap_or(1)
        .clamp(1, 3)
}
const BATCH: usize = 12;

/// Render several single-frame requests of one project to their `output`s, many
/// per FFmpeg process. Returns one result per request.
pub(crate) fn render_stills(p: &Project, reqs: &[RenderRequest]) -> Vec<MediaResult<()>> {
    if reqs.is_empty() {
        return vec![];
    }
    let size = reqs.len().div_ceil(workers()).clamp(4, BATCH);
    let batches: Vec<&[RenderRequest]> = reqs.chunks(size).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<std::sync::Mutex<Vec<MediaResult<()>>>> =
        batches.iter().map(|_| Default::default()).collect();
    std::thread::scope(|sc| {
        for _ in 0..workers().min(batches.len()) {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(b) = batches.get(i) else { return };
                let r = match b {
                    [one] => vec![render(p, one).map(|_| ())],
                    _ => match stills_batch(p, b) {
                        Ok(()) => b.iter().map(|_| Ok(())).collect(),
                        // One bad frame fails the process: find out which.
                        Err(_) => b.iter().map(|q| render(p, q).map(|_| ())).collect(),
                    },
                };
                *done[i].lock().unwrap() = r;
            });
        }
    });
    done.into_iter()
        .flat_map(|m| m.into_inner().unwrap())
        .collect()
}

fn stills_batch(p: &Project, reqs: &[RenderRequest]) -> MediaResult<()> {
    let tmp = reqs[0].project_dir.join(".cinemind").join("tmp");
    std::fs::create_dir_all(&tmp)?;
    let mut g = G::default();
    let mut outs = vec![];
    for r in reqs {
        let shot = plan(p, r, &mut g)?;
        outs.extend(["-map".into(), shot.video]);
        outs.extend(still_args(&r.output));
    }
    let mut temps = Temps::default();
    // The frames already run side by side; threads per decoder would only add
    // start-up cost and memory.
    for i in &mut g.inputs {
        i.splice(0..0, ["-threads".to_string(), "1".to_string()]);
    }
    let mut args = graph_args(&g, &tmp, &mut temps)?;
    args.extend(outs);
    ffmpeg::run(&args).map(|_| ())
}
