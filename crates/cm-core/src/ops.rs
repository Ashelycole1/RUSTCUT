//! Operations: the only way to change a project. Each one is serializable,
//! validated, and returns its exact inverse when applied, so undo/redo and
//! replay are free and the agent can never leave the project half-edited.

use crate::model::*;
use crate::time::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum OpError {
    #[error("no clip with id '{0}'. Call project.inspect to list clip ids.")]
    NoClip(String),
    #[error("no track with id '{0}'. Call project.inspect to list track ids.")]
    NoTrack(String),
    #[error("no asset with id '{0}'. Import it first with assets.import.")]
    NoAsset(String),
    #[error("no marker with id '{0}'.")]
    NoMarker(String),
    #[error("track '{0}' is locked. Unlock it with timeline.set_track first.")]
    Locked(String),
    #[error("clip '{clip}' would overlap clip '{other}' on track '{track}' ({start}..{end}). Use ripple insert, pick another start, or put it on a new track.")]
    Overlap {
        clip: String,
        other: String,
        track: String,
        start: String,
        end: String,
    },
    #[error("invalid value: {0}")]
    Invalid(String),
    #[error("a {clip_kind} clip cannot go on a {track_kind} track. {hint}")]
    WrongTrack {
        clip_kind: String,
        track_kind: String,
        hint: String,
    },
}

pub type OpResult<T> = Result<T, OpError>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    AddAsset {
        asset: Asset,
    },
    RemoveAsset {
        asset_id: Id,
    },
    UpdateAsset {
        asset: Asset,
    },
    AddTrack {
        track: Track,
        index: usize,
    },
    RemoveTrack {
        track_id: Id,
    },
    /// Replace a track's properties (name, mute, lock, gain, role). Clips untouched.
    UpdateTrack {
        track: Track,
    },
    InsertClip {
        track_id: Id,
        clip: Clip,
    },
    RemoveClip {
        clip_id: Id,
    },
    /// Replace a clip by id (trim, move in time, speed, effects, transform...).
    UpdateClip {
        clip: Clip,
    },
    /// Move a clip to another track (and time).
    MoveClip {
        clip_id: Id,
        track_id: Id,
        start: Rational,
    },
    SetSettings {
        settings: Settings,
    },
    SetPlan {
        plan: Option<String>,
    },
    SetBrief {
        brief: Option<Brief>,
    },
    SetName {
        name: String,
    },
    AddMarker {
        marker: Marker,
    },
    RemoveMarker {
        marker_id: Id,
    },
    SetCaptions {
        captions: CaptionTrack,
    },
    RemoveCaptions {
        captions_id: Id,
    },
    SetMetadata {
        key: String,
        value: Option<String>,
    },
    /// Several operations applied atomically, labelled for history.
    Batch {
        label: String,
        ops: Vec<Operation>,
    },
}

fn clip_kind(c: &Clip, project: &Project) -> &'static str {
    match &c.source {
        ClipSource::Text(_) => "text",
        ClipSource::Color { .. } => "color",
        ClipSource::Media { asset_id, .. } => match project.assets.get(asset_id).map(|a| a.kind) {
            Some(AssetKind::Audio) => "audio",
            Some(AssetKind::Image) => "image",
            _ => "video",
        },
    }
}

fn check_compat(project: &Project, track: &Track, clip: &Clip) -> OpResult<()> {
    let ck = clip_kind(clip, project);
    let ok = match track.kind {
        TrackKind::Audio => ck == "audio" || ck == "video",
        TrackKind::Text => ck == "text",
        TrackKind::Video | TrackKind::Overlay => ck != "audio",
    };
    if ok {
        Ok(())
    } else {
        Err(OpError::WrongTrack {
            clip_kind: ck.into(),
            track_kind: format!("{:?}", track.kind).to_lowercase(),
            hint: match ck {
                "audio" => "Put audio on an audio track.".into(),
                "text" => "Put text on a text track (timeline.add_track kind=text).".into(),
                _ => "Put pictures on a video or overlay track.".into(),
            },
        })
    }
}

pub(crate) fn validate_clip(project: &Project, clip: &Clip) -> OpResult<()> {
    if !clip.duration.is_positive() {
        return Err(OpError::Invalid(format!(
            "clip '{}' duration must be > 0 (got {})",
            clip.id,
            clip.duration.ff()
        )));
    }
    if clip.start.is_negative() {
        return Err(OpError::Invalid(format!(
            "clip '{}' start must be >= 0",
            clip.id
        )));
    }
    if !(clip.speed.is_finite() && clip.speed >= 0.05 && clip.speed <= 100.0) {
        return Err(OpError::Invalid(format!(
            "speed {} out of range 0.05..100",
            clip.speed
        )));
    }
    if !(0.0..=1.0).contains(&clip.opacity) {
        return Err(OpError::Invalid("opacity must be within 0..1".into()));
    }
    if let ClipSource::Media {
        asset_id,
        source_in,
    } = &clip.source
    {
        let a = project
            .assets
            .get(asset_id)
            .ok_or_else(|| OpError::NoAsset(asset_id.clone()))?;
        if source_in.is_negative() {
            return Err(OpError::Invalid("source_in must be >= 0".into()));
        }
        if let (Some(d), AssetKind::Video | AssetKind::Audio) = (a.duration, a.kind) {
            // Allow 2 frames of slack for container rounding.
            let slack = Rational::new(1, 15);
            if clip.source_out() > d + slack {
                return Err(OpError::Invalid(format!(
                    "clip '{}' reads source {}..{} but asset '{}' is only {}s long. Shorten the clip or lower the speed.",
                    clip.id,
                    clip.source_in().ff(),
                    clip.source_out().ff(),
                    a.name,
                    d.ff()
                )));
            }
        }
    }
    if let Some(tr) = &clip.transition_in {
        if !tr.duration.is_positive() || tr.duration > clip.duration {
            return Err(OpError::Invalid(
                "transition duration must be > 0 and no longer than the clip".into(),
            ));
        }
    }
    Ok(())
}

fn check_overlap(track: &Track, clip: &Clip) -> OpResult<()> {
    for other in &track.clips {
        if other.id == clip.id {
            continue;
        }
        if clip.start < other.end() && other.start < clip.end() {
            return Err(OpError::Overlap {
                clip: clip.id.clone(),
                other: other.id.clone(),
                track: track.id.clone(),
                start: other.start.ff(),
                end: other.end().ff(),
            });
        }
    }
    Ok(())
}

/// What a batch can change, copied before it runs so a failure restores it
/// exactly. Assets carry transcripts and shot scores, far more data than the
/// edit itself, so they are put back from the inverse operations instead.
#[derive(Default)]
struct Before {
    tracks: Option<Vec<Track>>,
    captions: Option<Vec<CaptionTrack>>,
    rest: Option<Rest>,
}

struct Rest {
    settings: Settings,
    markers: Vec<Marker>,
    plan: Option<String>,
    brief: Option<Brief>,
    name: String,
    metadata: std::collections::BTreeMap<String, String>,
}

impl Before {
    fn of(p: &Project, ops: &[Operation], nested: bool) -> Self {
        let mut b = Before::default();
        if !nested {
            b.copy(p, ops);
        }
        b
    }

    fn copy(&mut self, p: &Project, ops: &[Operation]) {
        use Operation::*;
        for op in ops {
            match op {
                AddAsset { .. } | RemoveAsset { .. } | UpdateAsset { .. } => {}
                AddTrack { .. }
                | RemoveTrack { .. }
                | UpdateTrack { .. }
                | InsertClip { .. }
                | RemoveClip { .. }
                | UpdateClip { .. }
                | MoveClip { .. } => {
                    self.tracks.get_or_insert_with(|| p.tracks.clone());
                }
                SetCaptions { .. } | RemoveCaptions { .. } => {
                    self.captions.get_or_insert_with(|| p.captions.clone());
                }
                SetSettings { .. }
                | SetPlan { .. }
                | SetBrief { .. }
                | SetName { .. }
                | AddMarker { .. }
                | RemoveMarker { .. }
                | SetMetadata { .. } => {
                    self.rest.get_or_insert_with(|| Rest {
                        settings: p.settings.clone(),
                        markers: p.markers.clone(),
                        plan: p.plan.clone(),
                        brief: p.brief.clone(),
                        name: p.name.clone(),
                        metadata: p.metadata.clone(),
                    });
                }
                Batch { ops, .. } => self.copy(p, ops),
            }
        }
    }

    fn restore(self, p: &mut Project) {
        if let Some(t) = self.tracks {
            p.tracks = t;
        }
        if let Some(c) = self.captions {
            p.captions = c;
        }
        if let Some(r) = self.rest {
            p.settings = r.settings;
            p.markers = r.markers;
            p.plan = r.plan;
            p.brief = r.brief;
            p.name = r.name;
            p.metadata = r.metadata;
        }
    }
}

/// Put assets back from the inverse of an operation that was applied. Always
/// possible: the asset map has no order and no other state depends on it here.
fn undo_assets(p: &mut Project, inverse: &Operation) {
    match inverse {
        Operation::RemoveAsset { asset_id } => {
            p.assets.remove(asset_id);
        }
        Operation::AddAsset { asset } | Operation::UpdateAsset { asset } => {
            p.assets.insert(asset.id.clone(), asset.clone());
        }
        // Inverses inside a batch are already in undo order.
        Operation::Batch { ops, .. } => ops.iter().for_each(|o| undo_assets(p, o)),
        _ => {}
    }
}

impl Operation {
    /// Apply to `project`. On success returns the inverse operation. On error
    /// the project is unchanged (batches roll back).
    pub fn apply(&self, p: &mut Project) -> OpResult<Operation> {
        self.apply_in(p, false)
    }

    /// `nested`: an enclosing batch puts everything but the assets back when
    /// this fails, so an inner batch keeps no copy of its own.
    fn apply_in(&self, p: &mut Project, nested: bool) -> OpResult<Operation> {
        use Operation::*;
        Ok(match self {
            AddAsset { asset } => {
                if p.assets.contains_key(&asset.id) {
                    return Err(OpError::Invalid(format!(
                        "asset id '{}' already exists",
                        asset.id
                    )));
                }
                p.assets.insert(asset.id.clone(), asset.clone());
                RemoveAsset {
                    asset_id: asset.id.clone(),
                }
            }
            RemoveAsset { asset_id } => {
                let used = p
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .any(|c| c.asset_id() == Some(asset_id.as_str()));
                if used {
                    return Err(OpError::Invalid(format!(
                        "asset '{asset_id}' is used on the timeline; remove its clips first"
                    )));
                }
                let a = p
                    .assets
                    .remove(asset_id)
                    .ok_or_else(|| OpError::NoAsset(asset_id.clone()))?;
                AddAsset { asset: a }
            }
            UpdateAsset { asset } => {
                let old = p
                    .assets
                    .get_mut(&asset.id)
                    .ok_or_else(|| OpError::NoAsset(asset.id.clone()))?;
                let prev = std::mem::replace(old, asset.clone());
                UpdateAsset { asset: prev }
            }
            AddTrack { track, index } => {
                if p.track(&track.id).is_some() {
                    return Err(OpError::Invalid(format!(
                        "track id '{}' already exists",
                        track.id
                    )));
                }
                let i = (*index).min(p.tracks.len());
                p.tracks.insert(i, track.clone());
                RemoveTrack {
                    track_id: track.id.clone(),
                }
            }
            RemoveTrack { track_id } => {
                let i = p
                    .tracks
                    .iter()
                    .position(|t| &t.id == track_id)
                    .ok_or_else(|| OpError::NoTrack(track_id.clone()))?;
                let t = p.tracks.remove(i);
                AddTrack { track: t, index: i }
            }
            UpdateTrack { track } => {
                let t = p
                    .track_mut(&track.id)
                    .ok_or_else(|| OpError::NoTrack(track.id.clone()))?;
                let mut new_t = track.clone();
                new_t.clips = std::mem::take(&mut t.clips);
                let mut prev = std::mem::replace(t, new_t);
                prev.clips = vec![];
                UpdateTrack { track: prev }
            }
            InsertClip { track_id, clip } => {
                validate_clip(p, clip)?;
                if p.clip(&clip.id).is_some() {
                    return Err(OpError::Invalid(format!(
                        "clip id '{}' already exists",
                        clip.id
                    )));
                }
                let ti = p
                    .tracks
                    .iter()
                    .position(|t| &t.id == track_id)
                    .ok_or_else(|| OpError::NoTrack(track_id.clone()))?;
                if p.tracks[ti].locked {
                    return Err(OpError::Locked(track_id.clone()));
                }
                check_compat(p, &p.tracks[ti], clip)?;
                check_overlap(&p.tracks[ti], clip)?;
                let t = &mut p.tracks[ti];
                t.clips.push(clip.clone());
                t.sort();
                RemoveClip {
                    clip_id: clip.id.clone(),
                }
            }
            RemoveClip { clip_id } => {
                let (ti, ci) = p
                    .find_clip(clip_id)
                    .ok_or_else(|| OpError::NoClip(clip_id.clone()))?;
                if p.tracks[ti].locked {
                    return Err(OpError::Locked(p.tracks[ti].id.clone()));
                }
                let c = p.tracks[ti].clips.remove(ci);
                InsertClip {
                    track_id: p.tracks[ti].id.clone(),
                    clip: c,
                }
            }
            UpdateClip { clip } => {
                validate_clip(p, clip)?;
                let (ti, ci) = p
                    .find_clip(&clip.id)
                    .ok_or_else(|| OpError::NoClip(clip.id.clone()))?;
                if p.tracks[ti].locked {
                    return Err(OpError::Locked(p.tracks[ti].id.clone()));
                }
                check_compat(p, &p.tracks[ti], clip)?;
                check_overlap(&p.tracks[ti], clip)?;
                let prev = std::mem::replace(&mut p.tracks[ti].clips[ci], clip.clone());
                p.tracks[ti].sort();
                UpdateClip { clip: prev }
            }
            MoveClip {
                clip_id,
                track_id,
                start,
            } => {
                let (ti, ci) = p
                    .find_clip(clip_id)
                    .ok_or_else(|| OpError::NoClip(clip_id.clone()))?;
                let from_track = p.tracks[ti].id.clone();
                let old_start = p.tracks[ti].clips[ci].start;
                let mut clip = p.tracks[ti].clips[ci].clone();
                clip.start = *start;
                let dest = p
                    .tracks
                    .iter()
                    .position(|t| &t.id == track_id)
                    .ok_or_else(|| OpError::NoTrack(track_id.clone()))?;
                if p.tracks[dest].locked || p.tracks[ti].locked {
                    return Err(OpError::Locked(track_id.clone()));
                }
                validate_clip(p, &clip)?;
                check_compat(p, &p.tracks[dest], &clip)?;
                check_overlap(&p.tracks[dest], &clip)?;
                p.tracks[ti].clips.remove(ci);
                p.tracks[dest].clips.push(clip);
                p.tracks[dest].sort();
                MoveClip {
                    clip_id: clip_id.clone(),
                    track_id: from_track,
                    start: old_start,
                }
            }
            SetSettings { settings } => {
                if settings.width < 16
                    || settings.height < 16
                    || settings.width % 2 == 1
                    || settings.height % 2 == 1
                {
                    return Err(OpError::Invalid(
                        "width and height must be even and at least 16".into(),
                    ));
                }
                if !settings.fps.is_positive() {
                    return Err(OpError::Invalid("fps must be positive".into()));
                }
                SetSettings {
                    settings: std::mem::replace(&mut p.settings, settings.clone()),
                }
            }
            SetPlan { plan } => SetPlan {
                plan: std::mem::replace(&mut p.plan, plan.clone()),
            },
            SetBrief { brief } => SetBrief {
                brief: std::mem::replace(&mut p.brief, brief.clone()),
            },
            SetName { name } => SetName {
                name: std::mem::replace(&mut p.name, name.clone()),
            },
            AddMarker { marker } => {
                p.markers.push(marker.clone());
                p.markers.sort_by_key(|m| m.time);
                RemoveMarker {
                    marker_id: marker.id.clone(),
                }
            }
            RemoveMarker { marker_id } => {
                let i = p
                    .markers
                    .iter()
                    .position(|m| &m.id == marker_id)
                    .ok_or_else(|| OpError::NoMarker(marker_id.clone()))?;
                AddMarker {
                    marker: p.markers.remove(i),
                }
            }
            SetCaptions { captions } => {
                if let Some(i) = p.captions.iter().position(|c| c.id == captions.id) {
                    SetCaptions {
                        captions: std::mem::replace(&mut p.captions[i], captions.clone()),
                    }
                } else {
                    p.captions.push(captions.clone());
                    RemoveCaptions {
                        captions_id: captions.id.clone(),
                    }
                }
            }
            RemoveCaptions { captions_id } => {
                let i = p
                    .captions
                    .iter()
                    .position(|c| &c.id == captions_id)
                    .ok_or_else(|| OpError::Invalid(format!("no captions '{captions_id}'")))?;
                SetCaptions {
                    captions: p.captions.remove(i),
                }
            }
            SetMetadata { key, value } => {
                let prev = match value {
                    Some(v) => p.metadata.insert(key.clone(), v.clone()),
                    None => p.metadata.remove(key),
                };
                SetMetadata {
                    key: key.clone(),
                    value: prev,
                }
            }
            Batch { label, ops } => {
                let before = Before::of(p, ops, nested);
                let mut inverses = Vec::with_capacity(ops.len());
                for op in ops {
                    match op.apply_in(p, true) {
                        Ok(inv) => inverses.push(inv),
                        Err(e) => {
                            inverses.iter().rev().for_each(|i| undo_assets(p, i));
                            before.restore(p);
                            return Err(e);
                        }
                    }
                }
                inverses.reverse();
                Batch {
                    label: label.clone(),
                    ops: inverses,
                }
            }
        })
    }

    /// Short human label for history lists.
    pub fn label(&self) -> String {
        use Operation::*;
        match self {
            Batch { label, .. } => label.clone(),
            AddAsset { asset } => format!("import {}", asset.name),
            InsertClip { .. } => "add clip".into(),
            RemoveClip { .. } => "remove clip".into(),
            UpdateClip { .. } => "edit clip".into(),
            MoveClip { .. } => "move clip".into(),
            other => format!("{:?}", std::mem::discriminant(other)).replace("Discriminant", "edit"),
        }
    }
}

/// One entry in the undo history.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub label: String,
    pub forward: Operation,
    pub inverse: Operation,
    pub at: String,
}

/// Undo/redo stacks plus the project they guard.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    pub undo: Vec<HistoryEntry>,
    pub redo: Vec<HistoryEntry>,
}

impl History {
    pub fn apply(&mut self, p: &mut Project, op: Operation) -> OpResult<()> {
        let inverse = op.apply(p)?;
        self.record(op, inverse);
        Ok(())
    }
    /// Add an operation that was already applied, as one undo step.
    pub fn record(&mut self, forward: Operation, inverse: Operation) {
        self.undo.push(HistoryEntry {
            label: forward.label(),
            forward,
            inverse,
            at: chrono::Utc::now().to_rfc3339(),
        });
        self.redo.clear();
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
    }
    pub fn undo(&mut self, p: &mut Project) -> OpResult<Option<String>> {
        let Some(e) = self.undo.pop() else {
            return Ok(None);
        };
        let inv = e.inverse.apply(p)?;
        let label = e.label.clone();
        self.redo.push(HistoryEntry { inverse: inv, ..e });
        Ok(Some(label))
    }
    pub fn redo(&mut self, p: &mut Project) -> OpResult<Option<String>> {
        let Some(e) = self.redo.pop() else {
            return Ok(None);
        };
        let inv = e.forward.apply(p)?;
        let label = e.label.clone();
        self.undo.push(HistoryEntry { inverse: inv, ..e });
        Ok(Some(label))
    }
}
