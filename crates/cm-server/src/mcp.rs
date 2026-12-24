//! MCP over stdio (JSON-RPC 2.0, one message per line).
//!
//! If a RustCut server is running, tool calls are proxied to it with
//! `actor = "mcp"`, so the person watching the editor sees the AI cursor and
//! every edit live. Otherwise the tools run against an in-process studio.

use crate::discovery::Discovery;
use crate::http::{CallError, Client};
use cm_director::{agent, Shared, Studio};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

pub struct Mcp {
    client: Client,
    root: PathBuf,
    local: Option<Shared>,
    /// Whether an editor server is running, kept fresh in the background.
    server: Discovery,
    /// The last call ran in the editor server.
    proxied: bool,
}

/// What came of handing a call to the editor server.
enum Proxied {
    Done(bool, String, Value, Option<PathBuf>),
    /// Nothing answered the connection, so the call was never sent.
    NoServer,
}

const INSTRUCTIONS: &str = "RustCut is an AI-native video editor. Edit with the director tools: \
project_create/project_open first, then assets_import, analyze_*, timeline_*, fx_*, text_*, audio_*. \
Send known edits together with project_batch: one round trip, one undo step, all or nothing; later calls can use \
earlier results as \"$0.clip_id\", and a last project_inspect or review_contact_sheet returns the outcome in the same reply. \
On a long edit narrow project_inspect with clips_from, clips_to, track_id and fields=brief. \
Look at results with review_render_frame / review_contact_sheet, and run review_run_critic before export_render. \
When the editor is open (rustcut serve --open), ui_* tools drive its screen: ui_navigate between frames, \
ui_snapshot to see data-cm ids, ui_click/ui_type/ui_drag to operate it. Skills (resources) hold editing playbooks.";

impl Mcp {
    pub fn new(root: PathBuf, port: u16) -> Self {
        Mcp {
            client: Client::new(port),
            root,
            local: None,
            server: Discovery::start(port),
            proxied: false,
        }
    }

    fn studio(&mut self) -> Shared {
        self.local
            .get_or_insert_with(|| Studio::new(self.root.clone()))
            .clone()
    }

    /// The in-process studio takes over from the editor server: read the file
    /// again, because the server may have changed it since.
    fn take_over(&mut self) {
        if !std::mem::take(&mut self.proxied) {
            return;
        }
        let Some(st) = &self.local else { return };
        let file = st.with(|ws| Ok(ws.file.clone()));
        if let Err(e) = file.and_then(|f| st.open(&f)) {
            eprintln!("rustcut mcp: could not reopen the project: {e}");
        }
    }

    /// Hand edits made in process to the editor server through the file.
    fn hand_over(&mut self) {
        if std::mem::replace(&mut self.proxied, true) {
            return;
        }
        if let Some(Err(e)) = self.local.as_ref().map(|st| st.flush()) {
            eprintln!("rustcut mcp: could not save before using the editor: {e}");
        }
    }

    /// Serve until stdin closes, then save.
    pub fn run(&mut self) {
        let stdin = std::io::stdin();
        let mut out = std::io::stdout();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let reply = match serde_json::from_str::<Value>(&line) {
                Ok(msg) => self.handle(&msg),
                Err(e) => Some(
                    json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}}),
                ),
            };
            if let Some(r) = reply {
                let _ = writeln!(out, "{r}");
                let _ = out.flush();
            }
        }
        if let Some(Err(e)) = self.local.as_ref().map(|st| st.flush()) {
            eprintln!("rustcut mcp: the last edits were not saved: {e}");
        }
    }

    /// One JSON-RPC message in, at most one out (none for notifications).
    pub fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned()?;
        let method = msg["method"].as_str().unwrap_or("");
        let p = &msg["params"];
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {"listChanged": false}, "resources": {"listChanged": false}, "prompts": {"listChanged": false}},
                "serverInfo": {"name": "rustcut", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(
                json!({"tools": cm_director::tool_specs().into_iter().map(|t| json!({"name": t["name"], "description": t["description"], "inputSchema": t["input_schema"]})).collect::<Vec<_>>()}),
            ),
            "tools/call" => Ok(self.call(
                p["name"].as_str().unwrap_or(""),
                p.get("arguments").cloned().unwrap_or_else(|| json!({})),
            )),
            "resources/list" => Ok(
                json!({"resources": cm_skills::load(Some(&self.root.join("skills"))).iter().map(|s| json!({
                "uri": format!("rustcut://skills/{}", s.name), "name": s.name, "description": s.description, "mimeType": "text/markdown"
            })).collect::<Vec<_>>()}),
            ),
            "resources/read" => {
                let uri = p["uri"].as_str().unwrap_or("");
                let name = uri
                    .strip_prefix("rustcut://skills/")
                    .or_else(|| uri.strip_prefix("cinemind://skills/"))
                    .unwrap_or("");
                match cm_skills::load(Some(&self.root.join("skills")))
                    .into_iter()
                    .find(|s| s.name == name)
                {
                    Some(s) => Ok(
                        json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": s.body}]}),
                    ),
                    None => Err((-32002, format!("no resource '{uri}'"))),
                }
            }
            "prompts/list" => Ok(
                json!({"prompts": [{"name": "direct", "description": "Edit a video end to end as RustCut's director", "arguments": [{"name": "goal", "description": "What the video should achieve", "required": true}]}]}),
            ),
            "prompts/get" => {
                let goal = p["arguments"]["goal"]
                    .as_str()
                    .unwrap_or("Make a great short video from the project's media.");
                Ok(
                    json!({"description": "RustCut director", "messages": [{"role": "user", "content": {"type": "text", "text": format!("{}\n\nGoal: {goal}", agent::SYSTEM_PROMPT)}}]}),
                )
            }
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, m)) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}})
            }
        })
    }

    /// Run the call in the editor server, so the person watching sees it live.
    fn proxy(&mut self, name: &str, args: &Value) -> Proxied {
        let r = self.client.request(
            "POST",
            &format!("/api/tools/{name}?actor=mcp"),
            Some(args),
            Duration::from_secs(3600),
        );
        match r {
            Ok((200, body)) => {
                let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                Proxied::Done(
                    true,
                    v["summary"].as_str().unwrap_or("").to_string(),
                    v["data"].clone(),
                    v["image_path"].as_str().map(PathBuf::from),
                )
            }
            Ok((_, body)) => {
                let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let e = v["error"].as_str().unwrap_or("request failed").to_string();
                Proxied::Done(false, e, Value::Null, None)
            }
            Err(CallError::NotSent(_)) => Proxied::NoServer,
            Err(CallError::Lost(e)) => Proxied::Done(
                false,
                format!("The RustCut editor stopped answering during '{name}' ({e}). The edit may or may not have been made: call project_inspect before repeating it."),
                Value::Null,
                None,
            ),
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        let proxied = if self.server.is_up() {
            self.hand_over();
            self.proxy(name, &args)
        } else {
            Proxied::NoServer
        };
        let (ok, summary, data, image) = match proxied {
            Proxied::Done(ok, summary, data, image) => (ok, summary, data, image),
            Proxied::NoServer => {
                self.server.mark_down();
                self.take_over();
                let st = self.studio();
                match cm_director::call(&st, name, &args, "mcp") {
                    Ok(o) => (true, o.summary, o.data, o.image),
                    Err(e) => (false, e, Value::Null, None),
                }
            }
        };
        let mut content = vec![
            json!({"type": "text", "text": if ok { format!("{summary}\n{}", serde_json::to_string(&data).unwrap_or_default()) } else { summary }}),
        ];
        if let Some((mime, b64)) = image.as_deref().and_then(agent::encode_image) {
            content.push(json!({"type": "image", "data": b64, "mimeType": mime}));
        }
        json!({"content": content, "isError": !ok})
    }
}
