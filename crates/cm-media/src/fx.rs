//! Maps Cinemind effects to FFmpeg filter chains. Looks are our own original
//! recipes, not copies of any product's presets.

use crate::ffmpeg::filter_path;
use cm_core::{Easing, Effect};
use std::path::Path;

/// A named built-in look with a description the agent can read.
pub struct Look {
    pub name: &'static str,
    pub description: &'static str,
    pub chain: &'static str,
}

/// Original grading recipes. Each is a compact FFmpeg chain.
pub const LOOKS: &[Look] = &[
    Look { name: "teal_orange", description: "Blockbuster complement: warm skin, teal shadows. Action, travel, trailers.", chain: "colorbalance=rs=-0.12:gs=0.02:bs=0.14:rh=0.10:gh=0.02:bh=-0.10,eq=contrast=1.08:saturation=1.12" },
    Look { name: "warm_film", description: "Soft warm print with lifted blacks. Lifestyle, memories, weddings.", chain: "curves=master='0/0.05 0.5/0.52 1/0.96',colorbalance=rm=0.06:bm=-0.05,eq=saturation=0.92" },
    Look { name: "cool_night", description: "Blue-cyan night grade, crushed highlights. Thrillers, city at night.", chain: "colorbalance=rs=-0.08:bs=0.12:rm=-0.05:bm=0.08,eq=contrast=1.1:saturation=0.85:brightness=-0.03" },
    Look { name: "bleach_bypass", description: "Desaturated, high-contrast, gritty silver. War, sport, intensity.", chain: "eq=contrast=1.28:saturation=0.45:gamma=0.95" },
    Look { name: "noir", description: "Black and white, deep contrast. Drama, mystery, timeless.", chain: "hue=s=0,eq=contrast=1.35:gamma=0.92" },
    Look { name: "vintage_fade", description: "Faded matte with warm mids and soft greens. Retro, nostalgia.", chain: "curves=master='0/0.1 0.5/0.5 1/0.9',colorbalance=rm=0.05:gm=0.03:bm=-0.06,eq=saturation=0.8" },
    Look { name: "vibrant_pop", description: "Punchy saturation and clean contrast. Short-form, food, product.", chain: "eq=contrast=1.1:saturation=1.35,unsharp=5:5:0.4" },
    Look { name: "matte_pastel", description: "Low contrast pastel with lifted shadows. Fashion, beauty, calm vlogs.", chain: "curves=master='0/0.12 1/0.94',eq=saturation=0.9:contrast=0.92" },
    Look { name: "golden_hour", description: "Amber sun glow on highlights. Outdoors, romance, hope.", chain: "colorbalance=rh=0.12:gh=0.04:bh=-0.12:rm=0.05:bm=-0.04,eq=saturation=1.08" },
    Look { name: "moody_green", description: "Olive-green shadows, muted skin. Indie drama, forests, tension.", chain: "colorbalance=rs=-0.04:gs=0.08:bs=-0.02:gm=0.03,eq=saturation=0.82:contrast=1.06" },
    Look { name: "clean_doc", description: "Neutral, natural, gentle contrast. Documentary, interviews, corporate.", chain: "eq=contrast=1.04:saturation=1.03" },
    Look { name: "neon_cyber", description: "Magenta-cyan split, high saturation. Gaming, music, tech.", chain: "colorbalance=rs=0.1:bs=0.15:gm=-0.08:rh=-0.05:bh=0.1,eq=saturation=1.4:contrast=1.12" },
];

pub fn look(name: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.name == name)
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

/// Normalised progress expression with easing for time variable `t`
/// running from `a` to `b` (seconds).
pub fn ease_expr(var: &str, a: f64, b: f64, easing: Easing) -> String {
    let d = (b - a).max(1e-6);
    let p = format!("clip(({var}-{a:.6})/{d:.6},0,1)");
    match easing {
        Easing::Linear => p,
        Easing::EaseIn => format!("pow({p},2)"),
        Easing::EaseOut => format!("(1-pow(1-{p},2))"),
        Easing::EaseInOut => format!("(0.5-0.5*cos(PI*{p}))"),
    }
}

/// Video filter chain for one effect, or None for audio-only effects.
/// `dur` is the clip duration in seconds (for animated effects), `fps` the
/// project rate, (w, h) the frame size.
pub fn video_chain(e: &Effect, dur: f64, fps: f64, w: u32, h: u32) -> Option<String> {
    Some(match e {
        Effect::ColorGrade {
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
            lift,
            gamma,
            gain,
        } => {
            let mut parts = vec![];
            if exposure.abs() > 1e-3 {
                parts.push(format!(
                    "exposure=exposure={:.3}",
                    clamp(*exposure, -3.0, 3.0)
                ));
            }
            if temperature.abs() > 1e-3 {
                // Positive = warmer image (lower simulated light temperature tint).
                let k = clamp(
                    6500.0 + 3500.0 * clamp(*temperature, -1.0, 1.0),
                    1000.0,
                    40000.0,
                );
                parts.push(format!("colortemperature=temperature={k:.0}:mix=0.8"));
            }
            if tint.abs() > 1e-3 {
                let g = -0.25 * clamp(*tint, -1.0, 1.0);
                parts.push(format!("colorbalance=gm={g:.3}"));
            }
            if lift.abs() > 1e-3 || gain.abs() > 1e-3 {
                let l = clamp(*lift, -1.0, 1.0) * 0.15;
                let g = clamp(*gain, -1.0, 1.0) * 0.15;
                let (x0, y0) = if l >= 0.0 { (0.0, l) } else { (-l, 0.0) };
                let (x1, y1) = if g >= 0.0 {
                    (1.0 - g, 1.0)
                } else {
                    (1.0, 1.0 + g)
                };
                parts.push(format!("curves=master='{x0:.3}/{y0:.3} {x1:.3}/{y1:.3}'"));
            }
            let c = 1.0 + clamp(*contrast, -1.0, 1.0) * 0.6;
            let s = clamp(1.0 + *saturation, 0.0, 3.0);
            let gm = clamp(1.0 + *gamma * 0.5, 0.1, 10.0);
            if (c - 1.0).abs() > 1e-3 || (s - 1.0).abs() > 1e-3 || (gm - 1.0).abs() > 1e-3 {
                parts.push(format!(
                    "eq=contrast={c:.3}:saturation={s:.3}:gamma={gm:.3}"
                ));
            }
            if parts.is_empty() {
                return None;
            }
            parts.join(",")
        }
        Effect::Look { name, strength } => {
            let l = look(name)?;
            let st = clamp(*strength, 0.0, 1.0);
            if st >= 0.999 {
                l.chain.to_string()
            } else {
                format!("split[lka][lkb];[lkb]{}[lkc];[lka][lkc]blend=all_mode=normal:all_opacity={st:.3}", l.chain)
            }
        }
        Effect::Lut { path } => format!("lut3d=file='{}'", filter_path(Path::new(path))),
        Effect::Blur { radius } => format!("gblur=sigma={:.2}", clamp(*radius, 0.0, 200.0)),
        Effect::Sharpen { amount } => format!("unsharp=5:5:{:.2}", clamp(*amount, 0.0, 3.0)),
        Effect::Vignette { strength } => format!(
            "vignette=angle={:.3}",
            0.15 + 0.55 * clamp(*strength, 0.0, 1.0)
        ),
        Effect::FilmGrain { amount } => format!(
            "noise=alls={:.0}:allf=t+u",
            4.0 + 26.0 * clamp(*amount, 0.0, 1.0)
        ),
        Effect::ChromaKey {
            color,
            similarity,
            blend,
        } => {
            format!(
                "format=yuva420p,chromakey=color=0x{}:similarity={:.3}:blend={:.3}",
                color.trim_start_matches('#'),
                clamp(*similarity, 0.01, 1.0),
                clamp(*blend, 0.0, 1.0)
            )
        }
        Effect::Letterbox { ratio } => {
            let target_h = (w as f64 / ratio.max(0.1)).min(h as f64);
            let bar = (((h as f64 - target_h) / 2.0).floor() as i64).max(0);
            format!("drawbox=x=0:y=0:w=iw:h={bar}:color=black:t=fill,drawbox=x=0:y=ih-{bar}:w=iw:h={bar}:color=black:t=fill")
        }
        Effect::Zoom { from, to, easing } => {
            // Smooth push-in on a 2x supersampled frame to avoid stair-step jitter.
            let p = ease_expr("in_time", 0.0, dur, *easing);
            let z = format!("({from:.4}+({to:.4}-{from:.4})*{p})");
            format!(
                "scale={w2}:{h2}:flags=lanczos,zoompan=z='max(1,{z})':x='(iw-iw/zoom)/2':y='(ih-ih/zoom)/2':d=1:s={w}x{h}:fps={fps}",
                w2 = w * 2,
                h2 = h * 2,
            )
        }
        Effect::Shake { intensity } => {
            let k = clamp(*intensity, 0.0, 1.0) * 0.04;
            format!(
                "scale=iw*{s:.4}:ih*{s:.4},crop={w}:{h}:x='(iw-{w})/2+(iw-{w})/2*sin(t*37)*{k2:.3}':y='(ih-{h})/2+(ih-{h})/2*cos(t*29)*{k2:.3}'",
                s = 1.0 + k * 2.0,
                k2 = 0.9
            )
        }
        Effect::Glitch { intensity } => {
            let k = (clamp(*intensity, 0.0, 1.0) * 14.0).round() as i64;
            format!("rgbashift=rh={k}:bh=-{k}:gv={},noise=alls=8:allf=t", k / 3)
        }
        Effect::AudioEq { .. } | Effect::Denoise { .. } => return None,
    })
}

/// Audio filter chain for one effect, or None for video-only effects.
pub fn audio_chain(e: &Effect) -> Option<String> {
    Some(match e {
        Effect::AudioEq { preset } => match preset.as_str() {
            "voice_clarity" => "highpass=f=80,equalizer=f=250:t=q:w=1:g=-3,equalizer=f=3500:t=q:w=1.2:g=3,equalizer=f=9000:t=h:w=2000:g=2".into(),
            "warm" => "equalizer=f=150:t=q:w=1:g=3,equalizer=f=6000:t=h:w=3000:g=-2".into(),
            "telephone" => "highpass=f=400,lowpass=f=3200,acompressor".into(),
            "bass_cut" => "highpass=f=120".into(),
            "radio" => "highpass=f=300,lowpass=f=4500,equalizer=f=1500:t=q:w=1:g=4".into(),
            _ => return None,
        },
        Effect::Denoise { strength } => format!("afftdn=nr={:.1}:nf=-35", 6.0 + 30.0 * clamp(*strength, 0.0, 1.0)),
        _ => return None,
    })
}

/// FFmpeg xfade transition name for a Cinemind transition kind.
pub fn xfade_name(kind: &str) -> &'static str {
    match kind {
        "dissolve" | "cross_dissolve" | "fade" => "fade",
        "fade_black" | "dip_black" => "fadeblack",
        "fade_white" | "dip_white" | "flash" => "fadewhite",
        "wipe_left" => "wipeleft",
        "wipe_right" => "wiperight",
        "wipe_up" => "wipeup",
        "wipe_down" => "wipedown",
        "slide_left" | "push_left" => "slideleft",
        "slide_right" | "push_right" => "slideright",
        "slide_up" | "push_up" => "slideup",
        "slide_down" | "push_down" => "slidedown",
        "zoom_in" => "zoomin",
        "circle_open" => "circleopen",
        "circle_close" => "circleclose",
        "whip_left" => "smoothleft",
        "whip_right" => "smoothright",
        "pixelize" => "pixelize",
        "radial" => "radial",
        "glitch" => "hlslice",
        "squeeze" => "squeezeh",
        "blur" => "hblur",
        "film_burn" | "luma" => "fadegrays",
        _ => "fade",
    }
}

/// Transitions the agent can choose from, with when-to-use guidance.
pub const TRANSITIONS: &[(&str, &str)] = &[
    (
        "dissolve",
        "Soft passage of time or mood blend. Use sparingly; a cut is usually better.",
    ),
    (
        "fade_black",
        "Ending a sequence or a big time jump. Classic act break.",
    ),
    (
        "fade_white",
        "Flash, memory, revelation, or a hard energy reset.",
    ),
    ("wipe_left", "Playful scene change, retro feel."),
    ("wipe_right", "Playful scene change, retro feel."),
    (
        "slide_left",
        "Swipe-style move between ideas; social-native.",
    ),
    ("slide_up", "Vertical feed energy; next item in a list."),
    ("zoom_in", "Punch into the next idea; energetic short-form."),
    ("circle_open", "Reveal, iris-in, vintage or comic tone."),
    ("whip_left", "Fast whip pan between locations; high energy."),
    (
        "whip_right",
        "Fast whip pan between locations; high energy.",
    ),
    ("pixelize", "Digital, gaming, tech glitch moment."),
    ("radial", "Clock-wipe, countdowns, time passing."),
    ("glitch", "Slice glitch for music drops and edgy content."),
    ("squeeze", "Cartoonish squash; comedy."),
    ("blur", "Dreamy defocus transition."),
    ("film_burn", "Grayscale luma fade; nostalgic, filmic."),
];
