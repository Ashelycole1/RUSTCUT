//! The render cache: every frame, contact sheet, preview and playback piece is
//! kept under a name made from its content ([`crate::render::render_key`]), so
//! the agent's tools and the editor share one store, an edit elsewhere on the
//! timeline invalidates nothing, and going back to an earlier cut is instant.
//!
//! * A file appears under its name only when complete.
//! * Concurrent requests for one name wait for a single render.
//! * The store is bounded; the files unused for longest go first, and nothing is
//!   ever deleted that this module could not have written itself.

use crate::ffmpeg::{MediaError, MediaResult};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// A finished file in the cache.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Cached {
    pub path: PathBuf,
    /// It was there already (or another request just made it).
    pub hit: bool,
}

/// What a cached file is. Fixes its name prefix and type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Frame,
    Sheet,
    Clip,
    Thumb,
    Strip,
    Wave,
}

impl Kind {
    const ALL: [Kind; 6] = [
        Kind::Frame,
        Kind::Sheet,
        Kind::Clip,
        Kind::Thumb,
        Kind::Strip,
        Kind::Wave,
    ];
    fn parts(self) -> (&'static str, &'static str) {
        match self {
            Kind::Frame => ("frame", "jpg"),
            Kind::Sheet => ("sheet", "jpg"),
            Kind::Clip => ("clip", "mp4"),
            Kind::Thumb => ("thumb", "jpg"),
            Kind::Strip => ("strip", "jpg"),
            Kind::Wave => ("wave", "json"),
        }
    }
}

/// Where a project's cache lives.
pub fn dir(project_dir: &Path) -> PathBuf {
    cm_core::home::work_dir(project_dir)
        .join("cache")
        .join("render")
}

/// The file for a key, whether or not it exists yet. `key` is 32 hex digits.
pub fn path(project_dir: &Path, kind: Kind, key: &str) -> PathBuf {
    let (name, ext) = kind.parts();
    dir(project_dir).join(format!("{name}-{key}.{ext}"))
}

/// A key for something made from one source file: `what` names the job and its
/// settings, and the file counts by path, size and time of change.
pub fn source_key(what: &str, src: &Path) -> String {
    use sha2::{Digest, Sha256};
    let text = format!(
        "{}\n{what}\n{}\n{}",
        crate::render::RENDERER_VERSION,
        src.display(),
        crate::render::stamp(src)
    );
    hex::encode(&Sha256::digest(text)[..16])
}

/// One render in progress, and everyone waiting for it.
#[derive(Default)]
struct Flight {
    done: Mutex<Option<Result<(), String>>>,
    cv: Condvar,
}

static FLIGHTS: Mutex<Option<HashMap<PathBuf, Arc<Flight>>>> = Mutex::new(None);

/// The right, and the duty, to make one file.
pub(crate) struct Lead {
    pub path: PathBuf,
    flight: Arc<Flight>,
    outcome: Result<(), String>,
}

impl Lead {
    /// Record how it went. Waiting requests wake when the lead is dropped.
    pub fn finish(mut self, r: Result<(), String>) {
        self.outcome = r;
    }
}

impl Drop for Lead {
    fn drop(&mut self) {
        if let Some(m) = FLIGHTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            m.remove(&self.path);
        }
        let r = std::mem::replace(&mut self.outcome, Ok(()));
        *self.flight.done.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        self.flight.cv.notify_all();
    }
}

/// Someone else is making the file.
pub(crate) struct Wait(Arc<Flight>);

impl Wait {
    pub fn wait(self) -> MediaResult<()> {
        let g = self.0.done.lock().unwrap_or_else(|e| e.into_inner());
        let g = self
            .0
            .cv
            .wait_while(g, |d| d.is_none())
            .unwrap_or_else(|e| e.into_inner());
        g.clone().unwrap_or(Ok(())).map_err(MediaError::Other)
    }
}

pub(crate) enum Claim {
    Ready,
    Lead(Lead),
    Wait(Wait),
}

/// Look a file up, or take on making it, or find out who is.
pub(crate) fn claim(path: &Path) -> Claim {
    if usable(path) {
        return Claim::Ready;
    }
    let mut g = FLIGHTS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(f) = m.get(path) {
        return Claim::Wait(Wait(f.clone()));
    }
    // A render finished between the first look and the lock.
    if usable(path) {
        return Claim::Ready;
    }
    let flight = Arc::new(Flight::default());
    m.insert(path.to_path_buf(), flight.clone());
    Claim::Lead(Lead {
        path: path.to_path_buf(),
        flight,
        outcome: Err("the render was interrupted".into()),
    })
}

/// The file is there; note that it was used, so eviction keeps it.
fn usable(path: &Path) -> bool {
    let Ok(m) = std::fs::metadata(path) else {
        return false;
    };
    if !m.is_file() || m.len() == 0 {
        return false;
    }
    let old = m
        .modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|e| e > Duration::from_secs(60));
    if old {
        if let Ok(f) = std::fs::File::options().write(true).open(path) {
            let _ = f.set_modified(SystemTime::now());
        }
    }
    true
}

/// The cached file for `key`, made by `make(temporary path)` if it is missing.
pub fn get_or_make(
    project_dir: &Path,
    kind: Kind,
    key: &str,
    make: impl FnOnce(&Path) -> MediaResult<()>,
) -> MediaResult<Cached> {
    let path = path(project_dir, kind, key);
    let hit = match claim(&path) {
        Claim::Ready => true,
        Claim::Wait(w) => {
            w.wait()?;
            true
        }
        Claim::Lead(lead) => {
            let r = store(&path, make);
            lead.finish(r.as_ref().map(|_| ()).map_err(|e| e.to_string()));
            r?;
            false
        }
    };
    Ok(Cached { path, hit })
}

/// Make a file and put it under its final name, then keep the store in bounds.
pub(crate) fn store(path: &Path, make: impl FnOnce(&Path) -> MediaResult<()>) -> MediaResult<()> {
    if let Err(e) = crate::atomically(path, make) {
        // Another process may have put the same content there first, and Windows
        // will not replace a file someone is reading. Equal names, equal content.
        if !(matches!(e, MediaError::Io(_)) && usable(path)) {
            return Err(e);
        }
    }
    stored(path);
    Ok(())
}

/// Count a new file against the limit, sweeping now and then.
pub(crate) fn stored(path: &Path) {
    static SINCE: AtomicU64 = AtomicU64::new(u64::MAX / 2); // sweep on first use
    let cap = capacity();
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if SINCE.fetch_add(len, Ordering::Relaxed) >= cap / 20 {
        SINCE.store(0, Ordering::Relaxed);
        if let Some(d) = path.parent() {
            evict(d, cap, Duration::from_secs(120));
        }
    }
}

/// Bytes the cache of one project may hold: 1 GB, or `RUSTCUT_CACHE_MB`.
fn capacity() -> u64 {
    static CAP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        cm_core::home::var("CACHE_MB")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(1024)
            .max(16)
            << 20
    })
}

/// Whether this module could have written a file of this name, and if so whether
/// it is an unfinished one.
fn ours(name: &str) -> Option<bool> {
    let key = |s: &str| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    Kind::ALL.into_iter().find_map(|k| {
        let (prefix, ext) = k.parts();
        let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
        let rest = rest.strip_suffix(ext)?.strip_suffix('.')?;
        if key(rest) {
            return Some(false);
        }
        let mut it = rest.splitn(2, '.');
        let (k, tail) = (it.next()?, it.next()?);
        let (pid, n) = tail.strip_suffix(".part")?.split_once('-')?;
        (key(k) && number(pid) && number(n)).then_some(true)
    })
}

/// Bring `dir` to 80 % of `cap` if it is over, longest unused first. Files used
/// within `grace` stay (someone may be about to read them), and so does every
/// file whose name is not one of ours. Leftovers of a crashed render go after an
/// hour.
fn evict(dir: &Path, cap: u64, grace: Duration) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files = vec![];
    for e in rd.flatten() {
        // `DirEntry::metadata` does not follow links.
        let Ok(m) = e.metadata() else { continue };
        let Some(unfinished) = e.file_name().to_str().and_then(ours) else {
            continue;
        };
        if !m.is_file() {
            continue;
        }
        let age = m
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .unwrap_or_default();
        if unfinished {
            if age > Duration::from_secs(3600) {
                let _ = std::fs::remove_file(e.path());
            }
            continue;
        }
        files.push((age, m.len(), e.path()));
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= cap {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (age, len, path) in files {
        if total <= cap / 5 * 4 || age < grace {
            return;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn key(n: u32) -> String {
        format!("{n:032x}")
    }

    #[test]
    fn eviction_drops_the_longest_unused_and_only_our_own_files() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("render");
        std::fs::create_dir_all(d.join(format!("frame-{}.jpg", key(99)))).unwrap(); // a folder
        let put = |name: &str, age_s: u64| {
            let f = d.join(name);
            std::fs::write(&f, vec![0u8; 1000]).unwrap();
            let t = SystemTime::now() - Duration::from_secs(age_s);
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(t)
                .unwrap();
            f
        };
        let foreign = [
            "holiday.jpg".to_string(),
            "frame-notes.jpg".into(),
            format!("frame-{}.png", key(1)),
            format!("frame-{}.jpg.bak", key(1)),
            format!("frame-{}.jpg", "Z".repeat(32)),
            format!("frame-{}.mine.part.jpg", key(1)),
        ]
        .map(|n| put(&n, 1_000_000));
        let oldest = put(&format!("clip-{}.mp4", key(1)), 9000);
        let older = put(&format!("frame-{}.jpg", key(2)), 8000);
        let recent = put(&format!("sheet-{}.jpg", key(3)), 500);
        let now = put(&format!("wave-{}.json", key(4)), 0);
        let crashed = put(&format!("frame-{}.12-3.part.jpg", key(5)), 9000);
        let running = put(&format!("frame-{}.12-4.part.jpg", key(5)), 5);

        evict(&d, 10_000, Duration::from_secs(120));
        assert!(oldest.exists() && !crashed.exists() && running.exists());

        evict(&d, 2_600, Duration::from_secs(120));
        assert!(!oldest.exists() && !older.exists());
        assert!(recent.exists() && now.exists());

        evict(&d, 0, Duration::from_secs(120)); // over the limit, but in use
        assert!(!recent.exists() && now.exists());
        assert!(foreign.iter().all(|f| f.exists()));
        assert!(d.join(format!("frame-{}.jpg", key(99))).is_dir());
    }

    #[test]
    fn concurrent_requests_share_one_render() {
        let tmp = tempfile::tempdir().unwrap();
        let made = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..8 {
                sc.spawn(|| {
                    let c = get_or_make(tmp.path(), Kind::Frame, &key(7), |f| {
                        made.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(80));
                        Ok(std::fs::write(f, b"picture")?)
                    })
                    .unwrap();
                    assert_eq!(std::fs::read(c.path).unwrap(), b"picture");
                });
            }
        });
        assert_eq!(made.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read_dir(dir(tmp.path())).unwrap().count(), 1);
    }

    #[test]
    fn a_failure_reaches_every_waiter_and_the_next_request_tries_again() {
        let tmp = tempfile::tempdir().unwrap();
        let ask = |ok: bool| {
            get_or_make(tmp.path(), Kind::Clip, &key(8), |f| {
                std::fs::write(f, b"half")?;
                std::thread::sleep(Duration::from_millis(80));
                if ok {
                    Ok(())
                } else {
                    Err(MediaError::Other("broken".into()))
                }
            })
        };
        std::thread::scope(|sc| {
            let hs: Vec<_> = (0..4).map(|_| sc.spawn(|| ask(false))).collect();
            for h in hs {
                assert!(h
                    .join()
                    .unwrap()
                    .unwrap_err()
                    .to_string()
                    .contains("broken"));
            }
        });
        assert_eq!(std::fs::read_dir(dir(tmp.path())).unwrap().count(), 0);
        assert!(!ask(true).unwrap().hit);
        assert!(ask(false).unwrap().hit);
    }

    #[test]
    fn a_panicking_render_does_not_strand_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            get_or_make(tmp.path(), Kind::Frame, &key(9), |_| panic!("boom"))
        }));
        assert!(r.is_err());
        let again = get_or_make(tmp.path(), Kind::Frame, &key(9), |f| {
            Ok(std::fs::write(f, b"ok")?)
        });
        assert!(!again.unwrap().hit);
    }
}
