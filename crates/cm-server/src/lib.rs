//! # cm-server
//!
//! The local RustCut server. One process holds the studio (open project,
//! history, event bus) and exposes it three ways:
//!
//! * HTTP + server-sent events for the editor UI (`/api/*`, `/files/*`)
//! * the in-app director agent (`/api/agent`), which drives the UI live
//! * MCP over stdio (`rustcut mcp`) for Claude Code and other agents, which
//!   proxies into a running server so the human sees every action on screen
//!
//! It binds to loopback only, rejects foreign `Host` headers (DNS rebinding)
//! and cross-site `Origin`s on writes, and serves files only from inside the
//! open project folder.
#![forbid(unsafe_code)]

mod commands;
pub mod connect;
pub mod discovery;
pub mod http;
pub mod mcp;
mod media_api;
pub mod upload;

use cm_director::agent::{self, Agent};
use cm_director::chat::{self, Turn};
use cm_director::Shared;
use http::{json, respond, Request};
use serde_json::{json, Value};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 7878;

/// Embedded editor UI (overridable with `RUSTCUT_WEB_DIR` for live editing).
const WEB: &[(&str, &str)] = &[
    ("index.html", include_str!("../../../web/index.html")),
    ("app.js", include_str!("../../../web/app.js")),
    ("app.css", include_str!("../../../web/app.css")),
];

/// "mcp", with the agent's name when it gave one.
fn mcp_actor(req: &Request) -> String {
    let raw = req.query.get("client").map(String::as_str).unwrap_or("");
    match cm_director::usage::agent_name(raw).as_str() {
        "" => "mcp".into(),
        n => format!("mcp:{n}"),
    }
}

pub struct Server {
    pub studio: Shared,
    pub port: u16,
    agent: Arc<Mutex<Option<Agent>>>,
    agent_busy: Arc<AtomicBool>,
    agent_cancel: Arc<AtomicBool>,
    web_dir: Option<PathBuf>,
}

impl Server {
    pub fn new(studio: Shared, port: u16) -> Arc<Self> {
        let web_dir = cm_core::home::var("WEB_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        Arc::new(Server {
            studio,
            port,
            agent: Arc::new(Mutex::new(None)),
            agent_busy: Arc::new(AtomicBool::new(false)),
            agent_cancel: Arc::new(AtomicBool::new(false)),
            web_dir,
        })
    }

    /// Bind and serve forever (one thread per connection).
    pub fn run(self: &Arc<Self>) -> Result<(), String> {
        let l = TcpListener::bind(("127.0.0.1", self.port))
            .map_err(|e| format!("cannot listen on 127.0.0.1:{}: {e}", self.port))?;
        self.serve(l);
        Ok(())
    }

    pub fn serve(self: &Arc<Self>, l: TcpListener) {
        for s in l.incoming().flatten() {
            let me = self.clone();
            std::thread::spawn(move || me.handle(s));
        }
        if let Err(e) = self.studio.flush() {
            eprintln!("the last edits were not saved: {e}");
        }
    }

    /// Serve one connection until the client is done with it.
    fn handle(&self, mut s: TcpStream) {
        s.set_nodelay(true).ok();
        let Ok(mut conn) = http::Conn::new(&s) else {
            return;
        };
        loop {
            let mut req = match conn.next_head() {
                Ok(Some(r)) => r,
                Ok(None) => return,
                Err(e) => return refuse(s, conn, 400, e),
            };
            if let Err(e) = self.guard(&req) {
                return refuse(s, conn, 403, e);
            }
            match (req.method.as_str(), req.path.as_str()) {
                // Streamed to disk, not read into the request.
                ("POST", "/api/upload") => {
                    let name = req.query.get("name").map(String::as_str).unwrap_or("");
                    let purpose = req.query.get("purpose").map(String::as_str);
                    match upload::receive(&self.studio, &mut conn, name, purpose) {
                        Ok(v) => json(&mut s, 200, &v),
                        Err((c, e)) if conn.body_len() > 0 => return refuse(s, conn, c, e),
                        Err((c, e)) => json(&mut s, c, &json!({"error": e})),
                    }
                }
                ("GET", "/api/events") => return self.events(s, &req),
                _ => {
                    if let Err(e) = conn.read_body(&mut req) {
                        return refuse(s, conn, 400, e);
                    }
                    self.route(&mut s, &req);
                }
            }
            if !http::stays_open() {
                return conn.finish();
            }
        }
    }

    fn route(&self, s: &mut TcpStream, req: &Request) {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/frame") => self.frame(s, req),
            ("GET", "/api/thumb") => self.thumb(s, req),
            ("GET", "/api/chunk") => self.chunk(s, req),
            ("GET", "/api/waveform") => self.waveform(s, req),
            ("GET", "/api/strip") => self.strip(s, req),
            ("GET" | "HEAD", f) if f.starts_with("/files/") => {
                self.file(s, req, &f["/files/".len()..])
            }
            ("GET", f) if !f.starts_with("/api/") => self.web(s, f),
            _ => {
                let (code, v) = match self.api(req) {
                    Ok(v) => (200, v),
                    Err((c, e)) => (c, json!({"error": e})),
                };
                json(s, code, &v)
            }
        }
    }

    /// Loopback-only Host, same-origin writes.
    fn guard(&self, req: &Request) -> Result<(), String> {
        let host = req.header("host").unwrap_or("");
        let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
        if !matches!(name, "127.0.0.1" | "localhost" | "[::1]" | "") {
            return Err(format!("host '{host}' not allowed"));
        }
        if req.method != "GET" && req.method != "HEAD" {
            if let Some(o) = req.header("origin") {
                let ok = [
                    format!("http://127.0.0.1:{}", self.port),
                    format!("http://localhost:{}", self.port),
                ]
                .iter()
                .any(|a| a == o);
                if !ok {
                    return Err(format!("cross-origin request from '{o}' refused"));
                }
            }
        }
        Ok(())
    }

    fn web(&self, s: &mut TcpStream, path: &str) {
        let name = path.trim_start_matches('/');
        let name = if name.is_empty() || !name.contains('.') {
            "index.html"
        } else {
            name
        };
        if let Some(dir) = &self.web_dir {
            let f = dir.join(name);
            if !name.contains("..") && f.is_file() {
                if let Ok(b) = std::fs::read(&f) {
                    return respond(s, 200, http::mime(name), &b, &[]);
                }
            }
        }
        match WEB.iter().find(|(n, _)| *n == name) {
            Some((n, body)) => respond(s, 200, http::mime(n), body.as_bytes(), &[]),
            None => json(s, 404, &json!({"error": "not found"})),
        }
    }

    /// Files inside the open project folder only.
    fn file(&self, s: &mut TcpStream, req: &Request, rel: &str) {
        let dir = self
            .studio
            .ws
            .lock()
            .unwrap()
            .as_ref()
            .map(|w| w.dir.clone());
        let Some(dir) = dir else {
            return json(s, 404, &json!({"error": "no project open"}));
        };
        match confined(&dir, rel) {
            Some(p) => http::send_file(s, req, &p),
            None => json(s, 403, &json!({"error": "outside the project folder"})),
        }
    }

    fn events(&self, mut s: TcpStream, req: &Request) {
        use std::io::Write;
        let editor = req
            .query
            .get("client")
            .map(|c| c == "editor")
            .unwrap_or(false);
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\nX-Accel-Buffering: no\r\n\r\n";
        if s.write_all(head.as_bytes()).is_err() {
            return;
        }
        let rx = self.studio.bus.subscribe();
        if editor {
            *self.studio.ui.tabs.lock().unwrap() += 1;
        }
        let hello = json!({"type": "hello", "version": env!("CARGO_PKG_VERSION"), "agent": agent::key_status(&self.studio.root)});
        let mut ok = s.write_all(format!("data: {hello}\n\n").as_bytes()).is_ok();
        while ok {
            // Often enough that the desktop app ends soon after its window does.
            ok = match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(ev) => s
                    .write_all(format!("data: {ev}\n\n").as_bytes())
                    .and_then(|_| s.flush())
                    .is_ok(),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    s.write_all(b": ping\n\n").is_ok()
                }
                Err(_) => false,
            };
        }
        if editor {
            let mut t = self.studio.ui.tabs.lock().unwrap();
            *t = t.saturating_sub(1);
        }
    }

    fn api(&self, req: &Request) -> Result<Value, (u16, String)> {
        let bad = |e: String| (400, e);
        let st = &self.studio;
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/health") => Ok(
                json!({"ok": true, "name": "rustcut", "version": env!("CARGO_PKG_VERSION"), "tabs": *st.ui.tabs.lock().unwrap()}),
            ),
            ("GET", "/api/tools") => Ok(json!({"tools": cm_director::tool_specs()})),
            ("GET", "/api/project") => {
                let g = st.ws.lock().unwrap();
                Ok(match g.as_ref() {
                    Some(ws) => {
                        // Large videos whose lighter preview copy is still being made.
                        let preparing: Vec<_> = ws
                            .project
                            .assets
                            .iter()
                            .filter(|(id, a)| a.proxy.is_none() && st.job_running(id))
                            .map(|(id, _)| id)
                            .collect();
                        json!({"open": true, "preparing": preparing, "file": ws.file, "dir": ws.dir, "project": ws.project, "undo_depth": ws.history.undo.len(), "can_undo": !ws.history.undo.is_empty(), "can_redo": !ws.history.redo.is_empty(), "undo_label": ws.history.undo.last().map(|e| e.label.clone()), "redo_label": ws.history.redo.last().map(|e| e.label.clone())})
                    }
                    None => json!({"open": false}),
                })
            }
            ("GET", "/api/summary") => {
                let g = st.ws.lock().unwrap();
                Ok(match g.as_ref() {
                    Some(ws) => {
                        json!({"open": true, "file": ws.file, "summary": cm_director::tools::summary_of(&ws.project), "plan": ws.project.plan,
                        "undo": ws.history.undo.last().map(|e| e.label.clone()), "redo": ws.history.redo.last().map(|e| e.label.clone())})
                    }
                    None => json!({"open": false}),
                })
            }
            ("GET", "/api/skills") => Ok(
                json!({"skills": st.skills().iter().map(|s| json!({"name": s.name, "description": s.description, "own": s.is_own()})).collect::<Vec<_>>(),
                    "folder": cm_director::studio::own_skills_dir()}),
            ),
            ("POST", "/api/skills/open") => {
                let dir = cm_director::studio::own_skills_dir()
                    .ok_or_else(|| bad("no home folder".into()))?;
                std::fs::create_dir_all(&dir).map_err(|e| bad(e.to_string()))?;
                cm_director::reveal::open_folder(&dir).map_err(bad)?;
                Ok(json!({"ok": true, "folder": dir}))
            }
            ("POST", p) if p.starts_with("/api/tools/") => {
                let name = &p["/api/tools/".len()..];
                let args = req.json().map_err(bad)?;
                let actor = match req.query.get("actor").map(|s| s.as_str()) {
                    Some("mcp") => mcp_actor(req),
                    Some("agent") => "agent".into(),
                    _ => "user".into(),
                };
                let o = cm_director::call(st, name, &args, &actor).map_err(bad)?;
                Ok(json!({"ok": true, "summary": o.summary, "data": o.data, "image_path": o.image}))
            }
            // Who has edited, how much, and the programs that could.
            ("GET", "/api/agents") => {
                let program = connect::program();
                let home = cm_core::home::home().ok_or_else(|| bad("no home folder".into()))?;
                Ok(
                    json!({"usage": st.usage.list(), "clients": connect::list(&home, &program), "snippet": connect::snippet(&program), "ask": connect::ask(&program)}),
                )
            }
            ("GET", "/api/models") => Ok(match agent::offered_models(&st.root) {
                Ok((models, blind)) => json!({"models": models, "blind": blind}),
                Err(e) => json!({"models": [], "blind": [], "error": e}),
            }),
            // A tiny request to the chosen model: does it answer, and take tools?
            ("POST", "/api/models/check") => Ok(match agent::check_model(&st.root) {
                Ok(()) => json!({"ok": true}),
                Err(e) => json!({"ok": false, "error": e}),
            }),
            ("GET", "/api/credit") => Ok(agent::credit(&st.root)),
            ("POST", "/api/agents/hello") => {
                let actor = mcp_actor(req);
                st.usage.joined(&actor);
                st.bus.emit(json!({"type": "agent_joined", "actor": actor}));
                Ok(json!({"ok": true}))
            }
            ("POST", "/api/agents/connect") => {
                let v = req.json().map_err(bad)?;
                let c = connect::find(v["id"].as_str().unwrap_or(""))
                    .ok_or_else(|| bad("unknown program".into()))?;
                let home = cm_core::home::home().ok_or_else(|| bad("no home folder".into()))?;
                let done = connect::connect(c, &home, &connect::program()).map_err(bad)?;
                Ok(json!({"ok": true, "summary": done}))
            }
            ("POST", "/api/ui/result") => {
                let v = req.json().map_err(bad)?;
                let id = v["id"].as_str().ok_or_else(|| bad("id required".into()))?;
                st.ui
                    .resolve(id, v.get("result").cloned().unwrap_or(Value::Null));
                Ok(json!({"ok": true}))
            }
            ("GET", "/api/settings") => Ok(json!({
                "agent": agent::key_status(&st.root),
                // The full path, because a downloaded RustCut is not a command on PATH.
                "program": std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "rustcut".into()),
            })),
            ("POST", "/api/settings") => {
                let v = req.json().map_err(bad)?;
                let mut patch = json!({});
                let cfg = agent::read_config();
                // Which provider this request is about: named, or the current one.
                let pid = match v["provider"].as_str() {
                    Some(p) => {
                        let prov = cm_director::providers::get(p)
                            .ok_or_else(|| bad(format!("unknown provider '{p}'")))?;
                        patch["provider"] = json!(prov.id);
                        prov.id.to_string()
                    }
                    None => agent::key_status(&st.root)["provider"]
                        .as_str()
                        .unwrap_or("anthropic")
                        .to_string(),
                };
                let merge = |patch: &mut Value, field: &str, val: Value| {
                    let mut m = cfg[field].as_object().cloned().unwrap_or_default();
                    if val.is_null() {
                        m.remove(&pid);
                    } else {
                        m.insert(pid.clone(), val);
                    }
                    patch[field] = Value::Object(m);
                };
                let key = v.get("api_key").or_else(|| v.get("anthropic_api_key"));
                if let Some(k) = key {
                    let k = k.as_str().map(str::trim).unwrap_or("");
                    if !k.is_empty() && (k.len() < 16 || k.contains(char::is_whitespace)) {
                        return Err(bad("that does not look like an API key".into()));
                    }
                    merge(
                        &mut patch,
                        "api_keys",
                        if k.is_empty() { Value::Null } else { json!(k) },
                    );
                    if pid == "anthropic" && k.is_empty() {
                        patch["anthropic_api_key"] = Value::Null;
                    }
                }
                if let Some(m) = v["model"].as_str() {
                    merge(
                        &mut patch,
                        "models",
                        if m.trim().is_empty() {
                            Value::Null
                        } else {
                            json!(m.trim())
                        },
                    );
                    if pid == "anthropic" {
                        patch["model"] = Value::Null; // superseded by models.anthropic
                    }
                }
                if let Some(u) = v["base_url"].as_str() {
                    let u = u.trim();
                    if !(u.is_empty() || u.starts_with("http://") || u.starts_with("https://")) {
                        return Err(bad(
                            "the server address must start with http:// or https://".into(),
                        ));
                    }
                    merge(
                        &mut patch,
                        "base_urls",
                        if u.is_empty() { Value::Null } else { json!(u) },
                    );
                }
                agent::write_config(&patch).map_err(|e| (500, e))?;
                if !self.agent_busy.load(Ordering::Relaxed) {
                    *self.agent.lock().unwrap() = None; // pick up the new key/model
                }
                Ok(json!({"ok": true, "agent": agent::key_status(&st.root)}))
            }
            ("POST", "/api/agent") => {
                let v = req.json().map_err(bad)?;
                self.start_agent(Turn::parse(st, &v).map_err(bad)?)
            }
            ("POST", "/api/agent/stop") => {
                self.agent_cancel.store(true, Ordering::Relaxed);
                Ok(json!({"ok": true}))
            }
            ("POST", "/api/agent/reset") => {
                if self.agent_busy.load(Ordering::Relaxed) {
                    return Err((409, "the agent is working; stop it first".into()));
                }
                if let Some(a) = self.agent.lock().unwrap().as_mut() {
                    a.reset();
                }
                chat::clear_history(st).map_err(|e| (500, e))?;
                Ok(json!({"ok": true}))
            }
            ("POST", "/api/demo") => {
                let st2 = st.clone();
                let dir = st.root.join("rustcut-demo");
                std::thread::spawn(move || {
                    st2.bus.emit(json!({"type": "demo", "state": "started"}));
                    let r = cm_director::run_demo(&st2, &dir, true);
                    st2.bus.emit(json!({"type": "demo", "state": if r.is_ok() { "done" } else { "failed" }, "result": r.as_ref().ok(), "error": r.as_ref().err()}));
                });
                Ok(json!({"ok": true, "started": true}))
            }
            ("GET", "/api/agent/history") => chat::history(st).map_err(|e| (409, e)),
            ("GET", "/api/agent") => Ok(
                json!({"busy": self.agent_busy.load(Ordering::Relaxed), "key": agent::key_status(&st.root)}),
            ),
            _ => Err((404, format!("no route {} {}", req.method, req.path))),
        }
    }

    fn start_agent(&self, turn: Turn) -> Result<Value, (u16, String)> {
        if self.agent_busy.swap(true, Ordering::SeqCst) {
            return Err((409, "the agent is already working; stop it or wait".into()));
        }
        let taken = self.agent.lock().unwrap().take();
        let agent = match taken {
            Some(a) => a,
            None => match Agent::from_env(&self.studio.root) {
                Ok(a) => a,
                Err(e) => {
                    self.agent_busy.store(false, Ordering::SeqCst);
                    return Err((400, e));
                }
            },
        };
        self.agent_cancel.store(false, Ordering::SeqCst);
        let (studio, cancel, slot, busy) = (
            self.studio.clone(),
            self.agent_cancel.clone(),
            self.agent.clone(),
            self.agent_busy.clone(),
        );
        std::thread::spawn(move || {
            let mut a = agent;
            studio
                .bus
                .emit(json!({"type": "agent", "kind": "user", "text": turn.text, "attachments": turn.attachments}));
            let _ = a.run_turn(&studio, &turn, &cancel);
            let mut g = slot.lock().unwrap();
            if g.is_none() {
                *g = Some(a); // unless settings replaced it meanwhile
            }
            busy.store(false, Ordering::SeqCst);
        });
        Ok(json!({"ok": true, "started": true}))
    }
}

/// Answer a request whose body was not read, and close.
fn refuse(mut s: TcpStream, mut conn: http::Conn, code: u16, error: String) {
    http::close_after();
    json(&mut s, code, &json!({"error": error}));
    conn.finish();
}

/// Resolve `rel` inside `dir`, refusing anything that escapes it.
pub fn confined(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.trim_start_matches('/');
    if rel.split(['/', '\\']).any(|c| c == "..")
        || Path::new(rel).is_absolute()
        || rel.contains(':')
    {
        return None;
    }
    let base = dir.canonicalize().ok()?;
    let p = base.join(rel).canonicalize().ok()?;
    p.starts_with(&base).then_some(p)
}
