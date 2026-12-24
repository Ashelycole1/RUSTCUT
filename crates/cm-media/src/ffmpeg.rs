//! Locating and running the FFmpeg CLI. FFmpeg is the codec backend; the
//! timeline logic, graph building and effects mapping are ours.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("FFmpeg was not found. Install it (Windows: `winget install Gyan.FFmpeg`, macOS: `brew install ffmpeg`, Linux: your package manager) or set CINEMIND_FFMPEG to the ffmpeg binary.")]
    NoFfmpeg,
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("cannot read media '{path}': {reason}")]
    Probe { path: String, reason: String },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

pub type MediaResult<T> = Result<T, MediaError>;

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn works(p: &Path) -> bool {
    Command::new(p)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn candidates() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(p) = std::env::var("CINEMIND_FFMPEG") {
        v.push(PathBuf::from(p));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            v.push(dir.join(exe("ffmpeg")));
        }
    }
    // WinGet installs that have not reached this process's PATH yet.
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let pk = PathBuf::from(local)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages");
        if let Ok(rd) = std::fs::read_dir(&pk) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("Gyan.FFmpeg") {
                    if let Ok(inner) = std::fs::read_dir(e.path()) {
                        for i in inner.flatten() {
                            v.push(i.path().join("bin").join(exe("ffmpeg")));
                        }
                    }
                }
            }
        }
    }
    for p in [
        "/opt/homebrew/bin/ffmpeg",
        "/usr/local/bin/ffmpeg",
        "/usr/bin/ffmpeg",
    ] {
        v.push(PathBuf::from(p));
    }
    v
}

/// Find ffmpeg and ffprobe once per process.
pub fn tools() -> MediaResult<&'static Tools> {
    static T: OnceLock<Option<Tools>> = OnceLock::new();
    T.get_or_init(|| {
        for ff in candidates() {
            if ff.is_file() && works(&ff) {
                let probe = ff.with_file_name(exe("ffprobe"));
                if probe.is_file() {
                    return Some(Tools {
                        ffmpeg: ff,
                        ffprobe: probe,
                    });
                }
            }
        }
        None
    })
    .as_ref()
    .ok_or(MediaError::NoFfmpeg)
}

/// FFmpeg version line, for `cinemind doctor`.
pub fn version() -> MediaResult<String> {
    let t = tools()?;
    let out = Command::new(&t.ffmpeg).arg("-version").output()?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_string())
}

/// The option that reads a filter graph from a file: `-/filter_complex` on
/// FFmpeg 7 and later, `-filter_complex_script` before (Ubuntu 24.04 ships 6.1).
/// Probed once by running a one-frame graph each way.
pub fn graph_file_option() -> &'static str {
    static OPT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    OPT.get_or_init(|| {
        let Ok(t) = tools() else {
            return "-/filter_complex";
        };
        let file = std::env::temp_dir().join(format!("cinemind-probe-{}.txt", std::process::id()));
        if std::fs::write(&file, "[0:v]null[v]").is_err() {
            return "-/filter_complex";
        }
        let works = |opt: &str| {
            Command::new(&t.ffmpeg)
                .args([
                    "-hide_banner",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=s=16x16:d=0.04",
                ])
                .arg(opt)
                .arg(&file)
                .args(["-map", "[v]", "-f", "null", "-"])
                .stdin(Stdio::null())
                .output()
                .is_ok_and(|o| o.status.success())
        };
        let opt = if works("-/filter_complex") {
            "-/filter_complex"
        } else {
            "-filter_complex_script"
        };
        let _ = std::fs::remove_file(&file);
        opt
    })
}

/// Whether this FFmpeg build has a filter (e.g. "whisper", "subtitles").
pub fn has_filter(name: &str) -> bool {
    let Ok(t) = tools() else { return false };
    let Ok(out) = Command::new(&t.ffmpeg)
        .args(["-hide_banner", "-filters"])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|l| l.split_whitespace().nth(1) == Some(name))
}

/// Run ffmpeg with arguments; returns stderr (where FFmpeg writes its logs).
pub fn run(args: &[String]) -> MediaResult<String> {
    run_with(args, |_| {})
}

/// Like [`run`], for long work nobody is waiting for: on Windows the process gets
/// lower priority, so a frame or preview asked for meanwhile comes first.
pub fn run_in_background(args: &[String]) -> MediaResult<String> {
    run_with(args, |_c| {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
            _c.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
        }
    })
}

fn run_with(args: &[String], setup: impl FnOnce(&mut Command)) -> MediaResult<String> {
    let t = tools()?;
    if std::env::var_os("CINEMIND_DEBUG").is_some() {
        eprintln!("[ffmpeg] {}", args.join(" "));
    }
    let mut c = Command::new(&t.ffmpeg);
    c.arg("-hide_banner")
        .arg("-nostdin")
        .args(args)
        .stdin(Stdio::null());
    setup(&mut c);
    let out = c.output()?;
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    if !out.status.success() {
        let tail: Vec<&str> = err
            .lines()
            .rev()
            .take(25)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(MediaError::Ffmpeg(tail.join("\n")));
    }
    Ok(err)
}

/// Run ffmpeg and capture raw stdout bytes (for PCM analysis pipes).
pub fn run_stdout(args: &[String]) -> MediaResult<Vec<u8>> {
    let t = tools()?;
    let out = Command::new(&t.ffmpeg)
        .arg("-hide_banner")
        .arg("-nostdin")
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(MediaError::Ffmpeg(
            err.lines().rev().take(15).collect::<Vec<_>>().join("\n"),
        ));
    }
    Ok(out.stdout)
}

/// Escape a path for use inside an FFmpeg filtergraph option value
/// (`subtitles='...'`, `lut3d=file='...'`).
pub fn filter_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    s.replace(':', "\\:").replace('\'', "\\'")
}

pub fn s<T: ToString>(v: T) -> String {
    v.to_string()
}
