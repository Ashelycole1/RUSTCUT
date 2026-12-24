//! `POST /api/upload?name=clip.mp4`: a media file dropped on the editor.
//!
//! The body goes straight to disk, whatever its size, first under a temporary
//! name so a stopped upload never looks like media. Only media extensions are
//! taken: `/files/` serves this folder on the editor's own origin, so a page
//! or script placed there could act as the editor.

use crate::http::Conn;
use cm_director::chat;
use cm_director::tools::MEDIA_EXT;
use cm_director::Studio;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The largest file taken: hours of 4K footage, but not a runaway client.
pub const MAX_UPLOAD: u64 = 64 << 30;

type Fail = (u16, String);

/// A plain file name that is safe on every system: no folders, no device
/// names, nothing hidden, not too long.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*%#".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let (stem, ext) = clean.rsplit_once('.').unwrap_or((clean, ""));
    let stem: String = stem.chars().take(100).collect();
    let stem = stem.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    // Windows reads "con.mp4" and "nul.tar.mp4" as devices, not files.
    let first = stem.split('.').next().unwrap_or("").trim_end();
    let up = first.to_ascii_uppercase();
    let numbered = |p: &str| {
        up.strip_prefix(p)
            .is_some_and(|d| d.chars().count() == 1 && !d.starts_with(char::is_alphabetic))
    };
    let device =
        matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT");
    let stem = match stem {
        "" => "upload".to_string(),
        s if device => format!("_{s}"),
        s => s.to_string(),
    };
    if ext.is_empty() {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}

/// Claim an unused name in `dir` by creating it: `clip.mp4`, `clip-2.mp4`, ...
fn claim(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut n = 1;
    loop {
        let p = dir.join(match n {
            1 => name.to_string(),
            _ => format!("{stem}-{n}.{ext}"),
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
        {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Removes the file unless the upload was finished.
struct Temp(Option<PathBuf>);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Receive the body and put it where it belongs. For the project (the default)
/// it is imported and this answers like the `assets_import` tool; with
/// `purpose=chat` it becomes an attachment for the director, not an asset.
pub fn receive(
    st: &Studio,
    conn: &mut Conn,
    name: &str,
    purpose: Option<&str>,
) -> Result<Value, Fail> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let disk = |e: std::io::Error| (500, format!("cannot store the upload: {e}"));
    let name = safe_name(name);
    let chat = match purpose {
        None | Some("" | "media") => false,
        Some("chat") => true,
        Some(p) => return Err((400, format!("purpose '{p}': leave it out, or use chat"))),
    };
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if chat {
        chat::check_name(&name).map_err(|e| (415, e))?;
    } else if !ext.is_some_and(|e| MEDIA_EXT.contains(&e.as_str())) {
        return Err((
            415,
            format!(
                "'{name}' is not a media file. Take: {}",
                MEDIA_EXT.join(", ")
            ),
        ));
    }
    let len = conn.body_len();
    if len == 0 {
        return Err((
            411,
            "send the file as the body, with its Content-Length".into(),
        ));
    }
    if len > MAX_UPLOAD {
        return Err((
            413,
            format!("the file is larger than {} GB", MAX_UPLOAD >> 30),
        ));
    }
    let (project, tmp_dir) = st
        .with(|ws| Ok((ws.dir.clone(), ws.cm_dir().join("uploads"))))
        .map_err(|e| (409, e))?;
    std::fs::create_dir_all(&tmp_dir).map_err(disk)?;
    let tmp = tmp_dir.join(format!(
        "{}-{}.part",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut part = Temp(Some(tmp.clone()));
    let mut f = std::fs::File::create(&tmp).map_err(disk)?;
    conn.stream_body(&mut f).map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof
        | std::io::ErrorKind::WouldBlock
        | std::io::ErrorKind::TimedOut => (400, "the upload stopped before the end".into()),
        _ => disk(e),
    })?;
    drop(f);
    if !st.with(|ws| Ok(ws.dir == project)).unwrap_or(false) {
        return Err((
            409,
            "another project was opened during the upload; send the file again".into(),
        ));
    }
    if chat {
        let a = chat::store(st, &tmp, &name).map_err(|e| (400, e))?;
        return Ok(json!({"attachment": a}));
    }
    let media = project.join("media");
    std::fs::create_dir_all(&media).map_err(disk)?;
    let file = claim(&media, &name).map_err(disk)?;
    let mut kept = Temp(Some(file.clone()));
    std::fs::rename(&tmp, &file).map_err(disk)?;
    part.0 = None;
    let o = cm_director::call(st, "assets_import", &json!({"paths": [file]}), "user")
        .map_err(|e| (400, e))?;
    if o.data["assets"].as_array().is_some_and(|a| !a.is_empty()) {
        kept.0 = None; // it is part of the project now
    }
    Ok(json!({"ok": true, "summary": o.summary, "data": o.data, "image_path": o.image}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_folder_or_name_a_device() {
        for (given, safe) in [
            ("My clip (1).MP4", "My clip (1).MP4"),
            ("../../etc/x.mp4", "x.mp4"),
            ("C:\\Users\\me\\x.mp4", "x.mp4"),
            ("..", "upload"),
            ("", "upload"),
            (".mp4", "mp4"),
            ("a:b?.mp4", "a_b_.mp4"),
            ("con.mp4", "_con.mp4"),
            ("Lpt1.tar.mp4", "_Lpt1.tar.mp4"),
            ("comet.mp4", "comet.mp4"),
            ("naïve ✓.mov", "naïve ✓.mov"),
            ("x.mp4. . ", "x.mp4"),
        ] {
            assert_eq!(safe_name(given), safe, "{given:?}");
        }
        assert!(safe_name(&format!("{}.mp4", "é".repeat(500))).len() < 255);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let d = tempfile::tempdir().unwrap();
        let names: Vec<_> = (0..3)
            .map(|_| claim(d.path(), "a.b.mp4").unwrap())
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["a.b.mp4", "a.b-2.mp4", "a.b-3.mp4"]);
    }
}
