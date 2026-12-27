//! Studio: the one shared state behind the CLI, the HTTP server, the MCP
//! server and the in-app agent. Holds the open workspace, broadcasts every
//! change as an event, and bridges agent UI commands to the open editor tab.

use crate::saver::Saver;
use cm_core::*;
use serde_json::{json, Value};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// The open project. Reading it is free; borrowing it mutably counts as a
/// change, so the cached hash and the save on disk can never miss one.
pub struct Tracked {
    project: Project,
    revision: u64,
    hash: OnceCell<String>,
}

impl Tracked {
    pub fn new(project: Project) -> Self {
        Tracked {
            project,
            revision: 0,
            hash: OnceCell::new(),
        }
    }
    /// Goes up with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// [`Project::content_hash`], computed once per revision.
    pub fn content_hash(&self) -> String {
        self.hash
            .get_or_init(|| self.project.content_hash())
            .clone()
    }
}

impl std::ops::Deref for Tracked {
    type Target = Project;
    fn deref(&self) -> &Project {
        &self.project
    }
}

impl std::ops::DerefMut for Tracked {
    fn deref_mut(&mut self) -> &mut Project {
        self.revision += 1;
        self.hash.take();
        &mut self.project
    }
}

impl serde::Serialize for Tracked {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.project.serialize(s)
    }
}

/// An open project on disk.
pub struct Workspace {
    pub dir: PathBuf,
    pub file: PathBuf,
    pub project: Tracked,
    pub history: History,
    /// The revision that is on disk.
    pub(crate) saved: u64,
    /// The batch that is editing right now, if any.
    recorder: Option<Recorder>,
}

/// The project file's bytes at a revision.
type Snapshot = (Vec<u8>, u64);

/// Collects a batch's edits, to become one undo step or be taken back.
struct Recorder {
    id: u64,
    atomic: bool,
    steps: Vec<(Operation, Operation)>, // (forward, inverse)
    /// Edits from just before an atomic batch that were not on disk yet.
    before: Option<Snapshot>,
}

/// How long an edit waits for a batch from someone else to finish.
pub const BATCH_WAIT: Duration = Duration::from_secs(10);
const BATCH_BUSY: &str =
    "An agent is in the middle of a batch of edits, so nothing was changed. Try again in a moment.";

impl Workspace {
    fn busy_for(&self, batch: Option<u64>) -> bool {
        self.recorder.as_ref().is_some_and(|r| Some(r.id) != batch)
    }
    fn new(dir: PathBuf, file: PathBuf, project: Project) -> Self {
        Workspace {
            dir,
            file,
            project: Tracked::new(project),
            history: History::default(),
            saved: 0,
            recorder: None,
        }
    }
    /// The file's new contents and their revision, when they are not on disk
    /// yet. An atomic batch reaches the disk whole or not at all.
    pub(crate) fn unsaved(&self) -> Result<Option<Snapshot>, String> {
        if let Some(r) = self.recorder.as_ref().filter(|r| r.atomic) {
            return Ok(r.before.clone().filter(|(_, rev)| *rev != self.saved));
        }
        let rev = self.project.revision();
        if rev == self.saved {
            return Ok(None);
        }
        Ok(Some((to_bytes(&self.project)?, rev)))
    }
    pub fn cm_dir(&self) -> PathBuf {
        cm_core::home::work_dir(&self.dir)
    }
    pub fn versions_dir(&self) -> PathBuf {
        self.cm_dir().join("versions")
    }
    /// Resolve an asset path relative to the project folder.
    pub fn resolve(&self, p: &str) -> PathBuf {
        let pb = PathBuf::from(p);
        if pb.is_absolute() {
            pb
        } else {
            self.dir.join(pb)
        }
    }
    pub fn asset_path(&self, id: &str) -> Result<PathBuf, String> {
        let a = self
            .project
            .assets
            .get(id)
            .ok_or_else(|| format!("no asset '{id}'. Call assets_list."))?;
        Ok(self.resolve(&a.path))
    }
    /// Path relative to the project dir, with forward slashes (for URLs).
    pub fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.dir)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

/// Fan-out of JSON events to every subscriber (SSE clients, logs).
#[derive(Default)]
pub struct Bus {
    subs: Mutex<Vec<Sender<String>>>,
}

impl Bus {
    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.subs.lock().unwrap().push(tx);
        rx
    }
    pub fn emit(&self, v: Value) {
        let mut subs = self.subs.lock().unwrap();
        if subs.is_empty() {
            return;
        }
        let s = v.to_string();
        subs.retain(|tx| tx.send(s.clone()).is_ok());
    }
    pub fn subscribers(&self) -> usize {
        self.subs.lock().unwrap().len()
    }
}

/// Lets an agent operate the editor UI: commands are pushed to the open tab
/// over the event stream, and the tab posts results back.
#[derive(Default)]
pub struct UiBridge {
    results: Mutex<HashMap<String, Option<Value>>>,
    cv: Condvar,
    /// Number of editor tabs currently connected.
    pub tabs: Mutex<usize>,
    seq: Mutex<u64>,
}

impl UiBridge {
    pub fn request(
        &self,
        bus: &Bus,
        action: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        if *self.tabs.lock().unwrap() == 0 {
            return Err("No editor tab is open, so there is no screen to operate. Start `rustcut serve --open` (or open http://127.0.0.1:7878) and try again.".into());
        }
        let id = {
            let mut s = self.seq.lock().unwrap();
            *s += 1;
            format!("ui{}", *s)
        };
        self.results.lock().unwrap().insert(id.clone(), None);
        bus.emit(json!({"type": "ui_command", "id": id, "action": action, "args": args}));
        let guard = self.results.lock().unwrap();
        let (mut guard, _) = self
            .cv
            .wait_timeout_while(guard, timeout, |m| {
                m.get(&id).map(|v| v.is_none()).unwrap_or(false)
            })
            .unwrap();
        match guard.remove(&id).flatten() {
            Some(v) => {
                if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
                    Err(e.to_string())
                } else {
                    Ok(v)
                }
            }
            None => Err(format!(
                "The editor tab did not answer '{action}' in {}s.",
                timeout.as_secs()
            )),
        }
    }
    pub fn resolve(&self, id: &str, v: Value) {
        let mut m = self.results.lock().unwrap();
        if m.contains_key(id) {
            m.insert(id.to_string(), Some(v));
            self.cv.notify_all();
        }
    }
}

pub struct Studio {
    pub ws: Arc<Mutex<Option<Workspace>>>,
    pub bus: Arc<Bus>,
    pub ui: Arc<UiBridge>,
    /// Where new projects are created.
    pub root: PathBuf,
    pub fonts_dir: Option<PathBuf>,
    /// Last search hits, so agents can fetch by `provider:id`.
    pub hits: Arc<Mutex<HashMap<String, cm_assets::Hit>>>,
    /// Background media jobs (proxies) by asset id.
    pub jobs: Arc<Mutex<HashMap<String, std::thread::JoinHandle<()>>>>,
    /// How much each agent has done.
    pub usage: Arc<crate::usage::Usage>,
    saver: Arc<Saver>,
    /// Signalled, with `ws`, when a batch ends.
    batch_over: Arc<Condvar>,
    /// Set on the view of the studio that a batch's calls run on.
    batch: Option<BatchView>,
    me: std::sync::Weak<Studio>,
}

struct BatchView {
    id: u64,
    atomic: bool,
    /// The batch opened or created a project.
    switched: AtomicBool,
}

pub type Shared = Arc<Studio>;

/// The person's own playbooks. They stay on this computer.
pub fn own_skills_dir() -> Option<PathBuf> {
    cm_core::home::user_file("skills")
}

/// Every playbook: RustCut's, those in `root/skills`, and the person's own.
/// Read each time, so a guide dropped into the folder is there at once.
pub fn skills(root: &std::path::Path) -> Vec<cm_skills::Skill> {
    let mut dirs = vec![root.join("skills")];
    dirs.extend(own_skills_dir());
    cm_skills::load(&dirs)
}

impl Studio {
    pub fn new(root: PathBuf) -> Shared {
        let fonts = [
            root.join("assets").join("fonts"),
            PathBuf::from("assets/fonts"),
        ]
        .into_iter()
        .find(|p| p.is_dir());
        let ws = Arc::new(Mutex::new(None));
        let bus = Arc::new(Bus::default());
        Arc::new_cyclic(|me| Studio {
            me: me.clone(),
            saver: Arc::new(Saver::new(ws.clone(), bus.clone())),
            batch_over: Arc::default(),
            batch: None,
            jobs: Arc::default(),
            usage: Arc::default(),
            ws,
            bus,
            ui: Arc::default(),
            root,
            fonts_dir: fonts,
            hits: Arc::default(),
        })
    }

    pub fn skills(&self) -> Vec<cm_skills::Skill> {
        skills(&self.root)
    }

    /// Run `job` on a background thread tied to `asset_id`; inline when the
    /// studio is not shared (nothing could wait for it).
    pub fn spawn_job(&self, asset_id: &str, job: impl FnOnce(&Studio) + Send + 'static) {
        match self.me.upgrade() {
            Some(me) => {
                let h = std::thread::spawn(move || job(&me));
                self.jobs.lock().unwrap().insert(asset_id.to_string(), h);
            }
            None => job(self),
        }
    }

    /// Whether a background job for this asset is still running.
    pub fn job_running(&self, asset_id: &str) -> bool {
        self.jobs
            .lock()
            .unwrap()
            .get(asset_id)
            .is_some_and(|h| !h.is_finished())
    }

    /// Block until this asset's background job (if any) is done.
    pub fn wait_job(&self, asset_id: &str) {
        let h = self.jobs.lock().unwrap().remove(asset_id);
        if let Some(h) = h {
            let _ = h.join();
        }
    }

    /// Block until every background job is done (one-shot CLI commands).
    pub fn wait_jobs(&self) {
        let all: Vec<_> = self.jobs.lock().unwrap().drain().map(|(_, h)| h).collect();
        for h in all {
            let _ = h.join();
        }
    }

    /// Open an existing project file or folder.
    pub fn open(&self, path: &Path) -> Result<(), String> {
        let file = if path.is_dir() {
            std::fs::read_dir(path)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .filter(|p| cm_core::home::is_project(p))
                // The new name first, if a folder holds both.
                .max_by_key(|p| p.to_string_lossy().ends_with(".rustcut.json"))
                .ok_or_else(|| format!("no *.rustcut.json in {}", path.display()))?
        } else {
            path.to_path_buf()
        };
        let dir = file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        // Loaded after the open project is saved: it may be the same file.
        self.switch(|| {
            let project = load(&file)?;
            Ok(Workspace::new(dir, file, project))
        })?;
        self.changed("open");
        Ok(())
    }

    /// Create a new project folder with a project file.
    pub fn create(
        &self,
        name: &str,
        aspect: Aspect,
        fps: Option<Rational>,
        dir: Option<PathBuf>,
    ) -> Result<PathBuf, String> {
        let slug: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let slug = if slug.is_empty() {
            "untitled".to_string()
        } else {
            slug
        };
        let dir = dir.unwrap_or_else(|| self.root.join("projects").join(&slug));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut settings = Settings::preset(aspect);
        if let Some(f) = fps {
            settings.fps = f;
        }
        let project = Project::new(name, settings);
        let file = dir.join(format!("{slug}.rustcut.json"));
        self.switch(|| {
            save(&project, &file)?;
            Ok(Workspace::new(dir.clone(), file, project))
        })?;
        self.changed("create");
        Ok(dir)
    }

    /// Save the open project and put another in its place.
    fn switch(&self, make: impl FnOnce() -> Result<Workspace, String>) -> Result<(), String> {
        drop(self.when_free()?);
        let mine = self.batch.as_ref().map(|b| b.id);
        self.saver.switch(|old| {
            if old.is_some_and(|w| w.busy_for(mine)) {
                return Err(BATCH_BUSY.into());
            }
            let mut ws = make()?;
            if let Some(b) = &self.batch {
                b.switched.store(true, Ordering::Relaxed);
                ws.recorder = Some(Recorder {
                    id: b.id,
                    atomic: b.atomic,
                    steps: vec![],
                    before: None,
                });
            }
            Ok(ws)
        })
    }

    /// The workspace, once no batch from someone else is editing it.
    fn when_free(&self) -> Result<MutexGuard<'_, Option<Workspace>>, String> {
        let mine = self.batch.as_ref().map(|b| b.id);
        let (g, late) = self
            .batch_over
            .wait_timeout_while(self.ws.lock().unwrap(), BATCH_WAIT, |w| {
                w.as_ref().is_some_and(|w| w.busy_for(mine))
            })
            .unwrap();
        if late.timed_out() {
            return Err(BATCH_BUSY.into());
        }
        Ok(g)
    }

    /// Run `f` with the open workspace. A change to the project is saved soon
    /// after. Edits go through [`Studio::edit`] or [`Studio::apply`] instead.
    pub fn with<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> Result<T, String>,
    ) -> Result<T, String> {
        self.run(self.ws.lock().unwrap(), f)
    }

    /// [`Studio::with`] for edits: waits for a batch from someone else to end.
    pub fn edit<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> Result<T, String>,
    ) -> Result<T, String> {
        self.run(self.when_free()?, f)
    }

    fn run<T>(
        &self,
        mut g: MutexGuard<'_, Option<Workspace>>,
        f: impl FnOnce(&mut Workspace) -> Result<T, String>,
    ) -> Result<T, String> {
        let ws = g
            .as_mut()
            .ok_or("No project is open. Call project_create or project_open first.")?;
        let before = ws.project.revision();
        let r = f(ws);
        let changed = ws.project.revision() != before;
        drop(g);
        if changed {
            self.saver.mark();
        }
        r
    }

    /// Start a batch: edits made through the returned view are gathered into
    /// one undo step, and edits from anywhere else wait until it ends.
    pub(crate) fn begin_batch(&self, atomic: bool, label: &str) -> Result<Batch, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if self.batch.is_some() {
            return Err("batches do not nest".into());
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Some(ws) = self.when_free()?.as_mut() {
            ws.recorder = Some(Recorder {
                id,
                atomic,
                steps: vec![],
                before: if atomic { ws.unsaved()? } else { None },
            });
        }
        Ok(Batch {
            label: label.into(),
            open: true,
            st: Studio {
                ws: self.ws.clone(),
                bus: self.bus.clone(),
                ui: self.ui.clone(),
                root: self.root.clone(),
                fonts_dir: self.fonts_dir.clone(),
                hits: self.hits.clone(),
                jobs: self.jobs.clone(),
                usage: self.usage.clone(),
                saver: self.saver.clone(),
                batch_over: self.batch_over.clone(),
                batch: Some(BatchView {
                    id,
                    atomic,
                    switched: AtomicBool::new(false),
                }),
                me: self.me.clone(), // background jobs outlive the batch
            },
        })
    }

    /// Write any unsaved edits now. Edits are otherwise saved in the background
    /// within a few hundredths of a second.
    pub fn flush(&self) -> Result<(), String> {
        self.saver.flush()
    }

    /// Why recent edits are not on disk, if saving failed.
    pub fn save_error(&self) -> Option<String> {
        self.saver.error()
    }

    /// Apply an operation through history, save, and broadcast.
    pub fn apply(&self, op: Operation) -> Result<(), String> {
        let label = op.label();
        self.edit(|ws| {
            if let Some(r) = &mut ws.recorder {
                let inverse = op.apply(&mut ws.project).map_err(|e| e.to_string())?;
                r.steps.push((op, inverse));
                return Ok(());
            }
            ws.history
                .apply(&mut ws.project, op)
                .map_err(|e| e.to_string())
        })?;
        self.changed(&label);
        Ok(())
    }

    /// Apply and save an operation that is not an edit (cached analysis, a
    /// finished proxy): it never becomes an undo step, so Ctrl+Z always undoes
    /// something the user can see.
    pub fn apply_untracked(&self, op: Operation) -> Result<(), String> {
        self.with(|ws| {
            op.apply(&mut ws.project)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }

    /// Broadcast that the project changed. A batch does it once, when it ends.
    pub fn changed(&self, why: &str) {
        if self.batch.is_some() {
            return;
        }
        self.announce(why);
    }

    fn announce(&self, why: &str) {
        if self.bus.subscribers() == 0 {
            return;
        }
        let info = self.with(|ws| Ok(json!({"hash": ws.project.content_hash(), "duration": ws.project.duration().as_f64(), "undo": ws.history.undo.len(), "redo": ws.history.redo.len()}))).unwrap_or(json!({}));
        self.bus
            .emit(json!({"type": "project_changed", "why": why, "info": info}));
    }

    pub fn emit_activity(&self, tool: &str, args: &Value, summary: &str, ok: bool, actor: &str) {
        if self.bus.subscribers() == 0 {
            return;
        }
        self.bus.emit(json!({"type": "activity", "tool": tool, "args": args, "summary": summary, "ok": ok, "actor": actor, "at": chrono::Utc::now().to_rfc3339()}));
    }
}

/// A running batch. Dropped without an answer (a tool panicked), it ends the
/// way a failed call would, so other editors are never locked out.
pub(crate) struct Batch {
    st: Studio,
    label: String,
    open: bool,
}

impl Batch {
    /// The studio the batch's calls run on.
    pub fn studio(&self) -> &Studio {
        &self.st
    }

    /// Keep the edits as one undo step.
    pub fn commit(mut self) -> Result<(), String> {
        self.end(true)
    }

    /// Take every edit back.
    pub fn rollback(mut self) -> Result<(), String> {
        self.end(false)
    }

    fn end(&mut self, keep: bool) -> Result<(), String> {
        self.open = false;
        let view = self.st.batch.as_ref().expect("a batch view");
        let mut g = self.st.ws.lock().unwrap_or_else(|e| e.into_inner());
        let mut edits = 0;
        let mut r = Ok(());
        if let Some(ws) = g.as_mut().filter(|w| !w.busy_for(Some(view.id))) {
            let steps = ws.recorder.take().map(|r| r.steps).unwrap_or_default();
            edits = steps.len();
            if keep && edits > 0 {
                let (forward, mut inverse): (Vec<_>, Vec<_>) = steps.into_iter().unzip();
                inverse.reverse();
                let named = |ops| Operation::Batch {
                    label: self.label.clone(),
                    ops,
                };
                ws.history.record(named(forward), named(inverse));
            } else {
                for (_, inverse) in steps.iter().rev() {
                    if let Err(e) = inverse.apply(&mut ws.project) {
                        r = Err(format!("The batch failed and could not be fully rolled back: {e}. Check project_inspect."));
                    }
                }
            }
        }
        drop(g);
        self.st.batch_over.notify_all();
        self.st.saver.mark();
        if edits > 0 || view.switched.load(Ordering::Relaxed) {
            self.st.announce(&self.label);
        }
        r
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        if self.open {
            let keep = !self.st.batch.as_ref().is_some_and(|b| b.atomic);
            let _ = self.end(keep);
        }
    }
}
