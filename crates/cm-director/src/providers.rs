//! Model providers for the in-app agent.
//!
//! The agent keeps one conversation shape (Messages API content blocks). Anthropic
//! receives it as is; every other provider speaks the OpenAI-style Chat Completions
//! API, so the request and the response are translated at the wire. That one
//! adapter covers OpenAI, OpenRouter, Google Gemini, Groq, DeepSeek, Mistral, xAI,
//! local Ollama and any other OpenAI-compatible endpoint.

use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// `POST {base}/v1/messages`.
    Anthropic,
    /// `POST {base}/chat/completions`.
    OpenAi,
}

#[derive(Debug)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub wire: Wire,
    pub base_url: &'static str,
    /// Environment variables that may hold the key, first match wins.
    pub key_envs: &'static [&'static str],
    /// A model to start with; people pick their own in Settings.
    pub default_model: &'static str,
    /// Local servers run without a key.
    pub needs_key: bool,
    /// The request field for the output-token limit.
    pub max_tokens_field: &'static str,
    pub key_url: &'static str,
}

const fn openai_like(
    id: &'static str,
    name: &'static str,
    base_url: &'static str,
    key_envs: &'static [&'static str],
    default_model: &'static str,
    key_url: &'static str,
) -> Provider {
    Provider {
        id,
        name,
        wire: Wire::OpenAi,
        base_url,
        key_envs,
        default_model,
        needs_key: true,
        max_tokens_field: "max_tokens",
        key_url,
    }
}

/// In order of preference when no provider is chosen and several keys exist.
pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "anthropic",
        name: "Anthropic (Claude)",
        wire: Wire::Anthropic,
        base_url: "https://api.anthropic.com",
        key_envs: &["ANTHROPIC_API_KEY"],
        default_model: "claude-opus-5-5",
        needs_key: true,
        max_tokens_field: "max_tokens",
        key_url: "https://console.anthropic.com/settings/keys",
    },
    Provider {
        max_tokens_field: "max_completion_tokens",
        ..openai_like(
            "openai",
            "OpenAI",
            "https://api.openai.com/v1",
            &["OPENAI_API_KEY"],
            "gpt-5",
            "https://platform.openai.com/api-keys",
        )
    },
    openai_like(
        "openrouter",
        "OpenRouter (hundreds of models)",
        "https://openrouter.ai/api/v1",
        &["OPENROUTER_API_KEY"],
        "openrouter/auto",
        "https://openrouter.ai/keys",
    ),
    openai_like(
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "gemini-2.5-pro",
        "https://aistudio.google.com/apikey",
    ),
    openai_like(
        "groq",
        "Groq",
        "https://api.groq.com/openai/v1",
        &["GROQ_API_KEY"],
        "llama-3.3-70b-versatile",
        "https://console.groq.com/keys",
    ),
    openai_like(
        "deepseek",
        "DeepSeek",
        "https://api.deepseek.com/v1",
        &["DEEPSEEK_API_KEY"],
        "deepseek-chat",
        "https://platform.deepseek.com/api_keys",
    ),
    openai_like(
        "mistral",
        "Mistral",
        "https://api.mistral.ai/v1",
        &["MISTRAL_API_KEY"],
        "mistral-large-latest",
        "https://console.mistral.ai/api-keys",
    ),
    openai_like(
        "xai",
        "xAI (Grok)",
        "https://api.x.ai/v1",
        &["XAI_API_KEY"],
        "grok-4",
        "https://console.x.ai",
    ),
    Provider {
        needs_key: false,
        ..openai_like(
            "ollama",
            "Ollama (local, no key)",
            "http://127.0.0.1:11434/v1",
            &["OLLAMA_API_KEY"],
            "llama3.1",
            "https://ollama.com/download",
        )
    },
    Provider {
        needs_key: false,
        ..openai_like(
            "custom",
            "Any OpenAI-compatible server",
            "http://127.0.0.1:8000/v1",
            &["RUSTCUT_API_KEY", "CINEMIND_API_KEY"],
            "",
            "",
        )
    },
];

pub fn get(id: &str) -> Option<&'static Provider> {
    let id = id.trim().to_ascii_lowercase();
    PROVIDERS.iter().find(|p| p.id == id)
}

/// Choose a provider and its key. `chosen` names one explicitly; otherwise the
/// first provider (in [`PROVIDERS`] order) that has a key wins. `lookup` maps an
/// environment-variable name to a key from wherever keys are kept.
pub fn pick(
    chosen: Option<&str>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<(&'static Provider, String)> {
    let key_of = |p: &Provider| p.key_envs.iter().find_map(|k| lookup(k));
    match chosen.filter(|c| !c.trim().is_empty()) {
        Some(c) => {
            let p = get(c)?;
            match key_of(p) {
                Some(k) => Some((p, k)),
                None if !p.needs_key => Some((p, String::new())),
                None => None,
            }
        }
        None => PROVIDERS
            .iter()
            .filter(|p| p.needs_key)
            .find_map(|p| key_of(p).map(|k| (p, k))),
    }
}

// ---------------------------------------------------------------- translation

/// Messages API request body → Chat Completions request body.
pub fn openai_request(body: &Value, p: &Provider) -> Value {
    let mut msgs = vec![];
    if let Some(s) = body["system"].as_str() {
        msgs.push(json!({"role": "system", "content": s}));
    }
    for m in body["messages"].as_array().into_iter().flatten() {
        let role = m["role"].as_str().unwrap_or("user");
        match &m["content"] {
            Value::String(s) => msgs.push(json!({"role": role, "content": s})),
            Value::Array(blocks) if role == "assistant" => {
                let text = blocks
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                let calls: Vec<Value> = blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_use")
                    .map(|b| {
                        json!({"id": b["id"], "type": "function", "function": {
                            "name": b["name"],
                            "arguments": match &b["input"] {
                                Value::String(s) => s.clone(),
                                v => serde_json::to_string(v).unwrap_or_else(|_| "{}".into()),
                            }
                        }})
                    })
                    .collect();
                let mut a = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
                if !calls.is_empty() {
                    a["tool_calls"] = json!(calls);
                }
                msgs.push(a);
            }
            Value::Array(blocks) => {
                let mut parts = vec![];
                let mut images = vec![];
                for b in blocks {
                    match b["type"].as_str() {
                        Some("tool_result") => {
                            let (text, imgs) = flatten(&b["content"]);
                            let text = if b["is_error"] == true {
                                format!("Error: {text}")
                            } else {
                                text
                            };
                            msgs.push(json!({"role": "tool", "tool_call_id": b["tool_use_id"], "content": text}));
                            images.extend(imgs);
                        }
                        Some("text") => parts.push(json!({"type": "text", "text": b["text"]})),
                        // Kept in order, so a picture stays next to its description.
                        Some("image") => parts.extend(image_part(b)),
                        _ => {}
                    }
                }
                // Tool messages carry text only, so frames follow as a user turn.
                if !images.is_empty() && parts.is_empty() {
                    parts.push(
                        json!({"type": "text", "text": "Images returned by the tools above."}),
                    );
                }
                parts.extend(images);
                if !parts.is_empty() {
                    msgs.push(json!({"role": "user", "content": parts}));
                }
            }
            _ => {}
        }
    }
    let tools: Vec<Value> = body["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({"type": "function", "function": {
                "name": t["name"], "description": t["description"], "parameters": t["input_schema"]
            }})
        })
        .collect();
    let mut r = Map::new();
    r.insert("model".into(), body["model"].clone());
    r.insert("messages".into(), json!(msgs));
    if !tools.is_empty() {
        r.insert("tools".into(), json!(tools));
    }
    if !body["max_tokens"].is_null() {
        r.insert(p.max_tokens_field.into(), body["max_tokens"].clone());
    }
    Value::Object(r)
}

fn flatten(content: &Value) -> (String, Vec<Value>) {
    match content {
        Value::String(s) => (s.clone(), vec![]),
        Value::Array(bs) => {
            let text = bs
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            (text, bs.iter().filter_map(image_part).collect())
        }
        _ => (String::new(), vec![]),
    }
}

fn image_part(b: &Value) -> Option<Value> {
    if b["type"] != "image" {
        return None;
    }
    let s = &b["source"];
    let url = format!(
        "data:{};base64,{}",
        s["media_type"].as_str()?,
        s["data"].as_str()?
    );
    Some(json!({"type": "image_url", "image_url": {"url": url}}))
}

/// Chat Completions response → Messages API response shape.
pub fn openai_response(r: &Value) -> Result<Value, String> {
    let choice = &r["choices"][0];
    if choice.is_null() {
        let msg = r["error"]["message"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| r.to_string().chars().take(300).collect());
        return Err(format!("provider error: {msg}"));
    }
    let m = &choice["message"];
    let mut blocks = vec![];
    // Some providers return reasoning text alongside the answer.
    for k in ["reasoning_content", "reasoning"] {
        if let Some(t) = m[k].as_str().filter(|t| !t.trim().is_empty()) {
            blocks.push(json!({"type": "thinking", "thinking": t}));
            break;
        }
    }
    if let Some(t) = m["content"].as_str().filter(|t| !t.trim().is_empty()) {
        blocks.push(json!({"type": "text", "text": t}));
    }
    for (i, c) in m["tool_calls"].as_array().into_iter().flatten().enumerate() {
        let args = c["function"]["arguments"].as_str().unwrap_or("{}");
        let input =
            match serde_json::from_str::<Value>(if args.trim().is_empty() { "{}" } else { args }) {
                Ok(v) => v,
                Err(_) => json!(args),
            };
        let id = c["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("call_{i}"));
        blocks.push(
            json!({"type": "tool_use", "id": id, "name": c["function"]["name"], "input": input}),
        );
    }
    let has_calls = blocks.iter().any(|b| b["type"] == "tool_use");
    let stop = match choice["finish_reason"].as_str().unwrap_or("") {
        _ if has_calls => "tool_use",
        "length" => "max_tokens",
        "content_filter" => "refusal",
        _ => "end_turn",
    };
    let u = &r["usage"];
    Ok(json!({
        "content": blocks,
        "stop_reason": stop,
        "model": r["model"],
        "usage": {"input_tokens": u["prompt_tokens"], "output_tokens": u["completion_tokens"]},
    }))
}
