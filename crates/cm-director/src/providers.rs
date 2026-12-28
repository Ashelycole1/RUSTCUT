//! Model providers for the in-app agent.
//!
//! The agent keeps one conversation shape (Messages API content blocks). Anthropic
//! receives it as is; every other provider speaks the OpenAI-style Chat Completions
//! API, so the request and the response are translated at the wire. That one
//! adapter covers OpenAI, OpenRouter, Google Gemini, Groq, DeepSeek, Mistral, xAI,
//! local Ollama and LM Studio, and any other OpenAI-compatible endpoint.

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};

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
        "gemini-flash-latest",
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
    openai_like(
        "qwen",
        "Alibaba Qwen",
        "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        &["DASHSCOPE_API_KEY"],
        "",
        "https://modelstudio.console.alibabacloud.com",
    ),
    openai_like(
        "moonshot",
        "Moonshot (Kimi)",
        "https://api.moonshot.ai/v1",
        &["MOONSHOT_API_KEY"],
        "",
        "https://platform.moonshot.ai/console/api-keys",
    ),
    openai_like(
        "zai",
        "Z.ai (GLM)",
        "https://api.z.ai/api/paas/v4",
        &["ZAI_API_KEY"],
        "",
        "https://z.ai/manage-apikey/apikey-list",
    ),
    openai_like(
        "minimax",
        "MiniMax",
        "https://api.minimax.io/v1",
        &["MINIMAX_API_KEY"],
        "",
        "https://platform.minimax.io",
    ),
    openai_like(
        "cohere",
        "Cohere",
        "https://api.cohere.ai/compatibility/v1",
        &["COHERE_API_KEY"],
        "",
        "https://dashboard.cohere.com/api-keys",
    ),
    openai_like(
        "together",
        "Together AI",
        "https://api.together.xyz/v1",
        &["TOGETHER_API_KEY"],
        "",
        "https://api.together.ai/settings/api-keys",
    ),
    openai_like(
        "fireworks",
        "Fireworks AI",
        "https://api.fireworks.ai/inference/v1",
        &["FIREWORKS_API_KEY"],
        "",
        "https://app.fireworks.ai/settings/users/api-keys",
    ),
    openai_like(
        "cerebras",
        "Cerebras",
        "https://api.cerebras.ai/v1",
        &["CEREBRAS_API_KEY"],
        "",
        "https://cloud.cerebras.ai",
    ),
    openai_like(
        "nvidia",
        "NVIDIA",
        "https://integrate.api.nvidia.com/v1",
        &["NVIDIA_API_KEY"],
        "",
        "https://build.nvidia.com",
    ),
    openai_like(
        "huggingface",
        "Hugging Face",
        "https://router.huggingface.co/v1",
        &["HF_TOKEN"],
        "",
        "https://huggingface.co/settings/tokens",
    ),
    openai_like(
        "vercel",
        "Vercel AI Gateway",
        "https://ai-gateway.vercel.sh/v1",
        &["AI_GATEWAY_API_KEY"],
        "",
        "https://vercel.com/ai-gateway",
    ),
    Provider {
        needs_key: false,
        ..openai_like(
            "lmstudio",
            "LM Studio (local, no key)",
            "http://127.0.0.1:1234/v1",
            &["LMSTUDIO_API_KEY"],
            "",
            "https://lmstudio.ai",
        )
    },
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
                        let mut c = json!({"id": b["id"], "type": "function", "function": {
                            "name": b["name"],
                            "arguments": match &b["input"] {
                                Value::String(s) => s.clone(),
                                v => serde_json::to_string(v).unwrap_or_else(|_| "{}".into()),
                            }
                        }});
                        if let Some(x) = b.get("extra_content") {
                            c["extra_content"] = x.clone();
                        }
                        c
                    })
                    .collect();
                let mut a = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
                if !calls.is_empty() {
                    a["tool_calls"] = json!(calls);
                }
                // What the provider wants back as it was given.
                for b in blocks.iter().filter(|b| b["type"] == "thinking") {
                    if let Some(d) = b.get("details") {
                        a["reasoning_details"] = d.clone();
                    }
                    if b["field"] == "reasoning_content" {
                        a["reasoning_content"] = b["thinking"].clone();
                    }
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

/// Told to a model in place of the pictures it cannot take.
const BLIND: &str = "[Pictures were left out here, because this model cannot see pictures. Work from the measurements instead: project_inspect, the analyze_* tools, reference_add and review_run_critic. Tell the user once that you could not look at the frames, and that a model that accepts images can be chosen in Settings.]";

/// Google's documented stand-in for a signature that is not to be had.
const UNSIGNED: &str = "skip_thought_signature_validator";

const TOKEN_STEPS: [u64; 3] = [8192, 4096, 2048];

/// What a model turned out not to accept, learnt from its refusals, so that any
/// model can be used without a list of what each one supports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    blind: bool,
    /// 1: fill in missing call signatures. 2: replace them all.
    unsigned: u8,
    /// Send `reasoning_content` back.
    reasoning: bool,
    /// The model wants a reply between tool results and the next user message.
    bridge: bool,
    new_token_field: bool,
    max_tokens: Option<u64>,
}

impl Limits {
    /// Learn from an error. True when the same request is worth sending again.
    pub fn learn(&mut self, code: u16, message: &str, sent: &Value) -> bool {
        if !matches!(code, 400 | 402 | 404 | 413 | 415 | 422) {
            return false;
        }
        let before = self.clone();
        let m = message.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
        if has(&["thought_signature", "thought signature"]) {
            self.unsigned = if self.unsigned == 0 && m.contains("missing") {
                1
            } else {
                2
            };
        } else if m.contains("reasoning_content") {
            self.reasoning = true;
        } else if m.contains("after role") && m.contains("tool") {
            self.bridge = true;
        } else if m.contains("max_completion_tokens")
            && !sent["max_tokens"].is_null()
            && has(&["unsupported", "not supported", "instead"])
        {
            self.new_token_field = true;
        } else if has(&[
            "max_tokens",
            "max_completion_tokens",
            "maximum context length",
            "context_length",
        ]) {
            let now = self.max_tokens.unwrap_or(u64::MAX);
            self.max_tokens = TOKEN_STEPS
                .into_iter()
                .find(|n| *n < now)
                .or(self.max_tokens);
        } else if has(&[
            "image",
            "vision",
            "multimodal",
            "multi-modal",
            "modality",
            "modalities",
            "content must be a string",
            "content should be a string",
            "content should be a valid string",
        ]) && has_images(sent)
        {
            self.blind = true;
        }
        *self != before
    }

    /// Fit a Chat Completions request to what was learnt.
    pub fn fit(&self, r: &mut Value) {
        let Some(o) = r.as_object_mut() else { return };
        if self.new_token_field {
            if let Some(v) = o.remove("max_tokens") {
                o.insert("max_completion_tokens".into(), v);
            }
        }
        for k in ["max_tokens", "max_completion_tokens"] {
            if let (Some(v), Some(max)) = (o.get_mut(k), self.max_tokens) {
                *v = json!(v.as_u64().unwrap_or(max).min(max));
            }
        }
        let Some(msgs) = o.get_mut("messages").and_then(Value::as_array_mut) else {
            return;
        };
        for m in msgs.iter_mut() {
            if m["role"] == "assistant" {
                self.fit_reply(m);
            } else if self.blind {
                leave_out_images(m);
            }
        }
        if self.bridge {
            let mut i = 1;
            while i < msgs.len() {
                if msgs[i - 1]["role"] == "tool" && msgs[i]["role"] == "user" {
                    msgs.insert(
                        i,
                        json!({"role": "assistant", "content": "I have the results."}),
                    );
                }
                i += 1;
            }
        }
    }

    fn fit_reply(&self, m: &mut Value) {
        if !self.reasoning {
            m.as_object_mut().map(|o| o.remove("reasoning_content"));
        } else if m["reasoning_content"].is_null() {
            m["reasoning_content"] = json!("");
        }
        let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) else {
            return;
        };
        for (i, c) in calls.iter_mut().enumerate() {
            if self.unsigned == 2 {
                c.as_object_mut().map(|o| o.remove("extra_content"));
            }
            // Of several calls at once, the first carries the signature.
            if self.unsigned > 0
                && i == 0
                && c["extra_content"]["google"]["thought_signature"].is_null()
            {
                c["extra_content"] = json!({"google": {"thought_signature": UNSIGNED}});
            }
        }
    }
}

fn has_images(request: &Value) -> bool {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["content"].as_array())
        .flatten()
        .any(|p| p["type"] == "image_url")
}

/// Plain text only, since some text models take nothing but a string.
fn leave_out_images(m: &mut Value) {
    let Some(parts) = m["content"].as_array() else {
        return;
    };
    let mut text: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
    if parts.iter().any(|p| p["type"] == "image_url") {
        text.push(BLIND);
    }
    m["content"] = json!(text.join("\n\n"));
}

/// The message in an error reply. Google wraps the object in a list.
pub fn error_message(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let e = if v.is_array() { &v[0] } else { &v };
    let found = [
        &e["error"]["message"],
        &e["message"],
        &e["error"],
        &e["detail"],
    ]
    .into_iter()
    .find_map(|m| m.as_str())
    .map(String::from);
    found.unwrap_or_else(|| body.chars().take(300).collect())
}

/// The models in a provider's list that can hold a chat, and which of them are
/// known not to see pictures. Models known not to use tools are left out.
pub fn list_models(reply: &Value) -> (Vec<String>, Vec<String>) {
    const OTHER: &[&str] = &[
        "embed",
        "whisper",
        "tts",
        "moderation",
        "rerank",
        "transcribe",
        "dall-e",
        "guard",
        "imagen",
        "veo-",
        "lyria",
        "speech",
        ":batch",
        // Chat-like names that make pictures, talk live, or run other machines.
        "-image",
        "image-",
        "nano-banana",
        "-live",
        "live-",
        "native-audio",
        "realtime",
        "translate",
        "computer-use",
        "robotics",
        "deep-research",
        "antigravity",
        "gemini-omni",
        "genie",
        "sora",
        "davinci-",
        "babbage-",
    ];
    // Google still lists models it has retired or is about to.
    const RETIRED: &[&str] = &[
        "gemini-1.",
        "gemini-2.0-",
        "gemini-2.5-pro",
        "gemini-2.5-flash",
        "gemini-3-pro-preview",
        "gemini-3.1-flash-lite-preview",
    ];
    let (mut all, mut blind) = (vec![], vec![]);
    let list = reply["data"].as_array().or(reply.as_array());
    for m in list.into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        let id = id.strip_prefix("models/").unwrap_or(id);
        let lower = id.to_lowercase();
        let has = |v: &Value, w: &str| v.as_array().map(|a| a.iter().any(|x| x == w));
        let tools = has(&m["supported_parameters"], "tools")
            .or(m["capabilities"]["function_calling"].as_bool());
        let google =
            m["owned_by"] == "google" || m["id"].as_str().unwrap_or("").starts_with("models/");
        // The lite model carries on; the two it is named after do not.
        let retired = google
            && lower != "gemini-2.5-flash-lite"
            && RETIRED.iter().any(|o| lower.starts_with(o));
        if tools == Some(false)
            || retired
            || lower == "aqa"
            || OTHER.iter().any(|o| lower.contains(o))
        {
            continue;
        }
        let sees = has(&m["architecture"]["input_modalities"], "image")
            .or(m["capabilities"]["vision"].as_bool());
        if sees == Some(false) {
            blind.push(id.to_string());
        }
        all.push(id.to_string());
    }
    all.sort();
    all.dedup();
    (all, blind)
}

/// Whether an error says the model itself is not there any more.
pub fn is_gone(code: u16, message: &str) -> bool {
    let m = message.to_lowercase();
    let named = m.contains("model");
    (code == 404 && named && !m.contains("no endpoints found that support"))
        || (matches!(code, 400 | 403 | 410)
            && named
            && [
                "no longer available",
                "decommissioned",
                "does not exist",
                "has been retired",
                "has been shut down",
                "is not found",
                "not a valid model",
            ]
            .iter()
            .any(|w| m.contains(w)))
}

/// How long a busy provider asks us to wait ("Please retry in 34.2s").
pub fn retry_after(message: &str) -> Option<u64> {
    let m = message.to_lowercase();
    let at = [
        "retry in ",
        "try again in ",
        "retrydelay\": \"",
        "retrydelay\":\"",
    ]
    .iter()
    .find_map(|w| m.find(w).map(|i| i + w.len()))?;
    let rest = &m[at..];
    let len = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let n: f64 = rest[..len].parse().ok()?;
    let unit = rest[len..].trim_start();
    // "15h47m15s": the largest part is close enough.
    let s = if unit.starts_with("ms") {
        n / 1000.0
    } else if unit.starts_with('m') {
        n * 60.0
    } else if unit.starts_with('h') {
        n * 3600.0
    } else {
        n
    };
    Some(s.ceil() as u64 + 1)
}

/// Plain words for a plan's limit that will not clear within a minute.
pub fn quota_message(provider: &str, model: &str, message: &str, wait: u64) -> String {
    let m = message.to_lowercase();
    let when = match wait {
        0..=5399 => format!("{} minutes", wait.div_ceil(60)),
        _ => format!("{} hours", (wait + 1800) / 3600),
    };
    let limit = m
        .split("limit: ")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .filter(|n| !n.is_empty());
    let free = m.contains("free tier") || m.contains("free_tier");
    let used = match (free, limit, m.contains("per day")) {
        (true, Some(n), true) => format!("{provider}'s free plan allows {n} requests a day for {model}, and today's are used up. Every step the Director takes is one request."),
        (true, ..) => format!("{provider}'s free plan has no requests left for {model} for now."),
        _ => format!("This {provider} key has reached its limit for {model}."),
    };
    format!("{used} It opens again in about {when}. To go on now, choose another model in Settings, or turn on billing with {provider}. Your edits so far are kept.")
}

/// The page where a provider shows what has been spent.
pub fn usage_url(p: &Provider) -> &'static str {
    match p.id {
        "anthropic" => "https://console.anthropic.com/settings/usage",
        "openai" => "https://platform.openai.com/usage",
        "openrouter" => "https://openrouter.ai/credits",
        "gemini" => "https://aistudio.google.com/usage",
        "deepseek" => "https://platform.deepseek.com/usage",
        "groq" => "https://console.groq.com/settings/billing",
        _ => p.key_url,
    }
}

/// OpenRouter's answer about a key: what was spent, and the limit if it has one.
pub fn credit(reply: &Value) -> Option<(f64, Option<f64>)> {
    let d = &reply["data"];
    let used = d["usage"].as_f64()?;
    let limit = d["limit"].as_f64().filter(|l| *l > 0.0);
    Some(match (limit, d["limit_remaining"].as_f64()) {
        (Some(l), Some(left)) => ((l - left).max(0.0), Some(l)),
        _ => (used, limit),
    })
}

/// Numbers tool calls a provider gave no id, so no two in a chat are the same.
static NEXT: AtomicU64 = AtomicU64::new(1);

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
    // Some providers return reasoning alongside the answer, as text to show and
    // sometimes as sealed details to send back.
    let said = ["reasoning_content", "reasoning"]
        .into_iter()
        .find_map(|k| Some((k, m[k].as_str().filter(|t| !t.trim().is_empty())?)));
    let details = m["reasoning_details"].as_array().filter(|d| !d.is_empty());
    if said.is_some() || details.is_some() {
        let (field, text) = said.unwrap_or(("reasoning", ""));
        let mut b = json!({"type": "thinking", "thinking": text, "field": field});
        if let Some(d) = details {
            b["details"] = json!(d);
        }
        blocks.push(b);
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
            .unwrap_or_else(|| format!("call_{}_{i}", NEXT.fetch_add(1, Ordering::Relaxed)));
        let mut b =
            json!({"type": "tool_use", "id": id, "name": c["function"]["name"], "input": input});
        // Gemini signs its calls here and refuses them back without it.
        if let Some(x) = c.get("extra_content").filter(|x| !x.is_null()) {
            b["extra_content"] = x.clone();
        }
        blocks.push(b);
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
