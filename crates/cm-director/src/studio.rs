//! Studio: the one shared state behind the CLI, the HTTP server, the MCP
//! server and the in-app agent. Holds the open workspace, broadcasts every
//! change as an event, and bridges agent UI commands to the open editor tab.

use cm_core::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// An open project on disk.
pub struct Workspace {
    pub dir: PathBuf,
    pub file: PathBuf,
    pub project: Project,
    pub history: History,
}

impl Workspace {
    pub fn cm_dir(&self) -> PathBuf {
        self.dir.join(".cinemind")
    }
    pub fn save(&self) -> Result<(), String> {
        save(&self.project, &self.file)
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
        let s = v.to_string();
        self.subs
            .lock()
            .unwrap()
            .retain(|tx| tx.send(s.clone()).is_ok());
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
            return Err("No editor tab is open, so there is no screen to operate. Start `cinemind serve --open` (or open http://127.0.0.1:7878) and try again.".into());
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
    pub ws: Mutex<Option<Workspace>>,
    pub bus: Bus,
    pub ui: UiBridge,
    pub skills: Vec<cm_skills::Skill>,
    /// Where new projects are created.
    pub root: PathBuf,
    pub fonts_dir: Option<PathBuf>,
    /// Last search hits, so agents can fetch by `provider:id`.
    pub hits: Mutex<HashMap<String, cm_assets::Hit>>,
    /// Background media jobs (proxies) by asset id.
    pub jobs: Mutex<HashMap<String, std::thread::JoinHandle<()>>>,
    me: std::sync::Weak<Studio>,
}

pub type Shared = Arc<Studio>;

impl Studio {
    pub fn new(root: PathBuf) -> Shared {
        let skills_dir = root.join("skills");
        let fonts = [
            root.join("assets").join("fonts"),
            PathBuf::from("assets/fonts"),
        ]
        .into_iter()
        .find(|p| p.is_dir());
        Arc::new_cyclic(|me| Studio {
            me: me.clone(),
            jobs: Mutex::new(HashMap::new()),
            ws: Mutex::new(None),
            bus: Bus::default(),
            ui: UiBridge::default(),
            skills: cm_skills::load(Some(&skills_dir)),
            root,
            fonts_dir: fonts,
            hits: Mutex::new(HashMap::new()),
        })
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
                .find(|p| p.to_string_lossy().ends_with(".cinemind.json"))
                .ok_or_else(|| format!("no *.cinemind.json in {}", path.display()))?
        } else {
            path.to_path_buf()
        };
        let project = load(&file)?;
        let dir = file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        *self.ws.lock().unwrap() = Some(Workspace {
            dir,
            file,
            project,
            history: History::default(),
        });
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
        let file = dir.join(format!("{slug}.cinemind.json"));
        save(&project, &file)?;
        *self.ws.lock().unwrap() = Some(Workspace {
            dir: dir.clone(),
            file,
            project,
            history: History::default(),
        });
        self.changed("create");
        Ok(dir)
    }

    /// Run `f` with the open workspace.
    pub fn with<T>(
        &self,
        f: impl FnOnce(&mut Workspace) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut g = self.ws.lock().unwrap();
        let ws = g
            .as_mut()
            .ok_or("No project is open. Call project_create or project_open first.")?;
        f(ws)
    }

    /// Apply an operation through history, save, and broadcast.
    pub fn apply(&self, op: Operation) -> Result<(), String> {
        let label = op.label();
        self.with(|ws| {
            ws.history
                .apply(&mut ws.project, op)
                .map_err(|e| e.to_string())?;
            ws.save()
        })?;
        self.changed(&label);
        Ok(())
    }

    /// Apply and save an operation that is not an edit (cached analysis, a
    /// finished proxy): it never becomes an undo step, so Ctrl+Z always undoes
    /// something the user can see.
    pub fn apply_untracked(&self, op: Operation) -> Result<(), String> {
        self.with(|ws| {
            op.apply(&mut ws.project).map_err(|e| e.to_string())?;
            ws.save()
        })
    }

    /// Broadcast that the project changed.
    pub fn changed(&self, why: &str) {
        let info = self.with(|ws| Ok(json!({"hash": ws.project.content_hash(), "duration": ws.project.duration().as_f64(), "undo": ws.history.undo.len(), "redo": ws.history.redo.len()}))).unwrap_or(json!({}));
        self.bus
            .emit(json!({"type": "project_changed", "why": why, "info": info}));
    }

    pub fn emit_activity(&self, tool: &str, args: &Value, summary: &str, ok: bool, actor: &str) {
        self.bus.emit(json!({"type": "activity", "tool": tool, "args": args, "summary": summary, "ok": ok, "actor": actor, "at": chrono::Utc::now().to_rfc3339()}));
    }
}
