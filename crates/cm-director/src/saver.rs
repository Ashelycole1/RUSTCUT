//! Write-behind saving. An edit marks the project as changed and returns; one
//! thread writes the file a moment later, so a burst of edits costs one write.
//! A crash can lose at most the last [`DELAY`] plus one write. Everything that
//! must be on disk before it goes on (switching projects, saving a version, the
//! end of a command) calls [`Saver::flush`], which writes before it returns.

use crate::studio::{Bus, Workspace};
use serde_json::json;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long edits gather before the file is written.
pub const DELAY: Duration = Duration::from_millis(30);
/// How soon a failed save is tried again.
const RETRY: Duration = Duration::from_secs(1);

#[derive(Default)]
struct State {
    due: Option<Instant>,
    error: Option<String>,
    stop: bool,
}

struct Inner {
    ws: Arc<Mutex<Option<Workspace>>>,
    bus: Arc<Bus>,
    state: Mutex<State>,
    cv: Condvar,
    /// Held for a whole save or project switch. Always taken before `ws`.
    io: Mutex<()>,
}

pub struct Saver {
    inner: Arc<Inner>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Saving must still work after a tool panicked with a lock held.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Saver {
    pub fn new(ws: Arc<Mutex<Option<Workspace>>>, bus: Arc<Bus>) -> Self {
        Saver {
            inner: Arc::new(Inner {
                ws,
                bus,
                state: Mutex::default(),
                cv: Condvar::new(),
                io: Mutex::new(()),
            }),
            thread: Mutex::new(None),
        }
    }

    /// The project changed: write it soon.
    pub fn mark(&self) {
        {
            let mut s = lock(&self.inner.state);
            if s.due.is_none() {
                s.due = Some(Instant::now() + DELAY);
                self.inner.cv.notify_all();
            }
        }
        let mut t = lock(&self.thread);
        if t.is_none() {
            let inner = self.inner.clone();
            *t = Some(std::thread::spawn(move || inner.run()));
        }
    }

    /// Write the project now if it has unsaved changes.
    pub fn flush(&self) -> Result<(), String> {
        self.inner.save()
    }

    /// Why the last save failed, until one succeeds.
    pub fn error(&self) -> Option<String> {
        lock(&self.inner.state).error.clone()
    }

    /// Save the open project, then put `make`'s in its place. When either step
    /// fails the open project stays.
    pub fn switch(
        &self,
        make: impl FnOnce(Option<&Workspace>) -> Result<Workspace, String>,
    ) -> Result<(), String> {
        let _io = lock(&self.inner.io);
        let mut g = lock(&self.inner.ws);
        if let Some(old) = g.as_mut() {
            // A project whose folder was deleted has nowhere to be saved.
            if old.dir.is_dir() {
                if let Some((bytes, rev)) = old.unsaved()? {
                    cm_core::write_atomic(&old.file, &bytes).map_err(|e| {
                        format!("The open project has changes that could not be saved, so it stays open: {e}")
                    })?;
                    old.saved = rev;
                }
            }
        }
        *g = Some(make(g.as_ref())?);
        lock(&self.inner.state).error = None;
        Ok(())
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        lock(&self.inner.state).stop = true;
        self.inner.cv.notify_all();
        if let Some(t) = lock(&self.thread).take() {
            let _ = t.join();
        }
        if let Err(e) = self.inner.save() {
            eprintln!("cinemind: the last edits were not saved: {e}");
        }
    }
}

impl Inner {
    fn run(&self) {
        loop {
            {
                let mut s = lock(&self.state);
                loop {
                    if s.stop {
                        return;
                    }
                    let now = Instant::now();
                    s = match s.due {
                        Some(t) if t <= now => break,
                        Some(t) => {
                            self.cv
                                .wait_timeout(s, t - now)
                                .unwrap_or_else(|e| e.into_inner())
                                .0
                        }
                        None => self.cv.wait(s).unwrap_or_else(|e| e.into_inner()),
                    };
                }
                s.due = None;
            }
            if self.save().is_err() {
                lock(&self.state).due = Some(Instant::now() + RETRY);
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        let _io = lock(&self.io);
        let job = match lock(&self.ws).as_mut() {
            Some(w) => w.unsaved()?.map(|(b, rev)| (w.file.clone(), b, rev)),
            None => None,
        };
        // The project lock is free while the file is written: edits go on.
        let Some((file, bytes, rev)) = job else {
            return Ok(());
        };
        let r = cm_core::write_atomic(&file, &bytes);
        match &r {
            Ok(()) => {
                if let Some(w) = lock(&self.ws).as_mut() {
                    w.saved = rev; // same workspace: switching takes `io`
                }
                lock(&self.state).error = None;
            }
            Err(e) => {
                let first = lock(&self.state).error.replace(e.clone()).is_none();
                if first {
                    self.bus.emit(json!({"type": "save_failed", "error": e}));
                }
            }
        }
        r
    }
}
