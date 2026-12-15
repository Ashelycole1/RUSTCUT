//! The in-app director agent: Claude driving the editor through the same tool
//! registry every other surface uses, including the `ui_*` tools that move
//! the on-screen cursor, switch frames, click and type in the editor tab.
//!
//! Transport is the Messages API over raw HTTP (Rust has no official SDK),
//! sent through the system `curl` so the binary needs no TLS stack. The API
//! key is passed in a temporary header file, never on the command line, and is
//! never logged or echoed.

use crate::studio::Studio;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const MAX_RESULT_CHARS: usize = 60_000;

// ---------------------------------------------------------------- credentials

/// How the agent authenticates. The secret is private and never serialized.
#[derive(Clone)]
pub struct Credential {
    secret: String,
    bearer: bool,
    pub source: &'static str,
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Credential({}, redacted)", self.source)
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// `~/.cinemind/config.json`.
pub fn config_path() -> Option<PathBuf> {
    home().map(|h| h.join(".cinemind").join("config.json"))
}

pub fn read_config() -> Value {
    config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

/// Merge `patch` into the config file (keys with null values are removed).
pub fn write_config(patch: &Value) -> Result<(), String> {
    let p = config_path().ok_or("no home directory")?;
    let mut cfg = read_config();
    if let (Some(c), Some(pm)) = (cfg.as_object_mut(), patch.as_object()) {
        for (k, v) in pm {
            if v.is_null() {
                c.remove(k);
            } else {
                c.insert(k.clone(), v.clone());
            }
        }
    }
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, serde_json::to_string_pretty(&cfg).unwrap()).map_err(|e| e.to_string())
}

fn dotenv(root: &Path, key: &str) -> Option<String> {
    for f in [".env.local", ".env"] {
        if let Ok(s) = std::fs::read_to_string(root.join(f)) {
            for line in s.lines() {
                let line = line.trim().trim_start_matches("export ");
                if let Some(v) = line
                    .strip_prefix(key)
                    .and_then(|r| r.trim_start().strip_prefix('='))
                {
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Find a credential: env, then `.env.local` in the workspace root, then
/// `~/.cinemind/config.json`.
pub fn find_credential(root: &Path) -> Option<Credential> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if let Some(k) = env("ANTHROPIC_API_KEY") {
        return Some(Credential {
            secret: k,
            bearer: false,
            source: "env",
        });
    }
    if let Some(k) = env("ANTHROPIC_AUTH_TOKEN") {
        return Some(Credential {
            secret: k,
            bearer: true,
            source: "env",
        });
    }
    if let Some(k) = dotenv(root, "ANTHROPIC_API_KEY") {
        return Some(Credential {
            secret: k,
            bearer: false,
            source: ".env.local",
        });
    }
    if let Some(k) = read_config()["anthropic_api_key"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        return Some(Credential {
            secret: k.to_string(),
            bearer: false,
            source: "config",
        });
    }
    None
}

/// Safe status for UIs: whether a key exists and where from. Never the key.
pub fn key_status(root: &Path) -> Value {
    let c = find_credential(root);
    json!({"configured": c.is_some(), "source": c.map(|c| c.source), "model": model_from_env()})
}

fn model_from_env() -> String {
    std::env::var("CINEMIND_MODEL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| read_config()["model"].as_str().map(String::from))
        .unwrap_or_else(|| DEFAULT_MODEL.into())
}

// ---------------------------------------------------------------- transport

/// Sends one Messages API request body and returns the parsed response.
pub trait Transport: Send {
    fn send(&mut self, body: &Value) -> Result<Value, String>;
}

/// Real transport: HTTPS via the system curl, with retries on overload.
pub struct CurlTransport {
    pub cred: Credential,
    pub base_url: String,
}

impl CurlTransport {
    pub fn new(cred: Credential) -> Self {
        let base_url = std::env::var("ANTHROPIC_BASE_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".into());
        CurlTransport {
            cred,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    fn once(&self, body: &Value) -> Result<(u16, String), String> {
        let tmp = std::env::temp_dir().join(format!("cinemind-{}-{}", std::process::id(), uniq()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let hdr = tmp.join("h");
        let req = tmp.join("b.json");
        let auth = if self.cred.bearer {
            format!("Authorization: Bearer {}", self.cred.secret)
        } else {
            format!("x-api-key: {}", self.cred.secret)
        };
        let headers = format!("{auth}\ncontent-type: application/json\nanthropic-version: {API_VERSION}\nanthropic-beta: {FALLBACK_BETA}\n");
        let r = (|| {
            std::fs::write(&hdr, headers).map_err(|e| e.to_string())?;
            std::fs::write(&req, serde_json::to_vec(body).unwrap()).map_err(|e| e.to_string())?;
            let o = Command::new("curl")
                .args([
                    "-sS",
                    "--max-time",
                    "900",
                    "-X",
                    "POST",
                    "-w",
                    "\n%{http_code}",
                ])
                .arg("-H")
                .arg(format!("@{}", hdr.display()))
                .arg("--data-binary")
                .arg(format!("@{}", req.display()))
                .arg(format!("{}/v1/messages", self.base_url))
                .output()
                .map_err(|e| format!("curl not available: {e}"))?;
            if !o.status.success() && o.stdout.is_empty() {
                return Err(format!(
                    "network error: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                ));
            }
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let (b, code) = text.rsplit_once('\n').unwrap_or(("", &text));
            Ok((code.trim().parse().unwrap_or(0), b.to_string()))
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        r
    }
}

fn uniq() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

impl Transport for CurlTransport {
    fn send(&mut self, body: &Value) -> Result<Value, String> {
        let mut wait = 2u64;
        let mut last = String::new();
        for attempt in 0..5 {
            match self.once(body) {
                Ok((200, b)) => {
                    return serde_json::from_str(&b).map_err(|e| format!("bad API response: {e}"))
                }
                Ok((code, b)) => {
                    let msg = serde_json::from_str::<Value>(&b)
                        .ok()
                        .and_then(|v| v["error"]["message"].as_str().map(String::from))
                        .unwrap_or_else(|| b.chars().take(300).collect());
                    last = format!("API {code}: {msg}");
                    if !matches!(code, 0 | 408 | 429 | 500 | 502 | 503 | 504 | 529) {
                        return Err(match code {
                            401 => "API key rejected (401). Set a valid key in Settings or ANTHROPIC_API_KEY.".into(),
                            _ => last,
                        });
                    }
                }
                Err(e) => last = e,
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_secs(wait));
                wait = (wait * 2).min(30);
            }
        }
        Err(last)
    }
}

// ---------------------------------------------------------------- the agent

pub const SYSTEM_PROMPT: &str = r#"You are Cinemind's director: an expert video editor working inside the Cinemind editor alongside the user. You edit by calling tools; every edit is an undoable operation on a project file, and the user watches you work live in the editor tab.

How you work:
- Understand the goal first. Record it with project_set_brief, read the recommended skill with skills_read, and write a short plan with project_write_plan before assembling anything substantial.
- Look before and after you cut. Use review_render_frame and review_contact_sheet to see the actual pixels, analyze_* tools to measure (transcript, silence, scenes, beats, loudness), and project_inspect for ids and times. Never guess ids.
- Edit like a professional: a hook in the first 2 seconds, cuts on beats or sentence boundaries, captions inside the safe area, music ducked under speech, loudness normalized for the platform.
- Before you call it done, run review_run_critic and fix every error and warning it reports, then export with export_render when the user wants a file.

The editor UI is yours to drive. The user sees an AI cursor that follows your ui_* calls:
- Frames (screens): brief, storyboard, timeline, preview, motion, captions, audio, assets, critic, export, agent. Switch with ui_navigate.
- ui_snapshot lists what is on screen with data-cm ids; ui_click, ui_type, ui_drag, ui_scroll, ui_key and ui_point act on those ids; ui_seek moves the playhead; ui_say shows a short caption next to the cursor.
- Use the UI to show the user what you are doing (navigate to the frame you are editing, seek to the moment you changed, point at the result). The edit tools are the source of truth; the UI is for showing and for things only the UI can do.
- If no editor tab is open, ui_* tools fail fast; keep editing with the other tools.

Talk like a calm senior editor: short updates, concrete choices and why, no filler. When something is ambiguous and would change the cut, ask one question; otherwise make the call and say what you chose. Use only licensed assets the tools fetch; credit them with export_credits."#;

/// One conversation with the director agent.
pub struct Agent {
    pub model: String,
    pub effort: String,
    pub max_steps: usize,
    pub messages: Vec<Value>,
    transport: Box<dyn Transport>,
    tools: Vec<Value>,
}

/// What the agent finished with.
#[derive(Debug, Clone)]
pub struct TurnResult {
    pub text: String,
    pub steps: usize,
    pub stop_reason: String,
}

impl Agent {
    pub fn new(transport: Box<dyn Transport>) -> Self {
        let tools = crate::tool_specs();
        Agent {
            model: model_from_env(),
            effort: std::env::var("CINEMIND_EFFORT").unwrap_or_else(|_| "high".into()),
            max_steps: 80,
            messages: vec![],
            transport,
            tools,
        }
    }

    /// Agent backed by the real API, if a credential is configured.
    pub fn from_env(root: &Path) -> Result<Self, String> {
        let cred = find_credential(root).ok_or("No Anthropic API key. Add one in Settings, set ANTHROPIC_API_KEY, or put it in .env.local.")?;
        Ok(Agent::new(Box::new(CurlTransport::new(cred))))
    }

    pub fn reset(&mut self) {
        self.messages.clear();
    }

    pub fn request_body(&self) -> Value {
        json!({
            "model": self.model,
            "max_tokens": 16000,
            "system": SYSTEM_PROMPT,
            "tools": self.tools,
            "messages": self.messages,
            "thinking": {"type": "adaptive", "display": "summarized"},
            "output_config": {"effort": self.effort},
            "cache_control": {"type": "ephemeral"},
            "fallbacks": "default",
        })
    }

    /// Run one user turn to completion: model ↔ tools until the model stops.
    /// Progress streams to the studio bus as `agent` events.
    pub fn run(
        &mut self,
        st: &Studio,
        user: &str,
        cancel: &AtomicBool,
    ) -> Result<TurnResult, String> {
        let emit = |kind: &str, extra: Value| {
            let mut e = json!({"type": "agent", "kind": kind});
            if let (Some(o), Some(x)) = (e.as_object_mut(), extra.as_object()) {
                o.extend(x.clone());
            }
            st.bus.emit(e);
        };
        let content = format!("{}\n\n{user}", state_note(st));
        self.messages
            .push(json!({"role": "user", "content": content}));
        emit("status", json!({"text": "thinking"}));

        let mut final_text = String::new();
        for step in 1..=self.max_steps {
            if cancel.load(Ordering::Relaxed) {
                emit(
                    "done",
                    json!({"text": "Stopped.", "stop_reason": "cancelled"}),
                );
                return Ok(TurnResult {
                    text: "Stopped.".into(),
                    steps: step - 1,
                    stop_reason: "cancelled".into(),
                });
            }
            let resp = match self.transport.send(&self.request_body()) {
                Ok(r) => r,
                Err(e) => {
                    // Keep the conversation valid: drop the dangling user turn on a first-step failure.
                    if step == 1 {
                        self.messages.pop();
                    }
                    emit("error", json!({"text": e}));
                    return Err(e);
                }
            };
            let blocks = resp["content"].as_array().cloned().unwrap_or_default();
            let stop = resp["stop_reason"].as_str().unwrap_or("").to_string();
            // Append the full content unchanged (thinking and fallback blocks included).
            self.messages
                .push(json!({"role": "assistant", "content": blocks}));

            let mut calls = vec![];
            for b in &blocks {
                match b["type"].as_str() {
                    Some("text") => {
                        let t = b["text"].as_str().unwrap_or("");
                        if !t.trim().is_empty() {
                            final_text = t.to_string();
                            emit("text", json!({"text": t}));
                        }
                    }
                    Some("thinking") => {
                        let t = b["thinking"].as_str().unwrap_or("");
                        if !t.trim().is_empty() {
                            emit("thinking", json!({"text": t}));
                        }
                    }
                    Some("tool_use") => calls.push(b.clone()),
                    _ => {}
                }
            }
            if let Some(u) = resp.get("usage") {
                emit("usage", json!({"usage": u, "model": resp["model"]}));
            }

            match stop.as_str() {
                "refusal" => {
                    let why = resp["stop_details"]["explanation"]
                        .as_str()
                        .unwrap_or("The model declined this request.");
                    emit("done", json!({"text": why, "stop_reason": "refusal"}));
                    return Ok(TurnResult {
                        text: why.into(),
                        steps: step,
                        stop_reason: stop,
                    });
                }
                "pause_turn" => continue,
                _ => {}
            }
            if calls.is_empty() {
                if stop == "max_tokens" {
                    self.messages
                        .push(json!({"role": "user", "content": "Continue."}));
                    continue;
                }
                emit("done", json!({"text": final_text, "stop_reason": stop}));
                return Ok(TurnResult {
                    text: final_text,
                    steps: step,
                    stop_reason: stop,
                });
            }

            // Run every call and return all results in one user message.
            let mut results = vec![];
            for c in &calls {
                let id = c["id"].as_str().unwrap_or("");
                let name = c["name"].as_str().unwrap_or("");
                let input = c.get("input").cloned().unwrap_or_else(|| json!({}));
                if stop == "max_tokens" && !input.is_object() {
                    results.push(json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "Tool input was cut off. Retry with a smaller input."}));
                    continue;
                }
                emit("tool", json!({"id": id, "name": name, "input": input}));
                let r = if cancel.load(Ordering::Relaxed) {
                    Err("Stopped by the user.".to_string())
                } else {
                    crate::tools::call(st, name, &input, "agent")
                };
                match r {
                    Ok(o) => {
                        emit(
                            "tool_result",
                            json!({"id": id, "name": name, "ok": true, "summary": o.summary}),
                        );
                        let mut text = format!(
                            "{}\n{}",
                            o.summary,
                            serde_json::to_string(&o.data).unwrap_or_default()
                        );
                        if text.len() > MAX_RESULT_CHARS {
                            let cut = (0..=MAX_RESULT_CHARS)
                                .rev()
                                .find(|i| text.is_char_boundary(*i))
                                .unwrap_or(0);
                            text.truncate(cut);
                            text.push_str(
                                "\n…[truncated; use project_inspect or narrower queries]",
                            );
                        }
                        let mut content = vec![json!({"type": "text", "text": text})];
                        if let Some(img) = o.image.as_ref().and_then(|p| image_block(p)) {
                            content.push(img);
                        }
                        results.push(
                            json!({"type": "tool_result", "tool_use_id": id, "content": content}),
                        );
                    }
                    Err(e) => {
                        emit(
                            "tool_result",
                            json!({"id": id, "name": name, "ok": false, "summary": e}),
                        );
                        results.push(json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": e}));
                    }
                }
            }
            self.messages
                .push(json!({"role": "user", "content": results}));
        }
        let t = format!(
            "Stopped after {} steps. Say \"continue\" to keep going.",
            self.max_steps
        );
        emit("done", json!({"text": t, "stop_reason": "max_steps"}));
        Ok(TurnResult {
            text: t,
            steps: self.max_steps,
            stop_reason: "max_steps".into(),
        })
    }
}

/// A short, volatile note about the editor state, sent with each user turn
/// (kept out of the system prompt so the cached prefix stays stable).
fn state_note(st: &Studio) -> String {
    let proj = st.ws.lock().unwrap().as_ref().map(|ws| {
        let p = &ws.project;
        let clips: usize = p.tracks.iter().map(|t| t.clips.len()).sum();
        format!(
            "project \"{}\" at {} ({}x{}, {} tracks, {} clips, {} assets)",
            p.name,
            ws.file.display(),
            p.settings.width,
            p.settings.height,
            p.tracks.len(),
            clips,
            p.assets.len()
        )
    });
    let tabs = *st.ui.tabs.lock().unwrap();
    format!(
        "<editor_state>{}; editor tabs connected: {}</editor_state>",
        proj.unwrap_or_else(|| "no project open (create or open one first)".into()),
        tabs
    )
}

/// Frame image → base64 JPEG content block, downscaled to fit 1024 px.
fn image_block(p: &Path) -> Option<Value> {
    let (mime, data) = encode_image(p)?;
    Some(json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}}))
}

/// Downscale an image to fit 1024 px and base64 it: `(mime, data)`.
pub fn encode_image(p: &Path) -> Option<(&'static str, String)> {
    let tmp = std::env::temp_dir().join(format!(
        "cinemind-img-{}-{}.jpg",
        std::process::id(),
        uniq()
    ));
    let scaled = cm_media::ffmpeg::run(&[
        "-y".into(),
        "-i".into(),
        p.display().to_string(),
        "-vf".into(),
        "scale='min(1024,iw)':'min(1024,ih)':force_original_aspect_ratio=decrease".into(),
        "-q:v".into(),
        "4".into(),
        "-frames:v".into(),
        "1".into(),
        tmp.display().to_string(),
    ])
    .is_ok();
    let (bytes, mime) = if scaled {
        (std::fs::read(&tmp).ok()?, "image/jpeg")
    } else {
        (std::fs::read(p).ok()?, "image/png")
    };
    let _ = std::fs::remove_file(&tmp);
    if bytes.len() > 4_500_000 {
        return None;
    }
    Some((mime, b64(&bytes)))
}

/// Standard base64 (RFC 4648, padded).
pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(super::b64(i.as_bytes()), o);
        }
    }
}
