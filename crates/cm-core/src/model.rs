//! The project model. Every field is serializable and documented, because the
//! agent reads this JSON directly through `project.inspect`.

use crate::time::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Schema version of `*.rustcut.json`. Bump on breaking changes.
pub const SCHEMA_VERSION: u32 = 1;

pub type Id = String;

/// Short, readable unique id with a kind prefix (e.g. `clip_3fa9c1`).
pub fn new_id(prefix: &str) -> Id {
    let u = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &u[..8])
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Project {
    pub schema_version: u32,
    pub id: Id,
    pub name: String,
    pub settings: Settings,
    #[serde(default)]
    pub assets: BTreeMap<Id, Asset>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Caption tracks built from transcripts (word timed).
    #[serde(default)]
    pub captions: Vec<CaptionTrack>,
    /// The agent's edit plan (Markdown). Written before assembly.
    #[serde(default)]
    pub plan: Option<String>,
    /// The creative brief the project was made from.
    #[serde(default)]
    pub brief: Option<Brief>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Brief {
    pub goal: String,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub target_duration: Option<Rational>,
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub audience: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    /// Frames per second as an exact fraction, e.g. "30" or "30000/1001".
    pub fps: Rational,
    pub sample_rate: u32,
    #[serde(default = "default_color_space")]
    pub color_space: String,
    /// Integrated loudness target for export, LUFS. -14 for social.
    #[serde(default = "default_lufs")]
    pub loudness_target: f64,
    /// Background color behind empty frames, hex `#RRGGBB`.
    #[serde(default = "default_bg")]
    pub background: String,
}

fn default_color_space() -> String {
    "bt709".into()
}
fn default_lufs() -> f64 {
    -14.0
}
fn default_bg() -> String {
    "#000000".into()
}

impl Settings {
    pub fn preset(aspect: Aspect) -> Self {
        let (width, height) = aspect.resolution();
        Settings {
            width,
            height,
            fps: Rational::from_secs(30),
            sample_rate: 48_000,
            color_space: default_color_space(),
            loudness_target: default_lufs(),
            background: default_bg(),
        }
    }
    pub fn aspect(&self) -> f64 {
        self.width as f64 / self.height as f64
    }
}

/// Output frames. One timeline can be delivered in all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Aspect {
    #[serde(rename = "9:16")]
    Vertical,
    #[serde(rename = "1:1")]
    Square,
    #[serde(rename = "4:5")]
    Portrait,
    #[serde(rename = "16:9")]
    Landscape,
    #[serde(rename = "2.39:1")]
    Scope,
}

impl Aspect {
    pub const ALL: [Aspect; 5] = [
        Aspect::Vertical,
        Aspect::Square,
        Aspect::Portrait,
        Aspect::Landscape,
        Aspect::Scope,
    ];
    pub fn resolution(self) -> (u32, u32) {
        match self {
            Aspect::Vertical => (1080, 1920),
            Aspect::Square => (1080, 1080),
            Aspect::Portrait => (1080, 1350),
            Aspect::Landscape => (1920, 1080),
            Aspect::Scope => (1920, 804),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Aspect::Vertical => "9:16",
            Aspect::Square => "1:1",
            Aspect::Portrait => "4:5",
            Aspect::Landscape => "16:9",
            Aspect::Scope => "2.39:1",
        }
    }
    pub fn parse(s: &str) -> Option<Aspect> {
        Aspect::ALL.into_iter().find(|a| a.label() == s.trim())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Video,
    Audio,
    Image,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Asset {
    pub id: Id,
    pub name: String,
    pub kind: AssetKind,
    /// Absolute path, or relative to the project folder.
    pub path: String,
    #[serde(default)]
    pub duration: Option<Rational>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<Rational>,
    #[serde(default)]
    pub has_audio: bool,
    #[serde(default)]
    pub has_video: bool,
    /// Low-res browser-friendly proxy, if generated.
    #[serde(default)]
    pub proxy: Option<String>,
    #[serde(default)]
    pub license: Option<License>,
    /// Analysis results cached per asset (transcript, beats, scenes...).
    #[serde(default)]
    pub analysis: BTreeMap<String, serde_json::Value>,
}

/// Machine-readable license record for the ledger and credits file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct License {
    /// SPDX-like id: CC0-1.0, CC-BY-4.0, Pexels, Pixabay, Own, Unknown...
    pub id: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub attribution: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub fetched_at: Option<String>,
    pub commercial_ok: bool,
    pub requires_attribution: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// Picture: the lowest video track is the main storyline.
    Video,
    Audio,
    /// Titles and text clips.
    Text,
    /// Picture-in-picture, stickers, B-roll above the main track.
    Overlay,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Track {
    pub id: Id,
    pub name: String,
    pub kind: TrackKind,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub hidden: bool,
    /// Track gain in dB.
    #[serde(default)]
    pub gain_db: f64,
    /// Audio role used by the mixer for ducking: "dialogue", "music", "sfx".
    #[serde(default)]
    pub role: Option<String>,
}

impl Track {
    pub fn new(kind: TrackKind, name: impl Into<String>) -> Self {
        Track {
            id: new_id("trk"),
            name: name.into(),
            kind,
            clips: vec![],
            muted: false,
            locked: false,
            hidden: false,
            gain_db: 0.0,
            role: match kind {
                TrackKind::Audio => Some("music".into()),
                _ => None,
            },
        }
    }
    pub fn end(&self) -> Rational {
        self.clips
            .iter()
            .map(|c| c.end())
            .max()
            .unwrap_or(Rational::ZERO)
    }
    pub fn sort(&mut self) {
        self.clips
            .sort_by(|a, b| a.start.cmp(&b.start).then(a.id.cmp(&b.id)));
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClipSource {
    /// A range of an imported asset.
    Media { asset_id: Id, source_in: Rational },
    /// A text/title clip.
    Text(TextSpec),
    /// A solid color clip (`#RRGGBB`).
    Color { color: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Clip {
    pub id: Id,
    pub source: ClipSource,
    /// Position on the timeline.
    pub start: Rational,
    /// Length on the timeline (after speed).
    pub duration: Rational,
    /// Playback speed. 2.0 = twice as fast. Negative not allowed; use `reverse`.
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub blend: BlendMode,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    /// Transition from the previous clip on the same track into this one.
    #[serde(default)]
    pub transition_in: Option<Transition>,
    /// Clip gain in dB.
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub fade_in: Rational,
    #[serde(default)]
    pub fade_out: Rational,
    /// How a picture fills a frame of a different shape.
    #[serde(default)]
    pub fit: Fit,
    /// Free-form label the agent can use ("hook", "b-roll: city").
    #[serde(default)]
    pub label: Option<String>,
}

fn one() -> f64 {
    1.0
}

impl Clip {
    pub fn media(
        asset_id: impl Into<Id>,
        source_in: Rational,
        start: Rational,
        duration: Rational,
    ) -> Self {
        Clip::with_source(
            ClipSource::Media {
                asset_id: asset_id.into(),
                source_in,
            },
            start,
            duration,
        )
    }
    pub fn with_source(source: ClipSource, start: Rational, duration: Rational) -> Self {
        Clip {
            id: new_id("clip"),
            source,
            start,
            duration,
            speed: 1.0,
            reverse: false,
            transform: Transform::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            effects: vec![],
            keyframes: vec![],
            transition_in: None,
            gain_db: 0.0,
            mute: false,
            fade_in: Rational::ZERO,
            fade_out: Rational::ZERO,
            fit: Fit::default(),
            label: None,
        }
    }
    pub fn end(&self) -> Rational {
        self.start + self.duration
    }
    pub fn asset_id(&self) -> Option<&str> {
        match &self.source {
            ClipSource::Media { asset_id, .. } => Some(asset_id),
            _ => None,
        }
    }
    pub fn source_in(&self) -> Rational {
        match &self.source {
            ClipSource::Media { source_in, .. } => *source_in,
            _ => Rational::ZERO,
        }
    }
    /// Source length consumed: duration × speed.
    pub fn source_duration(&self) -> Rational {
        self.duration * speed_rational(self.speed)
    }
    pub fn source_out(&self) -> Rational {
        self.source_in() + self.source_duration()
    }
    pub fn contains(&self, t: Rational) -> bool {
        t >= self.start && t < self.end()
    }
}

/// Speed as an exact fraction (1/1000 precision) so source ranges stay rational.
pub fn speed_rational(speed: f64) -> Rational {
    Rational::new((speed * 1000.0).round() as i64, 1000)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Transform {
    /// Horizontal offset as a fraction of frame width (0 = centered).
    pub x: f64,
    /// Vertical offset as a fraction of frame height (0 = centered).
    pub y: f64,
    /// 1.0 = fit/fill size per `fit`.
    pub scale: f64,
    /// Degrees clockwise.
    pub rotation: f64,
    /// Crop in source fractions [left, top, right, bottom].
    pub crop: [f64; 4],
    /// Reframe focus point in source fractions (0..1). Used by `fill` to
    /// choose which part of a wide shot survives a vertical crop.
    pub focus: [f64; 2],
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            crop: [0.0; 4],
            focus: [0.5, 0.5],
            flip_h: false,
            flip_v: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Crop to fill the frame (no bars). Uses `transform.focus`.
    #[default]
    Fill,
    /// Fit inside the frame with bars.
    Fit,
    /// Fit inside, with a blurred, scaled copy filling the bars.
    BlurFill,
    /// Stretch (rarely right).
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Screen,
    Multiply,
    Overlay,
    Add,
    Lighten,
    Darken,
    SoftLight,
}

/// Visual and audio effects. Each variant documents its parameters for agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// Primary color correction. All zero = neutral.
    ColorGrade {
        /// Stops, -3..3.
        #[serde(default)]
        exposure: f64,
        /// -1..1.
        #[serde(default)]
        contrast: f64,
        /// -1..1 (−1 = monochrome).
        #[serde(default)]
        saturation: f64,
        /// Warm/cool, -1..1.
        #[serde(default)]
        temperature: f64,
        /// Green/magenta, -1..1.
        #[serde(default)]
        tint: f64,
        /// Shadows lift, -1..1.
        #[serde(default)]
        lift: f64,
        /// Midtones gamma, -1..1.
        #[serde(default)]
        gamma: f64,
        /// Highlights gain, -1..1.
        #[serde(default)]
        gain: f64,
    },
    /// A built-in look by name (see `fx.list_looks`).
    Look {
        name: String,
        /// 0..1.
        #[serde(default = "one")]
        strength: f64,
    },
    /// A .cube 3D LUT file.
    Lut {
        path: String,
    },
    Blur {
        radius: f64,
    },
    Sharpen {
        amount: f64,
    },
    Vignette {
        strength: f64,
    },
    FilmGrain {
        amount: f64,
    },
    ChromaKey {
        color: String,
        #[serde(default = "default_similarity")]
        similarity: f64,
        #[serde(default = "default_blend")]
        blend: f64,
    },
    /// Letterbox bars to a cinematic ratio, e.g. 2.39.
    Letterbox {
        ratio: f64,
    },
    /// Slow push-in / pull-out ("Ken Burns"). Scales from `from` to `to` over the clip.
    Zoom {
        from: f64,
        to: f64,
        #[serde(default)]
        easing: Easing,
    },
    /// Camera-shake style jitter for impact moments.
    Shake {
        intensity: f64,
    },
    /// RGB split / glitch accent.
    Glitch {
        intensity: f64,
    },
    /// Audio: EQ preset ("voice_clarity", "warm", "telephone", "bass_cut").
    AudioEq {
        preset: String,
    },
    /// Audio: noise reduction strength 0..1.
    Denoise {
        strength: f64,
    },
}

fn default_similarity() -> f64 {
    0.15
}
fn default_blend() -> f64 {
    0.05
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    #[default]
    EaseInOut,
    EaseIn,
    EaseOut,
}

/// Animates a clip property over time (seconds relative to clip start).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Keyframe {
    /// "x", "y", "scale", "rotation", "opacity", "gain_db".
    pub property: String,
    pub time: Rational,
    pub value: f64,
    #[serde(default)]
    pub easing: Easing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Transition {
    /// See `transition.list`: dissolve, fade_black, fade_white, wipe_left,
    /// wipe_right, slide_left, slide_up, push_left, zoom_in, circle_open,
    /// whip_left, whip_right, pixelize, radial, smooth_left, glitch.
    pub kind: String,
    pub duration: Rational,
}

/// Text and title clip content and look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TextSpec {
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TextStyle {
    pub font: String,
    /// Size as a fraction of frame height (0.06 = 6%).
    pub size: f64,
    pub color: String,
    #[serde(default)]
    pub outline_color: Option<String>,
    #[serde(default)]
    pub outline: f64,
    #[serde(default)]
    pub shadow: f64,
    /// Background box color with alpha, `#RRGGBBAA`.
    #[serde(default)]
    pub box_color: Option<String>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub uppercase: bool,
    /// Letter spacing in px at 1080p.
    #[serde(default)]
    pub tracking: f64,
    pub position: TextPosition,
    /// In and out animation.
    #[serde(default)]
    pub animation: TextAnimation,
    /// Highlight color for the active word (captions).
    #[serde(default)]
    pub highlight_color: Option<String>,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: "Inter".into(),
            size: 0.065,
            color: "#FFFFFF".into(),
            outline_color: Some("#000000".into()),
            outline: 3.0,
            shadow: 1.0,
            box_color: None,
            bold: true,
            italic: false,
            uppercase: false,
            tracking: 0.0,
            position: TextPosition::Center,
            animation: TextAnimation::Fade,
            highlight_color: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextPosition {
    Top,
    #[default]
    Center,
    Bottom,
    /// Lower third, left aligned, inside title-safe.
    LowerThird,
    /// Captions zone for vertical video (above platform UI).
    CaptionSafe,
    /// Explicit position as frame fractions of the text anchor (center).
    Custom {
        x: f64,
        y: f64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextAnimation {
    None,
    #[default]
    Fade,
    Pop,
    SlideUp,
    Typewriter,
    Blur,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Marker {
    pub id: Id,
    pub time: Rational,
    pub label: String,
    #[serde(default)]
    pub color: Option<String>,
}

/// A word with timing, from a transcript (times are timeline times).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Word {
    pub text: String,
    pub start: Rational,
    pub end: Rational,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptionTrack {
    pub id: Id,
    pub name: String,
    pub words: Vec<Word>,
    pub style: CaptionStyle,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptionStyle {
    /// "karaoke" (active word highlighted), "pop" (one word at a time),
    /// "phrase" (plain lines), "bold_box" (boxed phrases), "keyword" (the key
    /// word coloured), "layered" (key word big, in serif), "typewriter",
    /// "flip" (words flip in), "burst" (the line flies apart at its end).
    pub preset: String,
    pub text: TextStyle,
    /// Max characters per line.
    pub max_chars: u32,
    /// Max lines per caption page.
    pub max_lines: u32,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        CaptionStyle {
            preset: "karaoke".into(),
            text: TextStyle {
                size: 0.055,
                position: TextPosition::CaptionSafe,
                uppercase: true,
                highlight_color: Some("#FFD84D".into()),
                animation: TextAnimation::Pop,
                ..TextStyle::default()
            },
            max_chars: 22,
            max_lines: 2,
        }
    }
}

impl Project {
    pub fn new(name: impl Into<String>, settings: Settings) -> Self {
        Project {
            schema_version: SCHEMA_VERSION,
            id: new_id("prj"),
            name: name.into(),
            settings,
            assets: BTreeMap::new(),
            tracks: vec![
                Track::new(TrackKind::Video, "Main"),
                Track::new(TrackKind::Text, "Titles"),
                Track::new(TrackKind::Audio, "Music"),
            ],
            markers: vec![],
            captions: vec![],
            plan: None,
            brief: None,
            metadata: BTreeMap::new(),
        }
    }

    /// Total length: the end of the last clip or caption.
    pub fn duration(&self) -> Rational {
        let t = self
            .tracks
            .iter()
            .map(|t| t.end())
            .max()
            .unwrap_or(Rational::ZERO);
        let c = self
            .captions
            .iter()
            .flat_map(|c| c.words.last())
            .map(|w| w.end)
            .max()
            .unwrap_or(Rational::ZERO);
        t.max(c)
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn track_mut(&mut self, id: &str) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }
    /// Find a clip and the index of its track.
    pub fn find_clip(&self, clip_id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(ti, t)| {
            t.clips
                .iter()
                .position(|c| c.id == clip_id)
                .map(|ci| (ti, ci))
        })
    }
    pub fn clip(&self, clip_id: &str) -> Option<&Clip> {
        self.find_clip(clip_id)
            .map(|(t, c)| &self.tracks[t].clips[c])
    }
    /// The main storyline: first video track.
    pub fn main_track(&self) -> Option<&Track> {
        self.tracks.iter().find(|t| t.kind == TrackKind::Video)
    }
    pub fn first_track_of(&self, kind: TrackKind) -> Option<&Track> {
        self.tracks.iter().find(|t| t.kind == kind)
    }

    /// Stable content hash (sha256 of the JSON). Same project, same hash: every
    /// map in the model is a `BTreeMap` and struct fields keep their order.
    pub fn content_hash(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = std::io::BufWriter::with_capacity(16 * 1024, Sha256::new());
        serde_json::to_writer(&mut h, self).expect("project serializes");
        let h = h.into_inner().expect("hashing cannot fail");
        hex::encode(h.finalize())
    }

    /// Cut points on the main track (clip boundaries), sorted.
    pub fn cut_points(&self) -> Vec<Rational> {
        let mut v: Vec<Rational> = self
            .main_track()
            .map(|t| t.clips.iter().map(|c| c.start).collect())
            .unwrap_or_default();
        v.sort();
        v.dedup();
        v
    }
}
