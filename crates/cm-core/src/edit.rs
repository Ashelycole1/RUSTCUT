//! High-level editing verbs (split, ripple delete, trim, roll, slip, slide,
//! speed...). Each builds an [`Operation`] from the current project; nothing
//! here mutates state directly.

use crate::model::*;
use crate::ops::{OpError, OpResult, Operation};
use crate::time::Rational;

fn clip_and_track(p: &Project, clip_id: &str) -> OpResult<(Track, Clip)> {
    let (ti, ci) = p
        .find_clip(clip_id)
        .ok_or_else(|| OpError::NoClip(clip_id.into()))?;
    Ok((p.tracks[ti].clone(), p.tracks[ti].clips[ci].clone()))
}

/// Split a clip at timeline time `at` into two adjacent clips. Returns the op
/// and the id of the new right-hand clip.
pub fn split(p: &Project, clip_id: &str, at: Rational) -> OpResult<(Operation, Id)> {
    let (_, c) = clip_and_track(p, clip_id)?;
    let at = at.snap_to_frame(p.settings.fps);
    if at <= c.start || at >= c.end() {
        return Err(OpError::Invalid(format!(
            "split point {} is outside clip '{}' ({}..{}). Pick a time inside the clip.",
            at.ff(),
            c.id,
            c.start.ff(),
            c.end().ff()
        )));
    }
    let mut left = c.clone();
    left.duration = at - c.start;
    left.fade_out = Rational::ZERO;
    let mut right = c.clone();
    right.id = new_id("clip");
    right.start = at;
    right.duration = c.end() - at;
    right.transition_in = None;
    right.fade_in = Rational::ZERO;
    if let ClipSource::Media {
        asset_id,
        source_in,
    } = &c.source
    {
        right.source = ClipSource::Media {
            asset_id: asset_id.clone(),
            source_in: *source_in + left.duration * speed_rational(c.speed),
        };
    }
    // Keyframes are relative to clip start: shift the right half's copy.
    right.keyframes = c
        .keyframes
        .iter()
        .filter(|k| k.time >= left.duration)
        .map(|k| Keyframe {
            time: k.time - left.duration,
            ..k.clone()
        })
        .collect();
    left.keyframes.retain(|k| k.time <= left.duration);
    let rid = right.id.clone();
    let (ti, _) = p.find_clip(clip_id).unwrap();
    Ok((
        Operation::Batch {
            label: format!("split at {}", at.timecode()),
            ops: vec![
                Operation::UpdateClip { clip: left },
                Operation::InsertClip {
                    track_id: p.tracks[ti].id.clone(),
                    clip: right,
                },
            ],
        },
        rid,
    ))
}

/// Shift every clip on `track` starting at or after `from` by `delta`.
fn shift_after(track: &Track, from: Rational, delta: Rational, skip: &str) -> Vec<Operation> {
    let mut clips: Vec<&Clip> = track
        .clips
        .iter()
        .filter(|c| c.id != skip && c.start >= from)
        .collect();
    // Move in an order that never creates a transient overlap.
    if delta.is_positive() {
        clips.sort_by_key(|c| std::cmp::Reverse(c.start));
    } else {
        clips.sort_by_key(|c| c.start);
    }
    clips
        .into_iter()
        .map(|c| {
            let mut n = c.clone();
            n.start = (c.start + delta).max(Rational::ZERO);
            Operation::UpdateClip { clip: n }
        })
        .collect()
}

/// Remove a clip and close the gap it leaves on its track.
pub fn ripple_delete(p: &Project, clip_id: &str) -> OpResult<Operation> {
    let (t, c) = clip_and_track(p, clip_id)?;
    let mut ops = vec![Operation::RemoveClip {
        clip_id: c.id.clone(),
    }];
    ops.extend(shift_after(&t, c.end(), -c.duration, &c.id));
    Ok(Operation::Batch {
        label: "ripple delete".into(),
        ops,
    })
}

/// Insert a clip at `clip.start`, pushing later clips right to make room.
pub fn ripple_insert(p: &Project, track_id: &str, clip: Clip) -> OpResult<Operation> {
    let t = p
        .track(track_id)
        .ok_or_else(|| OpError::NoTrack(track_id.into()))?
        .clone();
    let mut ops = vec![];
    let mut clip = clip;
    // If inserting inside an existing clip, split it first.
    if let Some(inside) = t
        .clips
        .iter()
        .find(|c| c.start < clip.start && c.end() > clip.start)
    {
        let (split_op, _) = split(p, &inside.id, clip.start)?;
        let mut p2 = p.clone();
        split_op.apply(&mut p2)?;
        let t2 = p2.track(track_id).unwrap().clone();
        ops.push(split_op);
        ops.extend(shift_after(&t2, clip.start, clip.duration, &clip.id));
    } else {
        ops.extend(shift_after(&t, clip.start, clip.duration, &clip.id));
    }
    clip.start = clip.start.max(Rational::ZERO);
    ops.push(Operation::InsertClip {
        track_id: track_id.into(),
        clip,
    });
    Ok(Operation::Batch {
        label: "ripple insert".into(),
        ops,
    })
}

/// Append a clip at the end of a track.
pub fn append(p: &Project, track_id: &str, mut clip: Clip) -> OpResult<Operation> {
    let t = p
        .track(track_id)
        .ok_or_else(|| OpError::NoTrack(track_id.into()))?;
    clip.start = t.end();
    Ok(Operation::InsertClip {
        track_id: track_id.into(),
        clip,
    })
}

/// Trim the head: move the in point by `delta` (positive = shorter). With
/// `ripple`, later clips shift to keep the track gapless.
pub fn trim_start(
    p: &Project,
    clip_id: &str,
    delta: Rational,
    ripple: bool,
) -> OpResult<Operation> {
    let (t, c) = clip_and_track(p, clip_id)?;
    // Snap the edge the trim produces, not the distance: an off-grid in point
    // then lands on a frame instead of a sub-frame correction rounding to zero.
    let delta = (c.start + delta).snap_to_frame(p.settings.fps) - c.start;
    if delta >= c.duration {
        return Err(OpError::Invalid(
            "trim would remove the whole clip; use timeline.delete".into(),
        ));
    }
    let mut n = c.clone();
    let src_delta = delta * speed_rational(c.speed);
    if let ClipSource::Media {
        asset_id,
        source_in,
    } = &c.source
    {
        let ni = *source_in + src_delta;
        if ni.is_negative() {
            return Err(OpError::Invalid(format!(
                "only {}s of media before this clip's in point",
                source_in.ff()
            )));
        }
        n.source = ClipSource::Media {
            asset_id: asset_id.clone(),
            source_in: ni,
        };
    }
    n.duration = c.duration - delta;
    let mut ops = vec![];
    if ripple {
        n.start = c.start;
        ops.push(Operation::UpdateClip { clip: n });
        ops.extend(shift_after(&t, c.end(), -delta, &c.id));
    } else {
        n.start = c.start + delta;
        ops.push(Operation::UpdateClip { clip: n });
    }
    Ok(Operation::Batch {
        label: "trim start".into(),
        ops,
    })
}

/// Trim the tail by `delta` (positive = shorter).
pub fn trim_end(p: &Project, clip_id: &str, delta: Rational, ripple: bool) -> OpResult<Operation> {
    let (t, c) = clip_and_track(p, clip_id)?;
    let delta = c.end() - (c.end() - delta).snap_to_frame(p.settings.fps);
    if delta >= c.duration {
        return Err(OpError::Invalid(
            "trim would remove the whole clip; use timeline.delete".into(),
        ));
    }
    let mut n = c.clone();
    n.duration = c.duration - delta;
    let mut ops = vec![];
    if ripple && delta.is_negative() {
        // Extending: push later clips first.
        ops.extend(shift_after(&t, c.end(), -delta, &c.id));
        ops.push(Operation::UpdateClip { clip: n });
    } else {
        ops.push(Operation::UpdateClip { clip: n });
        if ripple {
            ops.extend(shift_after(&t, c.end(), -delta, &c.id));
        }
    }
    Ok(Operation::Batch {
        label: "trim end".into(),
        ops,
    })
}

/// Roll edit: move the cut between `left_id` and the clip right after it by
/// `delta`, lengthening one and shortening the other. Track length unchanged.
pub fn roll(p: &Project, left_id: &str, delta: Rational) -> OpResult<Operation> {
    let (t, l) = clip_and_track(p, left_id)?;
    let r = t
        .clips
        .iter()
        .find(|c| c.start == l.end())
        .ok_or_else(|| OpError::Invalid("roll needs a clip directly after this one".into()))?
        .clone();
    let delta = delta.snap_to_frame(p.settings.fps);
    let mut nl = l.clone();
    nl.duration = l.duration + delta;
    let mut nr = r.clone();
    nr.start = r.start + delta;
    nr.duration = r.duration - delta;
    if let ClipSource::Media {
        asset_id,
        source_in,
    } = &r.source
    {
        nr.source = ClipSource::Media {
            asset_id: asset_id.clone(),
            source_in: *source_in + delta * speed_rational(r.speed),
        };
    }
    let ops = if delta.is_positive() {
        vec![
            Operation::UpdateClip { clip: nr },
            Operation::UpdateClip { clip: nl },
        ]
    } else {
        vec![
            Operation::UpdateClip { clip: nl },
            Operation::UpdateClip { clip: nr },
        ]
    };
    Ok(Operation::Batch {
        label: "roll edit".into(),
        ops,
    })
}

/// Slip: change which part of the source plays, keeping position and length.
pub fn slip(p: &Project, clip_id: &str, delta: Rational) -> OpResult<Operation> {
    let (_, c) = clip_and_track(p, clip_id)?;
    let mut n = c.clone();
    match &c.source {
        ClipSource::Media {
            asset_id,
            source_in,
        } => {
            n.source = ClipSource::Media {
                asset_id: asset_id.clone(),
                source_in: (*source_in + delta).max(Rational::ZERO),
            };
        }
        _ => return Err(OpError::Invalid("slip only applies to media clips".into())),
    }
    Ok(Operation::UpdateClip { clip: n })
}

/// Slide: move a clip in time, trimming its neighbours so nothing else moves.
pub fn slide(p: &Project, clip_id: &str, delta: Rational) -> OpResult<Operation> {
    let (t, c) = clip_and_track(p, clip_id)?;
    let delta = delta.snap_to_frame(p.settings.fps);
    let prev = t.clips.iter().find(|x| x.end() == c.start).cloned();
    let next = t.clips.iter().find(|x| x.start == c.end()).cloned();
    let prev_op = prev.map(|prev| {
        let mut np = prev.clone();
        np.duration = prev.duration + delta;
        Operation::UpdateClip { clip: np }
    });
    let next_op = next.map(|next| {
        let mut nn = next.clone();
        nn.start = next.start + delta;
        nn.duration = next.duration - delta;
        if let ClipSource::Media {
            asset_id,
            source_in,
        } = &next.source
        {
            nn.source = ClipSource::Media {
                asset_id: asset_id.clone(),
                source_in: *source_in + delta * speed_rational(next.speed),
            };
        }
        Operation::UpdateClip { clip: nn }
    });
    let mut moved = c.clone();
    moved.start = c.start + delta;
    let moved_op = Operation::UpdateClip { clip: moved };
    // Order so no step creates a transient overlap.
    let ops: Vec<Operation> = if delta.is_positive() {
        next_op
            .into_iter()
            .chain(std::iter::once(moved_op))
            .chain(prev_op)
            .collect()
    } else {
        prev_op
            .into_iter()
            .chain(std::iter::once(moved_op))
            .chain(next_op)
            .collect()
    };
    Ok(Operation::Batch {
        label: "slide".into(),
        ops,
    })
}

/// Change speed keeping the same source range; the clip's timeline length
/// changes. With `ripple`, later clips follow.
pub fn set_speed(p: &Project, clip_id: &str, speed: f64, ripple: bool) -> OpResult<Operation> {
    let (t, c) = clip_and_track(p, clip_id)?;
    if !(0.05..=100.0).contains(&speed) {
        return Err(OpError::Invalid("speed must be within 0.05..100".into()));
    }
    let src = c.source_duration();
    let mut n = c.clone();
    n.speed = speed;
    n.duration = (src * speed_rational(speed).recip())
        .snap_to_frame(p.settings.fps)
        .max(Rational::from_frames(1, p.settings.fps));
    let delta = n.duration - c.duration;
    let mut ops = vec![];
    if ripple {
        if delta.is_positive() {
            ops.extend(shift_after(&t, c.end(), delta, &c.id));
            ops.push(Operation::UpdateClip { clip: n });
        } else {
            ops.push(Operation::UpdateClip { clip: n });
            ops.extend(shift_after(&t, c.end(), delta, &c.id));
        }
    } else {
        ops.push(Operation::UpdateClip { clip: n });
    }
    Ok(Operation::Batch {
        label: format!("speed {speed}x"),
        ops,
    })
}

/// Remove all gaps on a track by sliding clips left.
pub fn close_gaps(p: &Project, track_id: &str) -> OpResult<Operation> {
    let t = p
        .track(track_id)
        .ok_or_else(|| OpError::NoTrack(track_id.into()))?;
    let mut cursor = Rational::ZERO;
    let mut ops = vec![];
    for c in &t.clips {
        if c.start != cursor {
            let mut n = c.clone();
            n.start = cursor;
            ops.push(Operation::UpdateClip { clip: n });
        }
        cursor = cursor + c.duration;
    }
    Ok(Operation::Batch {
        label: "close gaps".into(),
        ops,
    })
}

/// Remove time ranges (timeline times) from every unlocked track, rippling
/// later material left. Used for silence and filler-word removal.
pub fn remove_ranges(p: &Project, ranges: &[(Rational, Rational)]) -> OpResult<Operation> {
    let mut work = p.clone();
    let mut all = vec![];
    // Process from the end so earlier times stay valid.
    let mut rs: Vec<(Rational, Rational)> = ranges.iter().copied().filter(|(a, b)| b > a).collect();
    rs.sort_by_key(|r| std::cmp::Reverse(r.0));
    for (a, b) in rs {
        let a = a.snap_to_frame(work.settings.fps);
        let b = b.snap_to_frame(work.settings.fps);
        if b <= a {
            continue;
        }
        for ti in 0..work.tracks.len() {
            if work.tracks[ti].locked {
                continue;
            }
            // Split clips that straddle a or b.
            for cut in [b, a] {
                let tr = work.tracks[ti].clone();
                if let Some(c) = tr.clips.iter().find(|c| c.start < cut && c.end() > cut) {
                    let (op, _) = split(&work, &c.id, cut)?;
                    op.apply(&mut work)?;
                    all.push(op);
                }
            }
            let tr = work.tracks[ti].clone();
            let inside: Vec<Clip> = tr
                .clips
                .iter()
                .filter(|c| c.start >= a && c.end() <= b)
                .cloned()
                .collect();
            for c in inside {
                let op = Operation::RemoveClip {
                    clip_id: c.id.clone(),
                };
                op.apply(&mut work)?;
                all.push(op);
            }
            let tr = work.tracks[ti].clone();
            for op in shift_after(&tr, b, a - b, "") {
                op.apply(&mut work)?;
                all.push(op);
            }
        }
        // Captions: drop words inside, shift later words.
        for ci in 0..work.captions.len() {
            let mut cap = work.captions[ci].clone();
            cap.words.retain(|w| !(w.start >= a && w.end <= b));
            for w in cap.words.iter_mut() {
                if w.start >= b {
                    w.start = w.start - (b - a);
                    w.end = w.end - (b - a);
                }
            }
            let op = Operation::SetCaptions { captions: cap };
            op.apply(&mut work)?;
            all.push(op);
        }
    }
    Ok(Operation::Batch {
        label: format!("remove {} ranges", ranges.len()),
        ops: all,
    })
}
