//! MCP over stdio (JSON-RPC 2.0, one message per line).
//!
//! If a Cinemind server is running, tool calls are proxied to it with
//! `actor = "mcp"`, so the person watching the editor sees the AI cursor and
//! every edit live. Otherwise the tools run against an in-process studio.

use crate::http::local_request;
use cm_director::{agent, Shared, Studio};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

pub struct Mcp {
    port: u16,
    root: PathBuf,
    local: Option<Shared>,
}

const INSTRUCTIONS: &str = "Cinemind is an AI-native video editor. Edit with the director tools: \
project_create/project_open first, then assets_import, analyze_*, timeline_*, fx_*, text_*, audio_*. \
Look at results with review_render_frame / review_contact_sheet, and run review_run_critic before export_render. \
When the editor is open (cinemind serve --open), ui_* tools drive its screen: ui_navigate between frames, \
ui_snapshot to see data-cm ids, ui_click/ui_type/ui_drag to operate it. Skills (resources) hold editing playbooks.";

impl Mcp {
    pub fn new(root: PathBuf, port: u16) -> Self {
        Mcp {
            port,
            root,
            local: None,
        }
    }

    fn server_up(&self) -> bool {
        matches!(
            local_request(
                self.port,
                "GET",
                "/api/health",
                None,
                Duration::from_secs(2)
            ),
            Ok((200, _))
        )
    }

    fn studio(&mut self) -> Shared {
        self.local
            .get_or_insert_with(|| Studio::new(self.root.clone()))
            .clone()
    }

    /// Serve until stdin closes.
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
                "serverInfo": {"name": "cinemind", "version": env!("CARGO_PKG_VERSION")},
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
                "uri": format!("cinemind://skills/{}", s.name), "name": s.name, "description": s.description, "mimeType": "text/markdown"
            })).collect::<Vec<_>>()}),
            ),
            "resources/read" => {
                let uri = p["uri"].as_str().unwrap_or("");
                let name = uri.strip_prefix("cinemind://skills/").unwrap_or("");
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
                json!({"prompts": [{"name": "direct", "description": "Edit a video end to end as Cinemind's director", "arguments": [{"name": "goal", "description": "What the video should achieve", "required": true}]}]}),
            ),
            "prompts/get" => {
                let goal = p["arguments"]["goal"]
                    .as_str()
                    .unwrap_or("Make a great short video from the project's media.");
                Ok(
                    json!({"description": "Cinemind director", "messages": [{"role": "user", "content": {"type": "text", "text": format!("{}\n\nGoal: {goal}", agent::SYSTEM_PROMPT)}}]}),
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

    fn call(&mut self, name: &str, args: Value) -> Value {
        let (ok, summary, data, image) = if self.server_up() {
            match local_request(
                self.port,
                "POST",
                &format!("/api/tools/{name}?actor=mcp"),
                Some(&args),
                Duration::from_secs(3600),
            ) {
                Ok((code, body)) => {
                    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    if code == 200 {
                        (
                            true,
                            v["summary"].as_str().unwrap_or("").to_string(),
                            v["data"].clone(),
                            v["image_path"].as_str().map(PathBuf::from),
                        )
                    } else {
                        (
                            false,
                            v["error"].as_str().unwrap_or("request failed").to_string(),
                            Value::Null,
                            None,
                        )
                    }
                }
                Err(e) => (
                    false,
                    format!("Cinemind server error: {e}"),
                    Value::Null,
                    None,
                ),
            }
        } else {
            let st = self.studio();
            match cm_director::call(&st, name, &args, "mcp") {
                Ok(o) => (true, o.summary, o.data, o.image),
                Err(e) => (false, e, Value::Null, None),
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
