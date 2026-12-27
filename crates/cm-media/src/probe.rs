//! Media probing with ffprobe → a RustCut [`Asset`].

use crate::ffmpeg::{tools, MediaError, MediaResult};
use cm_core::{new_id, Asset, AssetKind, Rational};
use std::path::Path;
use std::process::Command;

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];

/// Whether the picture of `path` can carry transparency: a cut-out, say. Its
/// preview copy could not, so such a file is always read itself.
pub fn see_through(path: &Path) -> bool {
    let Ok(t) = tools() else { return false };
    Command::new(&t.ffprobe)
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=pix_fmt", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .is_ok_and(|o| {
            let pix = String::from_utf8_lossy(&o.stdout);
            [
                "yuva", "gbrap", "rgba", "argb", "bgra", "abgr", "ya8", "ya16",
            ]
            .iter()
            .any(|a| pix.trim().starts_with(a))
        })
}

/// Inspect a file and describe it as an asset (not yet added to a project).
pub fn probe(path: &Path) -> MediaResult<Asset> {
    let t = tools()?;
    if !path.is_file() {
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            reason: "file does not exist".into(),
        });
    }
    let out = Command::new(&t.ffprobe)
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(path)
        .output()?;
    if !out.status.success() {
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            reason: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| MediaError::Other(e.to_string()))?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = streams.iter().find(|s| s["codec_type"] == "audio");
    let is_image = IMAGE_EXT.contains(&ext.as_str());
    let kind = if is_image {
        AssetKind::Image
    } else if video.is_some() {
        AssetKind::Video
    } else if audio.is_some() {
        AssetKind::Audio
    } else {
        return Err(MediaError::Probe {
            path: path.display().to_string(),
            reason: "no audio or video streams".into(),
        });
    };
    let duration = v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .map(Rational::from_secs_f64);
    let fps = video
        .and_then(|s| s["avg_frame_rate"].as_str())
        .and_then(|r| r.parse::<Rational>().ok())
        .filter(|r| r.is_positive());
    let (mut width, mut height) = (
        video.and_then(|s| s["width"].as_u64()).map(|w| w as u32),
        video.and_then(|s| s["height"].as_u64()).map(|h| h as u32),
    );
    // Respect rotation metadata (phone footage).
    let rot = video
        .and_then(|s| s["side_data_list"].as_array())
        .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()))
        .unwrap_or(0.0);
    if (rot.abs() - 90.0).abs() < 1.0 {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Asset {
        id: new_id("ast"),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        kind,
        path: path.to_string_lossy().to_string(),
        duration: if is_image { None } else { duration },
        width,
        height,
        fps: if is_image { None } else { fps },
        has_audio: audio.is_some(),
        has_video: video.is_some(),
        proxy: None,
        license: None,
        analysis: Default::default(),
    })
}
