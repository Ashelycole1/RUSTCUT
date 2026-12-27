//! Timeline compiler: turns a [`Project`] (or a time range of it) into one
//! FFmpeg invocation with a filter graph. Frame-accurate, deterministic, and
//! range-aware so preview frames only decode the clips they need.

use crate::ass::AssBuilder;
use crate::encoder::{self, Encoder};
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
    /// Integrated loudness of the finished file, when the render measured it
    /// (exports with loudness normalisation do).
    pub lufs: Option<f64>,
}

/// Bump whenever a change to this crate alters the pixels or samples a render
/// produces: cached renders made by an older renderer are then never served.
pub const RENDERER_VERSION: u32 = 4;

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

/// A clip that is heard: role, track, clip, file.
type Sound<'a> = (String, &'a Track, &'a Clip, &'a Asset);
/// Graph labels to sum, by role.
type Buses = std::collections::BTreeMap<String, Vec<String>>;

/// Peaks stay under -1.5 dB.
const LIMIT: &str = "alimiter=limit=0.84:level=false";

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
    /// The file a clip's picture is read from, and whether it is the proxy.
    fn picture_file(&self, asset: &Asset) -> (PathBuf, bool) {
        asset
            .proxy
            .as_deref()
            .filter(|_| self.proxies && asset.kind == AssetKind::Video)
            .map(|q| resolve(self.dir, q))
            .filter(|q| q.is_file())
            .map(|q| (q, true))
            .unwrap_or_else(|| (resolve(self.dir, &asset.path), false))
    }

    /// Whether `c` hides everything below it during `[a, b)`: it fills the frame
    /// and no pixel of it is see-through. When in doubt, no.
    fn opaque(&self, c: &Clip, a: Rational, b: Rational) -> bool {
        let t = &c.transform;
        let still = t.x.abs() < 1e-4
            && t.y.abs() < 1e-4
            && t.rotation.abs() < 1e-3
            && (t.scale - 1.0).abs() < 1e-4
            && c.keyframes.iter().all(|k| match k.property.as_str() {
                // Zooming in still covers the frame; shrinking does not.
                "scale" => k.value >= 0.9999,
                other => other == "gain_db",
            });
        let solid = c.opacity >= 0.999
            && !c
                .effects
                .iter()
                .any(|e| matches!(e, Effect::ChromaKey { .. }))
            && (!c.fade_in.is_positive() || a >= c.start + c.fade_in)
            && (!c.fade_out.is_positive() || b <= c.end() - c.fade_out);
        if !(still && solid) {
            return false;
        }
        match &c.source {
            ClipSource::Text(_) => false,
            ClipSource::Color { color } => color.trim_start_matches('#').len() == 6,
            ClipSource::Media { asset_id, .. } => {
                let Some(asset) = self.p.assets.get(asset_id) else {
                    return false;
                };
                // Containers and formats that cannot carry an alpha channel in
                // practice. The proxy of a cut-out is a .mov.
                let (file, _) = self.picture_file(asset);
                let ext = file.extension().unwrap_or_default().to_string_lossy();
                let no_alpha = matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "mp4" | "m4v" | "jpg" | "jpeg"
                );
                let fills = match c.fit {
                    Fit::Fill | Fit::Stretch | Fit::BlurFill => true,
                    Fit::Fit => asset.width.zip(asset.height).is_some_and(|(sw, sh)| {
                        t.crop == [0.0; 4] && sw as u64 * self.h as u64 == sh as u64 * self.w as u64
                    }),
                };
                no_alpha && fills
            }
        }
    }

    /// The picture of a clip during `[a, b)`, cropped, treated, scaled and
    /// turned, but not placed yet. Also: whether it needs placing at all, or
    /// covers the frame as it is.
    fn picture(
        &self,
        g: &mut G,
        c: &Clip,
        a: Rational,
        b: Rational,
        opaque: bool,
    ) -> MediaResult<(String, bool)> {
        let pix = if opaque { "yuv420p" } else { "yuva420p" };
        let (w, h, fps) = (self.w, self.h, self.fps);
        let len = b - a;
        let lenf = len.as_f64();
        let offset = (a - c.start).as_f64(); // seconds into the clip (may be negative: lead handle)
        let mut pre = String::new();
        let mut hold: Option<String> = None;
        let src_label: String;
        let src_dims: Option<(u32, u32)>;
        match &c.source {
            ClipSource::Media { asset_id, .. } => {
                let asset = self
                    .p
                    .assets
                    .get(asset_id)
                    .ok_or_else(|| MediaError::Other(format!("missing asset {asset_id}")))?;
                let (path, _) = self.picture_file(asset);
                src_dims = asset.width.zip(asset.height);
                if asset.kind == AssetKind::Image {
                    let i = g.input(vec!["-i".into(), path.to_string_lossy().into()]);
                    src_label = format!("[{i}:v]");
                    pre.push_str("trim=end_frame=1,setpts=PTS-STARTPTS");
                    // Read, cropped and scaled once: the finished picture is
                    // what repeats, from the first step that changes over time.
                    hold = Some(format!(
                        "settb=AVTB,loop=loop=-1:size=1:start=0,setpts=N/({fps})/TB,trim=duration={:.6},fps={fps}",
                        lenf + 0.2
                    ));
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
                        "-an".into(),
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
                return Ok((format!("[{l}]"), false));
            }
        }
        let mut f: Vec<String> = vec![pre];
        if hold.is_none() {
            f.push(format!("fps={fps}"));
        }
        f.push(format!("format={pix}"));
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
                g.chain(format!("[{bg}][{fg}]overlay=x=(W-w)/2:y=(H-h)/2:format=auto,format={pix}[{fitted}]"));
            }
        }
        // Effects on the fitted picture.
        let mut cur = fitted;
        let clip_dur = c.duration.as_f64();
        if let Some(hold) = hold.take_if(|_| !c.effects.is_empty()) {
            let out = g.lbl("hold");
            g.chain(format!("[{cur}]{hold}[{out}]"));
            cur = out;
        }
        for e in &c.effects {
            if let Effect::Lut { path } = e {
                g.files.push(PathBuf::from(path));
            }
            if let Some(chain) = fx::video_chain(e, clip_dur, fps.as_f64(), w, h) {
                // Animation runs on the clip's clock, wherever the range starts.
                let mut chain =
                    chain.replace("in_time", &format!("(in_time+{:.6})", offset.max(0.0)));
                if matches!(e, Effect::Shake { .. }) {
                    chain = chain.replace("(t*", &format!("((t+{offset:.6})*"));
                }
                let out = g.lbl("e");
                if chain.contains("[lka]") {
                    let (a1, b1, c1) = (g.lbl("lk"), g.lbl("lk"), g.lbl("lk"));
                    let chain = chain
                        .replace("[lka]", &format!("[{a1}]"))
                        .replace("[lkb]", &format!("[{b1}]"))
                        .replace("[lkc]", &format!("[{c1}]"));
                    g.chain(format!("[{cur}]{chain},format={pix}[{out}]"));
                } else {
                    g.chain(format!("[{cur}]{chain},format={pix}[{out}]"));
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
        // A zoom of a picture that covers the frame stays inside it. Anything
        // else (a card, a word, a picture that shrinks) grows on the canvas.
        let grows = !scale_kf.is_empty()
            && (!full_frame || t.scale < 0.9999 || scale_kf.iter().any(|k| k.value < 0.9999));
        if grows {
            // Scaled last, below: a stream that changes size suits no other filter.
        } else if !scale_kf.is_empty() {
            // Animated scale ≥ 1 via smooth supersampled zoom, towards the focus
            // point (where Fill left it: the same fraction of the frame).
            let z = kf_expr(
                &scale_kf,
                &format!("(in_time+{:.6})", offset.max(0.0)),
                t.scale,
            );
            let ss = if self.draft { 1 } else { 2 };
            let flags = if self.draft { "bilinear" } else { "lanczos" };
            tf.extend(hold.take());
            tf.push(format!(
                "scale={}:{}:flags={flags},zoompan=z='max(1,{z})':x='(iw-iw/zoom)*{fx_:.4}':y='(ih-ih/zoom)*{fy_:.4}':d=1:s={w}x{h}:fps={fps}",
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
            if !rot_kf.is_empty() {
                tf.extend(hold.take());
            }
            // Clear glass around it: with no fill at all, a turning picture
            // leaves traces of where it was a moment ago.
            tf.push(format!(
                "format=yuva420p,rotate=a='({a})*PI/180':ow='hypot(iw,ih)':oh=ow:c=black@0"
            ));
        }
        if c.opacity < 0.999 {
            tf.push(format!(
                "format=yuva420p,colorchannelmixer=aa={:.4}",
                c.opacity
            ));
        }
        tf.extend(hold.take());
        if !opaque {
            tf.extend(self.fades(c, offset));
        }
        if grows {
            let z = kf_expr(&scale_kf, &tvar, t.scale);
            tf.push(format!(
                "format=yuva420p,scale=w='max(2,iw*({z}))':h='max(2,ih*({z}))':eval=frame:flags=bicubic"
            ));
        }
        if !tf.is_empty() {
            let out = g.lbl("tf");
            g.chain(format!("[{cur}]{}[{out}]", tf.join(",")));
            cur = out;
        }
        let needs_canvas = !full_frame
            || grows
            || (t.scale - 1.0).abs() > 1e-4
            || t.rotation.abs() > 1e-3
            || !rot_kf.is_empty()
            || t.x.abs() > 1e-4
            || t.y.abs() > 1e-4
            || !kf("x").is_empty()
            || !kf("y").is_empty();
        Ok((format!("[{cur}]"), needs_canvas))
    }

    /// Where a clip's picture sits, for `overlay`: `var` is the time on the
    /// clip's own clock.
    fn place(&self, c: &Clip, var: &str) -> String {
        let at = |prop: &str, rest: f64| {
            let ks: Vec<&Keyframe> = c.keyframes.iter().filter(|k| k.property == prop).collect();
            kf_expr(&ks, var, rest)
        };
        let (xe, ye) = (at("x", c.transform.x), at("y", c.transform.y));
        format!("overlay=x='(W-w)/2+({xe})*W':y='(H-h)/2+({ye})*H':eval=frame:format=auto:eof_action=pass")
    }

    /// Build one clip segment covering timeline `[a, b)` as a W×H stream: with
    /// an alpha channel, or without when the clip is known to be opaque.
    fn clip_stream(
        &self,
        g: &mut G,
        c: &Clip,
        a: Rational,
        b: Rational,
        opaque: bool,
    ) -> MediaResult<String> {
        let (cur, needs_canvas) = self.picture(g, c, a, b, opaque)?;
        let pix = if opaque { "yuv420p" } else { "yuva420p" };
        let (w, h, fps) = (self.w, self.h, self.fps);
        let lenf = (b - a).as_f64();
        let out = g.lbl("clip");
        if needs_canvas {
            let cv = g.lbl("cv");
            g.chain(format!(
                "color=c=black@0.0:s={w}x{h}:r={fps}:d={lenf:.6},format=yuva420p[{cv}]"
            ));
            let on = self.place(c, &format!("(t+{:.6})", (a - c.start).as_f64()));
            g.chain(format!(
                "[{cv}]{cur}{on},format=yuva420p,tpad=stop_mode=clone:stop_duration={lenf:.6},trim=duration={lenf:.6},setpts=PTS-STARTPTS,settb=AVTB,setsar=1[{out}]"
            ));
        } else {
            g.chain(format!("{cur}format={pix},tpad=stop_mode=clone:stop_duration={lenf:.6},trim=duration={lenf:.6},setpts=PTS-STARTPTS,settb=AVTB,setsar=1[{out}]"));
        }
        Ok(format!("[{out}]"))
    }

    /// Lay the clips of one track straight on `under`, each for as long as it
    /// lasts. A card then costs its own size while it shows and nothing before
    /// or after, not a see-through full frame all the way.
    fn lay(&self, g: &mut G, mut under: String, segs: &[Seg], r0: Rational) -> MediaResult<String> {
        for s in segs {
            let Some(c) = s.clip else { continue };
            let (cur, _) = self.picture(g, c, s.a, s.b, false)?;
            let (from, len) = ((s.a - r0).as_f64(), (s.b - s.a).as_f64());
            // A little early, so rounding never makes a picture a frame late.
            // It is held a frame longer than it shows, or the last one goes missing.
            let half = 0.5 / self.fps.as_f64();
            let hold = len + 2.0 * half;
            let (pic, out) = (g.lbl("pic"), g.lbl("comp"));
            g.chain(format!(
                "{cur}format=yuva420p,tpad=stop_mode=clone:stop_duration={hold:.6},trim=duration={hold:.6},setpts=PTS-STARTPTS,settb=AVTB,setpts=PTS+{:.6}/TB[{pic}]",
                (from - half / 2.0).max(0.0)
            ));
            let on = self.place(c, &format!("(t+{:.6})", (r0 - c.start).as_f64()));
            // It ends between that held frame and the next one below. FFmpeg 6
            // asks this of the newest frame read from either side, so an earlier
            // end would hide the last frame that should show.
            g.chain(format!(
                "{under}[{pic}]{on}:enable='between(t,{:.6},{:.6})'[{out}]",
                from - half,
                from + len - half / 4.0
            ));
            under = format!("[{out}]");
        }
        Ok(under)
    }

    /// Fades of a clip whose stream starts `offset` seconds into it. A range can
    /// start in the middle of a fade: the fade runs on the clip's own clock, so
    /// it is as far along as it would be in a render of the whole timeline.
    fn fades(&self, c: &Clip, offset: f64) -> Vec<String> {
        let (fi, fo) = (c.fade_in.as_f64(), c.fade_out.as_f64());
        let dur = c.duration.as_f64();
        let shift = offset > 0.0 && ((fi > 0.0 && offset < fi) || (fo > 0.0 && offset > dur - fo));
        let clock = if shift { 0.0 } else { offset };
        let mut v = vec![];
        if fi > 0.0 && clock <= 0.0 {
            v.push(format!(
                "fade=t=in:st={:.6}:d={fi:.6}:alpha=1",
                (-clock).max(0.0)
            ));
        }
        if fo > 0.0 {
            let st = (dur - fo - clock).max(0.0);
            v.push(format!("fade=t=out:st={st:.6}:d={fo:.6}:alpha=1"));
        }
        if shift {
            v.insert(0, format!("setpts='round(PTS+{offset:.6}/TB)'"));
            v.push(format!("setpts='round(PTS-{offset:.6}/TB)'"));
        }
        v
    }

    /// An empty stretch: see-through, or the background when nothing is below.
    fn gap(&self, g: &mut G, len: Rational, flat: bool) -> String {
        let l = g.lbl("gap");
        let (color, pix) = if flat {
            (hex_color(&self.p.settings.background), "yuv420p")
        } else {
            ("black@0.0".into(), "yuva420p")
        };
        g.chain(format!(
            "color=c={color}:s={}x{}:r={}:d={:.6},format={pix},settb=AVTB,setsar=1[{l}]",
            self.w,
            self.h,
            self.fps,
            len.as_f64()
        ));
        format!("[{l}]")
    }

    /// What one visual track shows during `[r0, r1)`, in order, and the time its
    /// first segment starts. None if the track is empty there.
    fn segments<'t>(
        &self,
        track: &'t Track,
        r0: Rational,
        r1: Rational,
    ) -> Option<(Vec<Seg<'t>>, Rational)> {
        let clips: Vec<&Clip> = track
            .clips
            .iter()
            .filter(|c| !matches!(c.source, ClipSource::Text(_)))
            .collect();
        if clips.is_empty() {
            return None;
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
            return None;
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
        Some((segs, t0))
    }

    fn seg_opaque(&self, s: &Seg) -> bool {
        s.clip.is_some_and(|c| self.opaque(c, s.a, s.b))
    }

    /// Whether these segments can be laid on the background one by one: a
    /// transition blends two pictures before either meets the background, so
    /// both have to be opaque for the order not to matter.
    fn flattens(&self, segs: &[Seg]) -> bool {
        segs.windows(2)
            .all(|w| w[1].trans.is_none() || (self.seg_opaque(&w[0]) && self.seg_opaque(&w[1])))
    }

    /// One visual track as a W×H stream covering `[r0, r1)`. `flat` means nothing
    /// shows from below: the result is laid on the background and has no alpha,
    /// which costs about a third of carrying transparency through the graph.
    fn track_stream(
        &self,
        g: &mut G,
        (segs, t0): (Vec<Seg>, Rational),
        r0: Rational,
        r1: Rational,
        flat: bool,
    ) -> MediaResult<String> {
        // Build streams, grouping concat runs split at transitions.
        let mut runs: Vec<Run> = vec![];
        for s in &segs {
            let label = match s.clip {
                Some(c) if flat && self.opaque(c, s.a, s.b) => {
                    self.clip_stream(g, c, s.a, s.b, true)?
                }
                Some(c) => {
                    let top = self.clip_stream(g, c, s.a, s.b, false)?;
                    if flat {
                        let under = self.gap(g, s.b - s.a, true);
                        let l = g.lbl("on");
                        g.chain(format!(
                            "{under}{top}overlay=format=auto:eof_action=pass,format=yuv420p,settb=AVTB,setsar=1[{l}]"
                        ));
                        format!("[{l}]")
                    } else {
                        top
                    }
                }
                None => self.gap(g, s.b - s.a, flat),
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
        Ok(format!("[{out}]"))
    }

    /// Every clip that is heard during `[r0, r1)`, with the role its track plays.
    fn sounds(&self, r0: Rational, r1: Rational) -> Vec<Sound<'_>> {
        let mut v = vec![];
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
                if asset.has_audio && asset.kind != AssetKind::Image {
                    v.push((role.clone(), track, c, asset));
                }
            }
        }
        v
    }

    /// Mixed stereo audio for `[r0, r1)`.
    fn audio(&self, g: &mut G, r0: Rational, r1: Rational, loudnorm: bool) -> MediaResult<String> {
        let mut buses = Buses::new();
        for s in self.sounds(r0, r1) {
            let l = self.sound(g, &s, r0, r1);
            buses.entry(s.0).or_default().push(l);
        }
        Ok(self.master(g, buses, (r1 - r0).as_f64(), loudnorm))
    }

    /// One clip's sound, treated and placed at its time in `[r0, r1)`.
    fn sound(&self, g: &mut G, (_, track, c, asset): &Sound, r0: Rational, r1: Rational) -> String {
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
            "-vn".into(),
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
        // They run on the clip's own clock, so a range that starts in the
        // middle of a fade carries on from there.
        let dur = c.duration.as_f64();
        let fi = c.fade_in.as_f64().max(0.008);
        let fo = c.fade_out.as_f64().max(0.008).min(dur);
        f.push(format!("apad,atrim=0:{len:.6}"));
        let (fade_in, fade_out) = (off < fi, off + len > dur - fo);
        if fade_in || fade_out {
            f.push(format!("asetpts=PTS+{off:.6}/TB"));
            if fade_in {
                f.push(format!("afade=t=in:st=0:d={fi:.6}"));
            }
            if fade_out {
                f.push(format!("afade=t=out:st={:.6}:d={fo:.6}", dur - fo));
            }
            f.push("asetpts=PTS-STARTPTS".into());
        }
        let delay = ((a - r0).as_f64() * 1000.0).round() as i64;
        if delay > 0 {
            f.push(delayed(delay));
        }
        let l = g.lbl("a");
        g.chain(format!("{}[{l}]", f.join(",")));
        format!("[{l}]")
    }

    /// Mix the buses: sum each role, duck music under dialogue, normalise.
    fn master(&self, g: &mut G, buses: Buses, d: f64, loudnorm: bool) -> String {
        if buses.is_empty() {
            let l = g.lbl("silence");
            g.chain(format!("anullsrc=r=48000:cl=stereo,atrim=0:{d:.6}[{l}]"));
            return format!("[{l}]");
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
                "[{l}]loudnorm=I={:.1}:TP=-1.5:LRA=11,aresample=48000,{LIMIT}[{m}]",
                self.p.settings.loudness_target
            ));
            return format!("[{m}]");
        }
        format!("[{l}]")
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
    plan_with(p, req, g, true, true)
}

/// `fast` allows the shortcuts for opaque pictures; without it every layer is
/// composited in full. Both give the same picture, which the tests hold to.
/// `sound` asks for the mix too, if this kind of output has one.
fn plan_with(
    p: &Project,
    req: &RenderRequest,
    g: &mut G,
    fast: bool,
    sound: bool,
) -> MediaResult<Shot> {
    let (r0, r1) = span(p, req)?;
    let ctx = context(p, req);
    let has_sound = !matches!(
        req.kind,
        Output::Frame
            | Output::Video {
                codec: Codec::Gif,
                ..
            }
    );
    Ok(Shot {
        video: picture(&ctx, req, g, r0, r1, fast)?,
        audio: if has_sound && sound {
            Some(ctx.audio(g, r0, r1, req.loudnorm)?)
        } else {
            None
        },
        d: (r1 - r0).as_f64(),
        w: ctx.w,
        h: ctx.h,
    })
}

/// The stretch of timeline a request covers.
fn span(p: &Project, req: &RenderRequest) -> MediaResult<(Rational, Rational)> {
    let (r0, r1) = req.range.unwrap_or((Rational::ZERO, p.duration()));
    let r1 = if matches!(req.kind, Output::Frame) {
        r0 + Rational::from_frames(1, p.settings.fps)
    } else {
        r1
    };
    if r1 <= r0 {
        return Err(MediaError::Other("nothing to render: the timeline is empty or the range has zero length. Add clips with timeline.add_clip first.".into()));
    }
    Ok((r0, r1))
}

fn context<'a>(p: &'a Project, req: &'a RenderRequest) -> Ctx<'a> {
    let scale = req.scale.clamp(0.05, 1.0);
    let w = even(p.settings.width as f64 * scale);
    let h = even(p.settings.height as f64 * scale);
    Ctx {
        p,
        dir: &req.project_dir,
        w,
        h,
        fps: p.settings.fps,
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
    }
}

/// The composite picture for `[r0, r1)`, titles and captions included.
fn picture(
    ctx: &Ctx,
    req: &RenderRequest,
    g: &mut G,
    r0: Rational,
    r1: Rational,
    fast: bool,
) -> MediaResult<String> {
    let (p, w, h, fps) = (ctx.p, ctx.w, ctx.h, ctx.fps);
    let d = (r1 - r0).as_f64();
    let mut layers: Vec<_> = p
        .tracks
        .iter()
        .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Overlay) && !t.hidden)
        .filter_map(|t| ctx.segments(t, r0, r1))
        .collect();
    let mut flat = false;
    if fast {
        // Whatever lies under a track of opaque, gapless shots is never seen.
        if let Some(i) = layers
            .iter()
            .rposition(|(s, _)| s.iter().all(|s| ctx.seg_opaque(s)))
        {
            layers.drain(..i);
        }
        flat = layers.first().is_some_and(|(s, _)| ctx.flattens(s));
    }
    let mut layers = layers.into_iter();
    let mut cur = if flat {
        let first = layers.next().expect("flat means there is a layer");
        ctx.track_stream(g, first, r0, r1, true)?
    } else {
        let base = g.lbl("base");
        g.chain(format!(
            "color=c={}:s={w}x{h}:r={fps}:d={d:.6},format=yuva420p,settb=AVTB[{base}]",
            hex_color(&p.settings.background)
        ));
        format!("[{base}]")
    };
    for layer in layers {
        if fast && layer.0.iter().all(|s| s.trans.is_none()) {
            cur = ctx.lay(g, cur, &layer.0, r0)?;
            continue;
        }
        let s = ctx.track_stream(g, layer, r0, r1, false)?;
        let l = g.lbl("comp");
        // The track covers the whole range, but rounding where clips join can
        // end it just before the last frame: hold its last picture a frame longer.
        let held = g.lbl("held");
        g.chain(format!(
            "{s}tpad=stop_mode=clone:stop_duration={:.6}[{held}]",
            1.0 / ctx.fps.as_f64()
        ));
        g.chain(format!(
            "{cur}[{held}]overlay=format=auto:eof_action=pass:shortest=0[{l}]"
        ));
        cur = format!("[{l}]");
    }
    let vout = g.lbl("vout");
    // Photos are full range and video is not: one range for the whole file, or
    // players show a jump in brightness where they meet.
    let mut tail = format!("{cur}scale=out_range=limited,format=yuv420p");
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
    Ok(format!("[{vout}]"))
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
    add(&format!("rustcut renderer {RENDERER_VERSION}"));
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
    // One picture cannot use more than one encoder thread; starting them costs.
    let mut a: Vec<String> = ["-frames:v", "1", "-update", "1", "-threads", "1"]
        .map(String::from)
        .into();
    let ext = out.extension().unwrap_or_default().to_string_lossy();
    if matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg") {
        a.extend(["-q:v".into(), "3".into()]);
    }
    a.push(out.to_string_lossy().into());
    a
}

/// Encoder options for the picture. Drafts use `draft`, everything else the
/// software encoder of its codec.
fn video_args(codec: Codec, quality: Quality, draft: Encoder) -> Vec<String> {
    let (preset, crf) = match quality {
        // x264's medium is its own default and visually transparent at CRF 17;
        // slower presets cost ~2x for gains no viewer sees.
        // Draft is for previews: ultrafast encodes ~5x faster than veryfast.
        Quality::Draft => ("ultrafast", 26),
        Quality::Standard => ("fast", 19),
        Quality::High => ("medium", 17),
    };
    let text = match codec {
        Codec::H264 if quality == Quality::Draft => draft.draft_args().join(" "),
        Codec::H264 => {
            format!("-c:v libx264 -preset {preset} -crf {crf} -pix_fmt yuv420p -profile:v high")
        }
        Codec::H265 => format!(
            "-c:v libx265 -preset {preset} -crf {} -pix_fmt yuv420p -tag:v hvc1",
            crf + 3
        ),
        Codec::Av1 => format!(
            "-c:v libsvtav1 -preset 8 -crf {} -pix_fmt yuv420p",
            crf + 10
        ),
        Codec::Vp9 => format!(
            "-c:v libvpx-vp9 -b:v 0 -crf {} -row-mt 1 -pix_fmt yuv420p",
            crf + 12
        ),
        Codec::Prores => "-c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le".into(),
        Codec::Gif => return vec![],
    };
    text.split(' ')
        .chain("-colorspace bt709 -color_primaries bt709 -color_trc bt709".split(' '))
        .map(String::from)
        .collect()
}

/// Encoder options for the sound.
fn audio_args(codec: Codec, quality: Quality) -> Vec<String> {
    let text = match codec {
        Codec::Gif => return vec![],
        Codec::Prores => "-c:a pcm_s16le",
        Codec::Vp9 => "-c:a libopus -b:a 160k",
        _ if quality == Quality::High => "-c:a aac -b:a 320k",
        _ => "-c:a aac -b:a 192k",
    };
    text.split(' ')
        .chain(["-ar", "48000"])
        .map(String::from)
        .collect()
}

/// Options of the finished file: MP4 starts playing before it is all there.
fn container_args(codec: Codec) -> Vec<String> {
    match codec {
        Codec::H264 | Codec::H265 | Codec::Av1 => {
            ["-movflags", "+faststart"].map(String::from).into()
        }
        _ => vec![],
    }
}

/// The full FFmpeg argument list for a request made in one process.
fn build_args(
    p: &Project,
    req: &RenderRequest,
    g: &G,
    shot: &Shot,
    draft: Encoder,
    tmp: &Path,
    temps: &mut Temps,
) -> MediaResult<Vec<String>> {
    let mut args = graph_args(g, tmp, temps)?;
    for l in std::iter::once(&shot.video).chain(&shot.audio) {
        args.extend(["-map".into(), l.clone()]);
    }
    let Output::Video { codec, quality } = req.kind else {
        args.extend(still_args(&req.output));
        return Ok(args);
    };
    args.extend([
        "-r".into(),
        p.settings.fps.to_string(),
        "-t".into(),
        format!("{:.6}", shot.d),
    ]);
    args.extend(video_args(codec, quality, draft));
    if shot.audio.is_some() {
        args.extend(audio_args(codec, quality));
        args.extend(container_args(codec));
    }
    args.push(req.output.to_string_lossy().into());
    Ok(args)
}

/// Render to a file. Blocking; run on a worker thread.
pub fn render(p: &Project, req: &RenderRequest) -> MediaResult<RenderResult> {
    let started = std::time::Instant::now();
    let tmp = cm_core::home::work_dir(&req.project_dir).join("tmp");
    std::fs::create_dir_all(&tmp)?;
    if let Some(parent) = req.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let lufs = match &req.kind {
        Output::Video { codec, quality } if *codec != Codec::Gif => {
            let pieces = pieces(p, req)?;
            // A normalised export measures its sound before writing the file, so
            // the level can be corrected on the way instead of in a second pass.
            let measured = req.loudnorm && *quality != Quality::Draft;
            let (r0, r1) = span(p, req)?;
            let crowded = context(p, req).sounds(r0, r1).len() > SOUNDS_PER_PROCESS;
            let draft = |e| {
                if pieces.len() > 1 || measured || crowded {
                    render_apart(p, req, &pieces, e, &tmp)
                } else {
                    render_whole(p, req, e, &tmp).map(|()| None)
                }
            };
            if *quality == Quality::Draft && *codec == Codec::H264 {
                encoder::with_draft_encoder(draft)?
            } else {
                draft(Encoder::X264)?
            }
        }
        _ => {
            render_whole(p, req, Encoder::X264, &tmp)?;
            None
        }
    };
    let (r0, r1) = span(p, req)?;
    let ctx = context(p, req);
    Ok(RenderResult {
        output: req.output.clone(),
        duration: (r1 - r0).as_f64(),
        width: ctx.w,
        height: ctx.h,
        seconds_taken: started.elapsed().as_secs_f64(),
        lufs,
    })
}

/// The whole request in one FFmpeg process.
fn render_whole(p: &Project, req: &RenderRequest, e: Encoder, tmp: &Path) -> MediaResult<()> {
    let mut g = G::default();
    let shot = plan(p, req, &mut g)?;
    let mut temps = Temps::default();
    ffmpeg::run(&build_args(p, req, &g, &shot, e, tmp, &mut temps)?).map(|_| ())
}

/// Clips one FFmpeg process may open. Every input costs a decoder and its frame
/// buffers for the whole run (measured: 1.2 GB for 30 clips of 1080p), and
/// Windows limits a command line to 32 000 characters.
const SHOTS_PER_PROCESS: usize = 16;
const SOUNDS_PER_PROCESS: usize = 80;

/// Where to cut a request into pieces rendered separately, as `[start, end)`
/// ranges of whole frames. Short ones stay whole: a second process and joining
/// the pieces cost more than they save.
fn pieces(p: &Project, req: &RenderRequest) -> MediaResult<Vec<(Rational, Rational)>> {
    let (r0, r1) = span(p, req)?;
    let (d, fps) = ((r1 - r0).as_f64(), p.settings.fps);
    let shown = |t: &&Track| matches!(t.kind, TrackKind::Video | TrackKind::Overlay) && !t.hidden;
    let shots = p
        .tracks
        .iter()
        .filter(shown)
        .flat_map(|t| &t.clips)
        .filter(|c| c.asset_id().is_some() && c.start < r1 && c.end() > r0)
        .count();
    let by_shots = if shots > SHOTS_PER_PROCESS * 3 / 2 {
        shots.div_ceil(SHOTS_PER_PROCESS)
    } else {
        1
    };
    // Measured on 60 s of cuts: two halves side by side take 0.75x the time of
    // one process, three pieces 0.97x. Slower encoders already fill the machine.
    let draft = context(p, req).draft;
    let by_time = if draft && d >= 20.0 { 2 } else { 1 };
    let n = by_shots.max(by_time).min((d / 2.0) as usize).max(1);
    // A hard cut near the ideal place is where a join can show least.
    let cuts: Vec<Rational> = p
        .tracks
        .iter()
        .find(shown)
        .map(|t| {
            t.clips
                .iter()
                .filter(|c| c.transition_in.is_none())
                .map(|c| c.start)
                .collect()
        })
        .unwrap_or_default();
    let mut v = vec![];
    let mut at = r0;
    for i in 1..n {
        let ideal = d * i as f64 / n as f64;
        let from = |c: &Rational| ((*c - r0).as_f64() - ideal).abs();
        let place = cuts
            .iter()
            .filter(|c| from(c) < d / (4 * n) as f64)
            .min_by(|a, b| from(a).total_cmp(&from(b)))
            .map(|c| *c - r0)
            .unwrap_or(Rational::from_secs_f64(ideal));
        let next = r0 + place.snap_to_frame(fps);
        if next > at {
            v.push((at, next));
            at = next;
        }
    }
    v.push((at, r1));
    Ok(v)
}

/// Silence in front of a sound. FFmpeg's delay filter doesn't time-stamp the
/// silence it adds, and a later trim then drops it, which pulls the sound ahead
/// of the picture; counting samples stamps it again.
fn delayed(ms: i64) -> String {
    format!("adelay={ms}:all=1,asetpts=N/SR/TB")
}

/// A folder for the parts of one render, deleted with everything in it.
struct Workdir(PathBuf);

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Make the picture in pieces, two at a time, with the sound beside them, then
/// join them without encoding the picture again. Returns the loudness if
/// the request asks for normalisation.
fn render_apart(
    p: &Project,
    req: &RenderRequest,
    pieces: &[(Rational, Rational)],
    e: Encoder,
    tmp: &Path,
) -> MediaResult<Option<f64>> {
    let Output::Video { codec, quality } = req.kind else {
        return Err(MediaError::Other("only video is rendered in pieces".into()));
    };
    let dir = Workdir(temp_file(tmp, "render", "d"));
    std::fs::create_dir_all(&dir.0)?;
    let ext = codec.extension();
    let sound = dir.0.join("sound.mka");
    let list: Vec<(usize, (Rational, Rational))> = pieces.iter().copied().enumerate().collect();
    let (heard, seen) = std::thread::scope(|sc| {
        let heard = sc.spawn(|| render_sound(p, req, &dir.0, &sound));
        let seen = crate::in_parallel_at_most(2, &list, |(i, range)| {
            let req = RenderRequest {
                range: Some(*range),
                output: dir.0.join(format!("{i}.{ext}")),
                ..req.clone()
            };
            let mut g = G::default();
            let shot = plan_with(p, &req, &mut g, true, false)?;
            let mut temps = Temps::default();
            ffmpeg::run(&build_args(p, &req, &g, &shot, e, &dir.0, &mut temps)?)
        });
        let heard = heard
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e));
        (heard, seen)
    });
    for s in seen {
        s?;
    }
    let mut lufs = heard?;

    let mut args: Vec<String> = vec!["-y".into()];
    if pieces.len() > 1 {
        let text: String = pieces
            .iter()
            .enumerate()
            .map(|(i, (a, b))| format!("file '{i}.{ext}'\nduration {:.6}\n", (*b - *a).as_f64()))
            .collect();
        let f = dir.0.join("pieces.txt");
        std::fs::write(&f, text)?;
        args.extend(["-f".into(), "concat".into()]);
        args.extend(["-i".into(), f.to_string_lossy().into()]);
    } else {
        let f = dir.0.join(format!("0.{ext}"));
        args.extend(["-i".into(), f.to_string_lossy().into()]);
    }
    args.extend(["-i".into(), sound.to_string_lossy().into()]);
    args.extend(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy"].map(String::from));
    // One gain for the whole file: the balance someone set between a hook, the
    // talking and the effects stays as it was. The limiter takes a little off
    // loud peaks, so hear what it leaves and make up for that.
    let target = p.settings.loudness_target;
    let mut off = lufs
        .filter(|l| *l > -60.0)
        .map(|l| target - l)
        .filter(|off| off.abs() > 0.1);
    if let Some(gain) = off.as_mut().filter(|g| **g > 1.0) {
        let mut a = vec!["-i".to_string(), sound.to_string_lossy().into()];
        a.extend([
            "-af".into(),
            format!("volume={gain:.2}dB,{LIMIT},{}", crate::METER),
        ]);
        a.extend(["-f", "null", "-"].map(String::from));
        if let Some(left) = crate::integrated_loudness(&ffmpeg::run(&a)?) {
            *gain += (target - left).clamp(-1.0, 4.0);
        }
    }
    if let Some(off) = off {
        args.extend([
            "-af".into(),
            format!("volume={off:.2}dB,{LIMIT},{}", crate::METER),
        ]);
    }
    if codec == Codec::H265 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }
    args.extend(audio_args(codec, quality));
    args.extend(container_args(codec));
    args.push(req.output.to_string_lossy().into());
    let log = ffmpeg::run(&args)?;
    if off.is_some() {
        lufs = crate::integrated_loudness(&log).or(lufs);
    }
    Ok(lufs)
}

/// The mix for a request as uncompressed audio, and its loudness if the request
/// asks for normalisation. Crowded timelines are mixed in groups first: buses
/// are plain sums, so summing the sums gives the same samples.
fn render_sound(
    p: &Project,
    req: &RenderRequest,
    dir: &Path,
    out: &Path,
) -> MediaResult<Option<f64>> {
    const PCM: [&str; 4] = ["-c:a", "pcm_f32le", "-ar", "48000"];
    let (r0, r1) = span(p, req)?;
    let ctx = context(p, req);
    let d = (r1 - r0).as_f64();
    let sounds = ctx.sounds(r0, r1);
    let mut g = G::default();
    let mut temps = Temps::default();
    let mix = if sounds.len() <= SOUNDS_PER_PROCESS {
        ctx.audio(&mut g, r0, r1, false)?
    } else {
        let mut buses = Buses::new();
        for (n, group) in sounds.chunks(SOUNDS_PER_PROCESS).enumerate() {
            let first = group.iter().map(|s| s.2.start).min().unwrap_or(r0).max(r0);
            let b = group.iter().map(|s| s.2.end()).max().unwrap_or(r1).min(r1);
            // Whole milliseconds, which is what the delay filter counts in.
            let ms = ((first - r0) * Rational::from_secs(1000)).floor_i64();
            let a = r0 + Rational::new(ms, 1000);
            let mut part = G::default();
            let mut sums = Buses::new();
            for s in group {
                let l = ctx.sound(&mut part, s, a, b);
                sums.entry(s.0.clone()).or_default().push(l);
            }
            let mut outs = vec![];
            for (i, (role, ins)) in sums.into_iter().enumerate() {
                let l = part.lbl("sum");
                part.chain(format!(
                    "{}amix=inputs={}:normalize=0:duration=longest[{l}]",
                    ins.join(""),
                    ins.len()
                ));
                let f = dir.join(format!("bus-{n}-{i}.mka"));
                outs.extend(["-map".into(), format!("[{l}]")]);
                outs.extend(PCM.map(String::from));
                outs.push(f.to_string_lossy().into_owned());
                let input = g.input(vec!["-i".into(), f.to_string_lossy().into()]);
                let l = g.lbl("bus");
                g.chain(format!("[{input}:a]{}[{l}]", delayed(ms)));
                buses.entry(role).or_default().push(format!("[{l}]"));
            }
            let mut args = graph_args(&part, dir, &mut temps)?;
            args.extend(outs);
            ffmpeg::run(&args)?;
        }
        ctx.master(&mut g, buses, d, false)
    };
    let mix = if req.loudnorm {
        let l = g.lbl("metered");
        g.chain(format!("{mix}{}[{l}]", crate::METER));
        format!("[{l}]")
    } else {
        mix
    };
    let mut args = graph_args(&g, dir, &mut temps)?;
    args.extend(["-map".into(), mix, "-t".into(), format!("{d:.6}")]);
    args.extend(PCM.map(String::from));
    args.push(out.to_string_lossy().into());
    let log = ffmpeg::run(&args)?;
    Ok(if req.loudnorm {
        crate::integrated_loudness(&log)
    } else {
        None
    })
}

/// Render several single-frame requests of one project to their `output`s.
/// Returns one result per request.
///
/// Measured on 36 cells (2 cores, 4 threads): one process each took 2.2 s with
/// three at a time; three processes of 12 seeked inputs take 1.0 s, because
/// starting FFmpeg costs more than the frame; a single process of 36 takes
/// longer again.
pub(crate) fn render_stills(p: &Project, reqs: &[RenderRequest]) -> Vec<MediaResult<()>> {
    let size = reqs.len().div_ceil(crate::workers()).clamp(4, 12);
    let batches: Vec<&[RenderRequest]> = reqs.chunks(size).collect();
    let done = crate::in_parallel(&batches, |b| {
        let one = |q| render(p, q).map(|_| ());
        match b {
            [q] => vec![one(q)],
            _ => match stills_batch(p, b) {
                Ok(()) => b.iter().map(|_| Ok(())).collect(),
                // One bad frame fails the process: find out which.
                Err(_) => b.iter().map(one).collect(),
            },
        }
    });
    done.into_iter().flatten().collect()
}

fn stills_batch(p: &Project, reqs: &[RenderRequest]) -> MediaResult<()> {
    let tmp = cm_core::home::work_dir(&reqs[0].project_dir).join("tmp");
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
    let mut args: Vec<String> = ["-filter_complex_threads", "1", "-filter_threads", "1"]
        .map(String::from)
        .into();
    args.extend(graph_args(&g, &tmp, &mut temps)?);
    args.extend(outs);
    ffmpeg::run(&args).map(|_| ())
}

#[cfg(test)]
mod fast_path_tests {
    use super::*;

    fn r(s: f64) -> Rational {
        Rational::from_secs_f64(s)
    }

    /// Raw frames of `[a, b)`, through the shortcuts or through the full composite.
    fn pixels(p: &Project, dir: &Path, a: f64, b: f64, fast: bool) -> Vec<u8> {
        let req = RenderRequest {
            range: Some((r(a), r(b))),
            output: PathBuf::new(),
            kind: Output::Video {
                codec: Codec::Gif, // no sound in the graph
                quality: Quality::Draft,
            },
            scale: 1.0,
            loudnorm: false,
            project_dir: dir.into(),
            fonts_dir: None,
        };
        let req = RenderRequest {
            kind: if a == b { Output::Frame } else { req.kind },
            ..req
        };
        let mut g = G::default();
        let shot = plan_with(p, &req, &mut g, fast, false).unwrap();
        // Compare what comes before the palette, not the dithered GIF.
        for c in &mut g.chains {
            if let Some(i) = c.find(",fps=15,split") {
                let out = c.rfind('[').unwrap();
                *c = format!("{}{}", &c[..i], &c[out..]);
            }
        }
        let mut temps = Temps::default();
        let mut args = graph_args(&g, dir, &mut temps).unwrap();
        args.extend(["-map".into(), shot.video]);
        if a == b {
            args.extend(["-frames:v".into(), "1".into()]);
        }
        args.extend(["-pix_fmt", "yuv420p", "-f", "rawvideo", "-"].map(String::from));
        ffmpeg::run_stdout(&args).unwrap()
    }

    struct Rig {
        dir: tempfile::TempDir,
        p: Project,
    }

    fn rig() -> Option<Rig> {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let mut p = Project::new("fast", Settings::preset(Aspect::Landscape));
        p.settings.width = 320;
        p.settings.height = 180;
        p.settings.background = "#206040".into();
        for (id, pat, w, h) in [
            ("a", "testsrc", 640, 360),
            ("b", "gradient", 640, 360),
            ("tall", "testsrc", 180, 320),
        ] {
            let f = dir.path().join(format!("{id}.mp4"));
            crate::generate_test_clip(&f, 4.0, w, h, pat, 440).unwrap();
            let mut a = crate::probe(&f).unwrap();
            a.id = id.into();
            p.assets.insert(id.into(), a);
        }
        Some(Rig { dir, p })
    }

    impl Rig {
        fn with(&self, f: impl FnOnce(&mut Project)) -> Project {
            let mut p = self.p.clone();
            f(&mut p);
            p
        }
        /// Both paths give the same frames, and the shortcut really was taken.
        fn same(&self, what: &str, p: &Project, a: f64, b: f64) {
            let (x, y) = (
                pixels(p, self.dir.path(), a, b, true),
                pixels(p, self.dir.path(), a, b, false),
            );
            assert_eq!(x.len(), y.len(), "{what}: frame count");
            assert!(!x.is_empty(), "{what}");
            let sum: u64 = x.iter().zip(&y).map(|(a, b)| a.abs_diff(*b) as u64).sum();
            let mean = sum as f64 / x.len() as f64;
            let off = x
                .iter()
                .zip(&y)
                .filter(|(a, b)| a.abs_diff(**b) > 6)
                .count();
            let off = off as f64 / x.len() as f64;
            let size = (p.settings.width * p.settings.height * 3 / 2) as usize;
            let frames: Vec<usize> = x
                .chunks(size)
                .zip(y.chunks(size))
                .enumerate()
                .filter(|(_, (a, b))| {
                    let d: u64 = a.iter().zip(*b).map(|(a, b)| a.abs_diff(*b) as u64).sum();
                    d as f64 / size as f64 > 0.5
                })
                .map(|(i, _)| i)
                .collect();
            // No frame may differ as a whole. A growing card may round the colour of
            // one edge row the other way (0.2 % of a frame this small).
            assert!(
                frames.is_empty() && off < 0.004,
                "{what}: mean difference {mean:.3}, {:.2} % of samples off by more than 6, frames {frames:?} of {}",
                off * 100.0,
                x.len() / size
            );
        }
        fn graph(&self, p: &Project, a: f64, b: f64) -> String {
            let req = RenderRequest {
                range: Some((r(a), r(b))),
                output: PathBuf::new(),
                kind: Output::Frame,
                scale: 1.0,
                loudnorm: false,
                project_dir: self.dir.path().into(),
                fonts_dir: None,
            };
            let mut g = G::default();
            plan(p, &req, &mut g).unwrap();
            g.chains.join(";")
        }
    }

    fn clip(id: &str, from: f64, at: f64, len: f64) -> Clip {
        Clip::media(id, r(from), r(at), r(len))
    }

    #[test]
    fn an_opaque_full_frame_clip_skips_the_composite() {
        let Some(rig) = rig() else { return };
        let p = rig.with(|p| p.tracks[0].clips = vec![clip("a", 0.5, 0.0, 3.0)]);
        let g = rig.graph(&p, 1.0, 1.0);
        assert!(!g.contains("overlay") && !g.contains("yuva"), "{g}");
        rig.same("still", &p, 1.0, 1.0);
        rig.same("range", &p, 0.5, 2.0);
        rig.same("last frame", &p, 2.9667, 2.9667);

        // Anything that lets the background through keeps the composite.
        type Change = fn(&mut Clip);
        let see_through: &[(&str, Change)] = &[
            ("opacity", |c| c.opacity = 0.5),
            ("moved", |c| c.transform.x = 0.3),
            ("smaller", |c| c.transform.scale = 0.6),
            ("rotated", |c| c.transform.rotation = 20.0),
            ("fading in", |c| c.fade_in = r(1.5)),
            ("fading out", |c| c.fade_out = r(2.5)),
            ("sliding", |c| {
                c.keyframes.push(Keyframe {
                    property: "x".into(),
                    time: r(0.0),
                    value: 0.3,
                    easing: Easing::Linear,
                })
            }),
            ("keyed", |c| {
                c.effects.push(Effect::ChromaKey {
                    color: "#00FF00".into(),
                    similarity: 0.3,
                    blend: 0.1,
                })
            }),
            ("letterboxed", |c| {
                c.fit = Fit::Fit;
                if let ClipSource::Media { asset_id, .. } = &mut c.source {
                    *asset_id = "tall".into();
                }
            }),
        ];
        for (what, change) in see_through {
            let q = rig.with(|q| {
                q.tracks[0].clips = p.tracks[0].clips.clone();
                change(&mut q.tracks[0].clips[0]);
            });
            assert!(rig.graph(&q, 1.0, 1.0).contains("overlay"), "{what}");
            rig.same(what, &q, 1.0, 1.0);
        }
    }

    /// Cards laid straight on the picture look exactly like the full composite.
    #[test]
    fn moving_cards_match_the_full_composite() {
        let Some(rig) = rig() else { return };
        let kf = |property: &str, time: f64, value: f64| Keyframe {
            property: property.into(),
            time: r(time),
            value,
            easing: Easing::EaseOut,
        };
        let p = rig.with(|p| {
            p.tracks[0].clips = vec![clip("a", 0.0, 0.0, 3.0)];
            let mut slides = clip("b", 0.0, 0.7, 1.0);
            slides.transform.scale = 0.5;
            slides.keyframes = vec![kf("x", 0.0, -1.0), kf("x", 0.4, 0.2)];
            let mut fades = clip("a", 1.0, 2.1, 0.7);
            fades.transform.scale = 0.4;
            fades.transform.y = -0.2;
            fades.fade_in = r(0.3);
            let mut pops = clip("b", 1.0, 0.3, 2.0);
            pops.keyframes = vec![kf("scale", 0.0, 0.2), kf("scale", 0.5, 0.6)];
            for clips in [vec![slides, fades], vec![pops]] {
                let mut t = Track::new(TrackKind::Overlay, "cards");
                t.clips = clips;
                p.tracks.push(t);
            }
        });
        rig.same("cards", &p, 0.0, 3.0);
        rig.same("cards from the middle", &p, 1.0, 2.5);
        for t in [0.2, 0.7, 0.9, 1.7, 2.1, 2.7] {
            rig.same(&format!("cards at {t}"), &p, t, t);
        }
    }

    #[test]
    fn every_opaque_treatment_matches_the_full_composite() {
        let Some(rig) = rig() else { return };
        let kf = |time: f64, value: f64| Keyframe {
            property: "scale".into(),
            time: r(time),
            value,
            easing: Easing::EaseInOut,
        };
        let grade = Effect::ColorGrade {
            exposure: 0.3,
            contrast: 0.2,
            saturation: 0.2,
            temperature: 0.3,
            tint: 0.1,
            lift: 0.1,
            gamma: 0.1,
            gain: -0.1,
        };
        let mut cases: Vec<(String, Clip)> = vec![];
        for e in [
            grade,
            Effect::Look {
                name: "teal_orange".into(),
                strength: 1.0,
            },
            Effect::Look {
                name: "noir".into(),
                strength: 0.5,
            },
            Effect::Blur { radius: 3.0 },
            Effect::Sharpen { amount: 1.0 },
            Effect::Vignette { strength: 0.6 },
            Effect::Letterbox { ratio: 2.39 },
            Effect::Zoom {
                from: 1.0,
                to: 1.4,
                easing: Easing::Linear,
            },
            Effect::Shake { intensity: 0.5 },
            Effect::Glitch { intensity: 0.0 },
        ] {
            let mut c = clip("a", 0.5, 0.0, 2.0);
            c.effects.push(e.clone());
            cases.push((format!("{e:?}"), c));
        }
        type Change = fn(&mut Clip);
        let changes: [(&str, Change); 8] = [
            ("fill", |c| c.fit = Fit::Fill),
            ("stretch", |c| c.fit = Fit::Stretch),
            ("blur fill", |c| c.fit = Fit::BlurFill),
            ("crop", |c| c.transform.crop = [0.1, 0.2, 0.1, 0.0]),
            ("flip", |c| c.transform.flip_h = true),
            ("fast", |c| c.speed = 1.5),
            ("slow", |c| c.speed = 0.5),
            ("reverse", |c| c.reverse = true),
        ];
        for (what, f) in changes {
            let mut c = clip(
                if what.ends_with("fill") || what == "stretch" {
                    "tall"
                } else {
                    "a"
                },
                0.5,
                0.0,
                2.0,
            );
            f(&mut c);
            cases.push((what.into(), c));
        }
        let mut zoom = clip("a", 0.5, 0.0, 2.0);
        zoom.keyframes = vec![kf(0.0, 1.0), kf(2.0, 1.5)];
        cases.push(("scale keyframes".into(), zoom));
        for (what, c) in cases {
            let p = rig.with(|p| p.tracks[0].clips = vec![c]);
            let g = rig.graph(&p, 1.0, 1.0);
            assert!(!g.contains("[base"), "{what} took the slow path");
            rig.same(&what, &p, 1.0, 1.0);
            // The flash noise of a glitch is random per pixel format.
            if !what.starts_with("Glitch") {
                rig.same(&what, &p, 0.8, 1.2);
            }
        }
    }

    #[test]
    fn cuts_gaps_and_transitions_match_the_full_composite() {
        let Some(rig) = rig() else { return };
        // Shot, gap, half-transparent shot, colour card.
        let p = rig.with(|p| {
            let mut faint = clip("b", 0.0, 2.0, 1.0);
            faint.opacity = 0.4;
            let card = ClipSource::Color {
                color: "#803010".into(),
            };
            p.tracks[0].clips = vec![
                clip("a", 0.0, 0.0, 1.0),
                faint,
                Clip::with_source(card, r(3.0), r(1.0)),
            ];
        });
        rig.same("mixed cuts", &p, 0.0, 4.0);
        assert!(!rig.graph(&p, 0.0, 4.0).contains("[base"));

        let mut kinds: Vec<&str> = crate::fx::TRANSITIONS.iter().map(|t| t.0).collect();
        kinds.push("circle_close");
        for kind in kinds {
            let p = rig.with(|p| {
                let mut b = clip("b", 1.0, 1.0, 1.0);
                b.transition_in = Some(Transition {
                    kind: kind.into(),
                    duration: r(0.6),
                });
                p.tracks[0].clips = vec![clip("a", 1.0, 0.0, 1.0), b];
            });
            rig.same(kind, &p, 0.6, 1.4);
            // With a see-through neighbour the blend has to happen first.
            let q = rig.with(|q| {
                q.tracks[0].clips = p.tracks[0].clips.clone();
                q.tracks[0].clips[1].opacity = 0.5;
            });
            assert!(rig.graph(&q, 1.0, 1.0).contains("[base"), "{kind}");
        }
    }

    #[test]
    fn layers_match_and_hidden_ones_are_not_decoded() {
        let Some(rig) = rig() else { return };
        let below = clip("a", 0.0, 0.0, 3.0);
        let over = |c: Clip| {
            rig.with(|p| {
                p.tracks[0].clips = vec![below.clone()];
                let mut t = Track::new(TrackKind::Overlay, "over");
                t.clips.push(c);
                p.tracks.push(t);
            })
        };
        let mut pip = clip("b", 0.0, 0.0, 3.0);
        pip.transform.scale = 0.4;
        pip.transform.x = 0.25;
        rig.same("picture in picture", &over(pip), 0.5, 1.5);

        // A cutaway from 1 s to 2 s: the shot below is only read around it.
        let p = over(clip("b", 0.0, 1.0, 1.0));
        rig.same("cutaway", &p, 0.5, 2.5);
        rig.same("during the cutaway", &p, 1.5, 1.5);
        assert_eq!(rig.graph(&p, 1.5, 1.5).matches(":v]").count(), 1);
        assert_eq!(rig.graph(&p, 0.5, 0.5).matches(":v]").count(), 1);
    }

    /// A range that starts in the middle of a fade shows the picture and plays
    /// the sound as far through it as the whole timeline does at that moment.
    #[test]
    fn a_range_inside_a_fade_carries_on_from_there() {
        let Some(rig) = rig() else { return };
        let p = rig.with(|p| {
            let mut c = clip("a", 0.0, 0.0, 3.0);
            c.fade_in = r(1.0);
            c.fade_out = r(1.0);
            p.tracks[0].clips = vec![c];
        });
        let frame = 320 * 180 * 3 / 2;
        let whole = pixels(&p, rig.dir.path(), 0.0, 3.0, true);
        for t in [0.2, 0.5, 0.8, 1.5, 2.2, 2.5, 2.8] {
            let part = pixels(&p, rig.dir.path(), t, t + 0.1, true);
            let at = (t * 30.0_f64).round() as usize * frame;
            let d: u64 = part[..frame]
                .iter()
                .zip(&whole[at..at + frame])
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum();
            assert!((d as f64 / frame as f64) < 1.5, "picture at {t} s: {d}");
        }

        let level = |a: f64, b: f64, skip: f64| {
            let ctx = Ctx {
                p: &p,
                dir: rig.dir.path(),
                w: 320,
                h: 180,
                fps: p.settings.fps,
                proxies: false,
                draft: true,
            };
            let mut g = G::default();
            let out = ctx.audio(&mut g, r(a), r(b), false).unwrap();
            let mut args = graph_args(&g, rig.dir.path(), &mut Temps::default()).unwrap();
            args.extend(["-map".into(), out]);
            args.extend(["-ac", "1", "-ar", "8000", "-f", "s16le", "-"].map(String::from));
            let raw = ffmpeg::run_stdout(&args).unwrap();
            let s: Vec<f64> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f64)
                .collect();
            let i = (skip * 8000.0) as usize;
            let part = &s[i..(i + 400).min(s.len())];
            (part.iter().map(|v| v * v).sum::<f64>() / part.len() as f64).sqrt()
        };
        for t in [0.2, 0.5, 1.5, 2.3, 2.6] {
            let (whole, part) = (level(0.0, 3.0, t), level(t, t + 0.2, 0.0));
            assert!(
                (whole - part).abs() < 0.15 * whole + 60.0,
                "sound at {t} s: {part:.0} instead of {whole:.0}"
            );
        }
    }
}

#[cfg(test)]
mod piece_tests {
    use super::*;

    /// Where the picture is brighter than black at `time`: left, top, width, height.
    fn lit(p: &Project, dir: &Path, time: f64) -> (usize, usize, usize, usize) {
        let mut req = request(dir, Quality::Draft, false);
        req.output = dir.join("lit.png");
        req.kind = Output::Frame;
        req.range = Some((r(time), r(time + 0.04)));
        render(p, &req).unwrap();
        let (w, h) = (p.settings.width as usize, p.settings.height as usize);
        let px = raw(&req.output, "-frames:v 1 -pix_fmt gray -f rawvideo");
        let on: Vec<(usize, usize)> = (0..w * h)
            .filter(|i| px[*i] > 90)
            .map(|i| (i % w, i / w))
            .collect();
        let (x0, x1) = (
            on.iter().map(|q| q.0).min().unwrap(),
            on.iter().map(|q| q.0).max().unwrap(),
        );
        let (y0, y1) = (
            on.iter().map(|q| q.1).min().unwrap(),
            on.iter().map(|q| q.1).max().unwrap(),
        );
        (x0, y0, x1 - x0 + 1, y1 - y0 + 1)
    }

    /// A small card that pops up keeps its shape and its place while it grows.
    #[test]
    fn a_card_grows_without_changing_shape() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let f = dir.join("card.png");
        let mut a: Vec<String> = "-y -f lavfi -i color=white:s=400x100 -frames:v 1"
            .split(' ')
            .map(String::from)
            .collect();
        a.push(f.to_string_lossy().into());
        ffmpeg::run(&a).unwrap();
        let mut p = Project::new("card", Settings::preset(Aspect::Vertical));
        (p.settings.width, p.settings.height) = (200, 400);
        let mut asset = crate::probe(&f).unwrap();
        asset.id = "card".into();
        p.assets.insert("card".into(), asset);
        let mut c = Clip::media("card", r(0.0), r(0.0), r(2.0));
        c.fit = Fit::Fit;
        c.transform.y = -0.25;
        c.keyframes = [(0.0, 0.3), (1.0, 0.6)]
            .map(|(time, value)| Keyframe {
                property: "scale".into(),
                time: r(time),
                value,
                easing: Easing::Linear,
            })
            .to_vec();
        p.tracks[0].clips = vec![c];
        // 200 px wide at scale 1, and four times as wide as it is tall.
        for (time, wide) in [(0.0, 60.0), (0.5, 90.0), (1.5, 120.0)] {
            let (x, y, w, h) = lit(&p, dir, time);
            assert!((w as f64 - wide).abs() <= 4.0, "{time}: {w} wide");
            assert!((h as f64 - wide / 4.0).abs() <= 4.0, "{time}: {h} tall");
            assert!(
                (x as f64 + w as f64 / 2.0 - 100.0).abs() <= 3.0,
                "{time}: at {x}"
            );
            assert!(
                (y as f64 + h as f64 / 2.0 - 100.0).abs() <= 3.0,
                "{time}: at {y}"
            );
        }
    }

    fn r(s: f64) -> Rational {
        Rational::from_secs_f64(s)
    }

    fn raw(f: &Path, args: &str) -> Vec<u8> {
        let mut a = vec!["-i".to_string(), f.to_string_lossy().into()];
        a.extend(args.split(' ').map(String::from));
        a.push("-".into());
        ffmpeg::run_stdout(&a).unwrap()
    }

    /// `n` shots of `len` seconds from two files, with a title over all of them.
    fn cuts(dir: &Path, n: usize, len: f64) -> Project {
        let mut p = Project::new("pieces", Settings::preset(Aspect::Landscape));
        p.settings.width = 320;
        p.settings.height = 180;
        for (id, pat, hz) in [("a", "testsrc", 440), ("b", "gradient", 700)] {
            let f = dir.join(format!("{id}.mp4"));
            crate::generate_test_clip(&f, 6.0, 320, 180, pat, hz).unwrap();
            let mut a = crate::probe(&f).unwrap();
            a.id = id.into();
            p.assets.insert(id.into(), a);
        }
        p.tracks[0].clips = (0..n)
            .map(|i| {
                let from = r((i % 4) as f64);
                Clip::media(["a", "b"][i % 2], from, r(i as f64 * len), r(len))
            })
            .collect();
        let title = TextSpec {
            text: "Title".into(),
            style: TextStyle::default(),
        };
        p.tracks[1].clips = vec![Clip::with_source(
            ClipSource::Text(title),
            r(0.0),
            r(n as f64 * len),
        )];
        p
    }

    fn request(dir: &Path, quality: Quality, loudnorm: bool) -> RenderRequest {
        RenderRequest {
            range: None,
            output: dir.join("out.mp4"),
            kind: Output::Video {
                codec: Codec::H264,
                quality,
            },
            scale: 1.0,
            loudnorm,
            project_dir: dir.into(),
            fonts_dir: None,
        }
    }

    /// A quiet part and a loud part are as far apart in the export as in the
    /// edit: normalising moves the whole, it does not even things out.
    #[test]
    fn normalising_keeps_the_balance_of_the_mix() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut p = cuts(tmp.path(), 2, 4.0);
        for c in &mut p.tracks[0].clips {
            if let ClipSource::Media { asset_id, .. } = &mut c.source {
                *asset_id = "a".into();
            }
        }
        p.tracks[0].clips[0].gain_db = -10.0;
        let req = request(tmp.path(), Quality::Standard, true);
        render(&p, &req).unwrap();
        let x = raw(&req.output, "-vn -ac 1 -ar 8000 -f s16le");
        let level = |from: usize, to: usize| {
            let v: Vec<f64> = x[from * 16000..to * 16000]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f64)
                .collect();
            10.0 * (v.iter().map(|s| s * s).sum::<f64>() / v.len() as f64).log10()
        };
        let apart = level(5, 7) - level(1, 3);
        assert!((apart - 10.0).abs() < 1.5, "{apart:.1} dB apart, not 10");
    }

    /// A photo between video shots does not change the file's colour range.
    #[test]
    fn photos_and_video_share_one_colour_range() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut p = cuts(dir, 2, 1.0);
        let f = dir.join("photo.jpg");
        let mut a: Vec<String> =
            "-y -f lavfi -i color=gray:s=320x180 -frames:v 1 -pix_fmt yuvj420p"
                .split(' ')
                .map(String::from)
                .collect();
        a.push(f.to_string_lossy().into());
        ffmpeg::run(&a).unwrap();
        let mut asset = crate::probe(&f).unwrap();
        asset.id = "photo".into();
        p.assets.insert("photo".into(), asset);
        p.tracks[0].clips[0].source = Clip::media("photo", r(0.0), r(0.0), r(1.0)).source;
        let req = request(dir, Quality::High, false);
        render(&p, &req).unwrap();
        let t = ffmpeg::tools().unwrap();
        let out = std::process::Command::new(&t.ffprobe)
            .args(["-v", "error", "-select_streams", "v"])
            .args(["-show_entries", "frame=color_range", "-of", "csv=p=0"])
            .arg(&req.output)
            .output()
            .unwrap();
        let ranges = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(!ranges.contains("pc"), "full range frames in {ranges}");
    }

    /// A card that swings upright leaves nothing behind where it was.
    #[test]
    fn a_turning_card_leaves_no_traces() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let f = dir.join("card.png");
        let mut a: Vec<String> = "-y -f lavfi -i color=white:s=160x20 -frames:v 1"
            .split(' ')
            .map(String::from)
            .collect();
        a.push(f.to_string_lossy().into());
        ffmpeg::run(&a).unwrap();
        let mut p = Project::new("card", Settings::preset(Aspect::Square));
        (p.settings.width, p.settings.height) = (200, 200);
        let mut asset = crate::probe(&f).unwrap();
        asset.id = "card".into();
        p.assets.insert("card".into(), asset);
        let mut c = Clip::media("card", r(0.0), r(0.0), r(1.0));
        c.fit = Fit::Fit;
        c.transform.scale = 0.5;
        c.keyframes = [(0.0, 80.0), (0.8, 0.0)]
            .map(|(time, value)| Keyframe {
                property: "rotation".into(),
                time: r(time),
                value,
                easing: Easing::Linear,
            })
            .to_vec();
        p.tracks[0].clips = vec![c];
        let req = request(dir, Quality::High, false);
        render(&p, &req).unwrap();
        let px = raw(&req.output, "-pix_fmt gray -f rawvideo");
        let last = &px[px.len() - 200 * 200..];
        // Upright it is 100 by 12.5 px in the middle; above and below is empty.
        let stray = (0..200 * 200)
            .filter(|i| !(85..115).contains(&(i / 200)) && last[*i] > 60)
            .count();
        assert_eq!(stray, 0, "{stray} px left behind");
    }

    /// Rendered in pieces and joined, a video has the same frames at the same
    /// times as one made in a single process, encoded with B-frames or without.
    #[test]
    fn pieces_join_into_the_same_video() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut p = cuts(dir, 25, 0.9);
        // Things that run across the joins on their own clock.
        p.tracks[0].clips[12].transition_in = Some(Transition {
            kind: "dissolve".into(),
            duration: r(0.6),
        });
        let mut long = Clip::with_source(
            ClipSource::Color {
                color: "#FF8000".into(),
            },
            r(2.0),
            r(18.0),
        );
        long.transform.scale = 0.2;
        long.transform.x = 0.3;
        long.effects.push(Effect::Shake { intensity: 1.0 });
        long.fade_out = r(16.0);
        let mut over = Track::new(TrackKind::Overlay, "over");
        over.clips.push(long);
        p.tracks.push(over);

        for quality in [Quality::Draft, Quality::Standard] {
            let mut req = request(dir, quality, false);
            let v = pieces(&p, &req).unwrap();
            assert_eq!(v.len(), 2, "{v:?}");
            assert_eq!((v[0].0, v[1].1), (Rational::ZERO, p.duration()));
            assert_eq!(v[0].1, v[1].0);
            assert_ne!(v[0].1, p.tracks[0].clips[12].start, "not in a transition");
            let made = render(&p, &req).unwrap();
            req.output = dir.join("whole.mp4");
            render_whole(&p, &req, Encoder::X264, dir).unwrap();

            let frames = "-map 0:v -vf scale=80:46 -pix_fmt gray -fps_mode passthrough -f rawvideo";
            let (x, y) = (raw(&made.output, frames), raw(&req.output, frames));
            let one = 80 * 46;
            assert_eq!(
                x.len() / one,
                (p.duration().as_f64() * 30.0).round() as usize
            );
            assert_eq!(x.len(), y.len(), "{quality:?}");
            for (i, (a, b)) in x.chunks(one).zip(y.chunks(one)).enumerate() {
                let d: u64 = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u64).sum();
                let d = d as f64 / one as f64;
                assert!(d < 4.0, "{quality:?} frame {i} differs by {d:.1}");
            }
            // Evenly spaced time stamps, joins included.
            let log = ffmpeg::run(
                &[
                    "-i",
                    made.output.to_str().unwrap(),
                    "-map",
                    "0:v",
                    "-vf",
                    "showinfo",
                    "-f",
                    "null",
                    "-",
                ]
                .map(String::from),
            )
            .unwrap();
            let times: Vec<f64> = log
                .lines()
                .filter_map(|l| l.split("pts_time:").nth(1))
                .filter_map(|l| l.split_whitespace().next()?.parse().ok())
                .collect();
            assert!(times.len() > 600);
            for w in times.windows(2) {
                assert!((w[1] - w[0] - 1.0 / 30.0).abs() < 0.002, "{w:?}");
            }
            let sound = "-map 0:a -ac 1 -ar 8000 -f s16le";
            let (x, y) = (raw(&made.output, sound), raw(&req.output, sound));
            assert!(x.len().abs_diff(y.len()) < 2 * 800, "sound length");
        }
        let left: Vec<_> = std::fs::read_dir(dir.join(".rustcut/tmp"))
            .unwrap()
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// Silence before the first sound is kept, so the sound stays with its picture.
    #[test]
    fn sound_that_starts_late_stays_in_place() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut p = cuts(dir, 3, 1.5);
        p.tracks[0].clips[0].mute = true;
        let out = dir.join("late.mka");
        render_sound(&p, &request(dir, Quality::Draft, false), dir, &out).unwrap();
        let heard = raw(&out, "-ac 1 -ar 8000 -f s16le");
        let heard = heard.as_chunks::<2>().0;
        let first = heard
            .iter()
            .position(|b| i16::from_le_bytes(*b).unsigned_abs() > 500)
            .expect("there is sound");
        let at = first as f64 / 8000.0;
        assert!((at - 1.5).abs() < 0.03, "first sound at {at:.2} s");
        let len = heard.len() as f64 / 8000.0;
        assert!((len - 4.5).abs() < 0.05, "{len:.2} s long");
    }

    /// More sounds than one process takes are mixed in groups, to the same mix.
    #[test]
    fn a_crowded_mix_in_groups_equals_the_mix_in_one_go() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut p = cuts(dir, 60, 0.1);
        for i in 0..45 {
            let mut c = Clip::media("b", r(0.2), r(i as f64 * 0.13), r(0.4));
            c.gain_db = -12.0;
            p.tracks[2].clips.push(c);
        }
        let req = request(dir, Quality::Draft, false);
        let grouped = dir.join("grouped.mka");
        render_sound(&p, &req, dir, &grouped).unwrap();
        let ctx = context(&p, &req);
        let mut g = G::default();
        let l = ctx.audio(&mut g, r(0.0), p.duration(), false).unwrap();
        assert!(g.inputs.len() > SOUNDS_PER_PROCESS);
        let mut temps = Temps::default();
        let mut args = graph_args(&g, dir, &mut temps).unwrap();
        let single = dir.join("single.mka");
        args.extend(["-map".into(), l, "-c:a".into(), "pcm_f32le".into()]);
        args.push(single.to_string_lossy().into());
        ffmpeg::run(&args).unwrap();
        let read = |f: &Path| -> Vec<f64> {
            raw(f, "-ac 1 -f s16le")
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b) as f64)
                .collect()
        };
        let (x, y) = (read(&grouped), read(&single));
        assert!(x.len().abs_diff(y.len()) < 200, "{} {}", x.len(), y.len());
        let rms = |v: &mut dyn Iterator<Item = f64>| {
            let (n, s) = v.fold((0.0, 0.0), |(n, s), x| (n + 1.0, s + x * x));
            (s / n).sqrt()
        };
        let level = rms(&mut x.iter().copied());
        let error = rms(&mut x.iter().zip(&y).map(|(a, b)| a - b));
        assert!(level > 500.0, "{level}");
        assert!(error < level * 0.05, "error {error:.1} at level {level:.1}");
    }

    /// Every codec survives the sound being made apart, and lands on target.
    #[test]
    fn exports_land_on_the_loudness_target_in_one_go() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let p = cuts(dir, 6, 1.0);
        for codec in [Codec::H264, Codec::H265, Codec::Vp9, Codec::Prores] {
            let mut req = request(dir, Quality::Standard, true);
            req.output = dir.join(format!("out.{}", codec.extension()));
            req.kind = Output::Video {
                codec,
                quality: Quality::Standard,
            };
            let made = render(&p, &req).unwrap();
            let lufs = made.lufs.expect("measured");
            let target = p.settings.loudness_target;
            assert!((lufs - target).abs() < 0.5, "{codec:?}: {lufs}");
            // What was reported is what the file holds.
            let log = ffmpeg::run(
                &[
                    "-i",
                    req.output.to_str().unwrap(),
                    "-vn",
                    "-af",
                    "ebur128",
                    "-f",
                    "null",
                    "-",
                ]
                .map(String::from),
            )
            .unwrap();
            let file = crate::integrated_loudness(&log).unwrap();
            assert!((file - lufs).abs() < 0.3, "{codec:?}: {file} not {lufs}");
            let a = crate::probe(&req.output).unwrap();
            assert!(
                (a.duration.unwrap().as_f64() - 6.0).abs() < 0.1,
                "{codec:?}"
            );
            assert!(a.has_audio && a.has_video);
        }
    }
}
