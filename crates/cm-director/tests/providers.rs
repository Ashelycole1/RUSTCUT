//! Any provider can drive the agent: the conversation stays in one shape and is
//! translated at the wire for OpenAI-compatible services.
use cm_director::providers::{self, openai_request, openai_response, pick, Wire};
use serde_json::json;

fn conversation() -> serde_json::Value {
    json!({
        "model": "gpt-test",
        "max_tokens": 16000,
        "system": "You are the director.",
        "thinking": {"type": "adaptive"},
        "tools": [{"name": "project_create", "description": "Make a project.", "input_schema": {"type": "object", "properties": {"name": {"type": "string"}}}}],
        "messages": [
            {"role": "user", "content": "Make a reel."},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "plan", "signature": "s"},
                {"type": "text", "text": "Creating it."},
                {"type": "tool_use", "id": "call_1", "name": "project_create", "input": {"name": "Reel"}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "call_1", "content": [
                    {"type": "text", "text": "Created Reel"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "AAAA"}}
                ]},
            ]}
        ]
    })
}

#[test]
fn requests_translate_to_chat_completions() {
    let p = providers::get("openrouter").unwrap();
    let r = openai_request(&conversation(), p);
    assert_eq!(r["model"], "gpt-test");
    let m = r["messages"].as_array().unwrap();
    assert_eq!(
        m[0],
        json!({"role": "system", "content": "You are the director."})
    );
    assert_eq!(m[1], json!({"role": "user", "content": "Make a reel."}));
    assert_eq!(m[2]["role"], "assistant");
    assert_eq!(m[2]["content"], "Creating it.");
    assert_eq!(m[2]["tool_calls"][0]["id"], "call_1");
    assert_eq!(m[2]["tool_calls"][0]["function"]["name"], "project_create");
    assert_eq!(
        m[2]["tool_calls"][0]["function"]["arguments"],
        "{\"name\":\"Reel\"}"
    );
    assert_eq!(
        m[3],
        json!({"role": "tool", "tool_call_id": "call_1", "content": "Created Reel"})
    );
    // Frames come back to the model as a user image after the tool results.
    assert_eq!(m[4]["role"], "user");
    assert_eq!(
        m[4]["content"][1]["image_url"]["url"],
        "data:image/jpeg;base64,AAAA"
    );
    assert_eq!(r["tools"][0]["type"], "function");
    assert_eq!(r["tools"][0]["function"]["parameters"]["type"], "object");
    assert_eq!(r["max_tokens"], 16000);
    assert!(r.get("thinking").is_none());
}

#[test]
fn openai_uses_its_own_token_field() {
    let r = openai_request(&conversation(), providers::get("openai").unwrap());
    assert_eq!(r["max_completion_tokens"], 16000);
    assert!(r.get("max_tokens").is_none());
}

#[test]
fn responses_translate_back() {
    let r = openai_response(&json!({
        "model": "openai/gpt-test",
        "choices": [{"finish_reason": "tool_calls", "message": {
            "role": "assistant", "content": "On it.",
            "tool_calls": [{"id": "c9", "type": "function", "function": {"name": "timeline_add_clip", "arguments": "{\"asset_id\":\"a1\"}"}}]
        }}],
        "usage": {"prompt_tokens": 120, "completion_tokens": 30}
    }))
    .unwrap();
    assert_eq!(r["stop_reason"], "tool_use");
    assert_eq!(r["content"][0], json!({"type": "text", "text": "On it."}));
    assert_eq!(r["content"][1]["type"], "tool_use");
    assert_eq!(r["content"][1]["id"], "c9");
    assert_eq!(r["content"][1]["input"], json!({"asset_id": "a1"}));
    assert_eq!(r["usage"]["input_tokens"], 120);
    assert_eq!(r["usage"]["output_tokens"], 30);

    let done = openai_response(
        &json!({"choices": [{"finish_reason": "stop", "message": {"content": "Done."}}]}),
    )
    .unwrap();
    assert_eq!(done["stop_reason"], "end_turn");
    let cut = openai_response(
        &json!({"choices": [{"finish_reason": "length", "message": {"content": "…"}}]}),
    )
    .unwrap();
    assert_eq!(cut["stop_reason"], "max_tokens");
    let err = openai_response(&json!({"error": {"message": "model not found"}})).unwrap_err();
    assert!(err.contains("model not found"));
}

#[test]
fn bad_tool_arguments_reach_the_model_as_an_error() {
    let r = openai_response(
        &json!({"choices": [{"finish_reason": "tool_calls", "message": {
            "tool_calls": [{"function": {"name": "x", "arguments": "{not json"}}]
        }}]}),
    )
    .unwrap();
    let call = &r["content"][0];
    assert!(call["id"].as_str().unwrap().starts_with("call_"));
    assert!(
        call["input"].is_string(),
        "unparseable input stays a string so the loop reports it"
    );
}

#[test]
fn provider_is_chosen_explicitly_or_by_available_key() {
    let keys = |k: &str| match k {
        "OPENROUTER_API_KEY" => Some("or-key".to_string()),
        "GEMINI_API_KEY" => Some("g-key".to_string()),
        _ => None,
    };
    // Nothing chosen: the first provider in the list with a key.
    let (p, k) = pick(None, keys).unwrap();
    assert_eq!((p.id, k.as_str()), ("openrouter", "or-key"));
    // Chosen explicitly.
    let (p, _) = pick(Some("gemini"), keys).unwrap();
    assert_eq!(p.id, "gemini");
    assert_eq!(p.wire, Wire::OpenAi);
    // A local server needs no key.
    let (p, k) = pick(Some("ollama"), |_| None).unwrap();
    assert_eq!((p.id, k.as_str()), ("ollama", ""));
    // Chosen but no key: nothing.
    assert!(pick(Some("openai"), keys).is_none());
    assert!(pick(None, |_| None).is_none());
    assert!(providers::get("anthropic").unwrap().wire == Wire::Anthropic);
}

#[test]
fn what_a_model_refuses_is_learnt_once_each() {
    use cm_director::providers::Limits;
    let sent = json!({"model": "m", "max_tokens": 16000, "messages": [
        {"role": "user", "content": [{"type": "text", "text": "look"}, {"type": "image_url", "image_url": {"url": "data:"}}]},
        {"role": "assistant", "content": null, "reasoning_content": "hm", "tool_calls": [{"id": "a"}, {"id": "b"}]},
        {"role": "tool", "tool_call_id": "a", "content": "ok"},
        {"role": "user", "content": "next"},
    ]});
    let fit = |l: &Limits| {
        let mut r = sent.clone();
        l.fit(&mut r);
        r
    };
    let untouched = fit(&Limits::default());
    assert!(untouched["messages"][1].get("reasoning_content").is_none());
    assert!(untouched["messages"][0]["content"].is_array());

    // Real refusals, in the words of the services that send them.
    let mut l = Limits::default();
    let mut learn = |code, m: &str| l.learn(code, m, &sent);
    assert!(learn(
        400,
        "messages[0]: unknown variant `image_url`, expected `text`"
    ));
    assert!(
        !learn(400, "This model does not support image input"),
        "learnt already"
    );
    assert!(learn(
        400,
        "Missing `reasoning_content` field in the assistant message at message index 1"
    ));
    assert!(learn(400, "Unexpected role 'user' after role 'tool'"));
    assert!(learn(
        400,
        "`max_tokens` must be less than or equal to `8192`"
    ));
    assert!(learn(400, "Unsupported parameter: 'max_tokens' is not supported with this model. Use 'max_completion_tokens' instead."));
    assert!(!learn(400, "Invalid model id"));
    assert!(
        !learn(429, "too many image requests"),
        "waiting is the answer"
    );

    let r = fit(&l);
    let m = r["messages"].as_array().unwrap();
    assert!(m[0]["content"].as_str().unwrap().starts_with("look"));
    assert_eq!(m[1]["reasoning_content"], "hm");
    assert_eq!(m[3]["role"], "assistant");
    assert_eq!(m[4]["content"], "next");
    assert_eq!(r["max_completion_tokens"], 8192);
    assert!(r.get("max_tokens").is_none());
}

#[test]
fn model_lists_leave_out_what_cannot_direct() {
    let (all, blind) = providers::list_models(&json!({"data": [
        {"id": "models/gemini-3.5-flash-lite"},
        {"id": "text-embedding-3"},
        {"id": "z/text-only", "supported_parameters": ["tools"], "architecture": {"input_modalities": ["text"]}},
        {"id": "a/sees", "supported_parameters": ["tools"], "architecture": {"input_modalities": ["text", "image"]}},
        {"id": "a/no-tools", "supported_parameters": ["temperature"]},
    ]}));
    assert_eq!(all, ["a/sees", "gemini-3.5-flash-lite", "z/text-only"]);
    assert_eq!(blind, ["z/text-only"]);
}

#[test]
fn errors_are_read_in_every_shape() {
    use cm_director::providers::error_message as e;
    assert_eq!(e(r#"[{"error": {"message": "google"}}]"#), "google");
    assert_eq!(e(r#"{"error": {"message": "openai"}}"#), "openai");
    assert_eq!(e(r#"{"message": "cohere"}"#), "cohere");
    assert_eq!(e("<html>"), "<html>");
}

#[test]
fn only_models_that_can_edit_are_offered() {
    let g = |ids: &[&str]| {
        let data: Vec<_> = ids
            .iter()
            .map(|i| json!({"id": format!("models/{i}"), "owned_by": "google"}))
            .collect();
        cm_director::providers::list_models(&json!({"data": data})).0
    };
    let edit = [
        "gemini-2.5-flash-lite",
        "gemini-3-flash-preview",
        "gemini-3.5-flash-lite",
        "gemini-4-carbon",
        "gemini-flash-latest",
        "gemma-4-31b-it",
    ];
    let not = [
        "aqa",
        "antigravity-preview-latest",
        "deep-research-preview-04-2026",
        "gemini-2.5-pro",
        "gemini-2.5-flash",
        "gemini-2.5-flash-image",
        "gemini-2.5-flash-native-audio-latest",
        "gemini-3.1-flash-live-preview",
        "gemini-3.5-live-translate-preview",
        "gemini-4-live",
        "gemini-live-1",
        "gemini-nano-banana-3",
        "gemini-omni-1.2-flash",
        "gemini-robotics-er-2-preview",
        "genie-4",
    ];
    assert_eq!(g(&[&edit[..], &not[..]].concat()), edit);
    // Another company may still serve a model Google has retired.
    let other = json!({"data": [{"id": "gemini-2.5-pro", "owned_by": "someone"}]});
    assert_eq!(cm_director::providers::list_models(&other).0.len(), 1);
}

#[test]
fn a_model_that_is_gone_is_told_from_other_errors() {
    use cm_director::providers::is_gone;
    assert!(is_gone(
        404,
        "models/gemini-2.5-pro is no longer available to new users."
    ));
    assert!(is_gone(400, "The model `x` has been decommissioned"));
    assert!(!is_gone(
        404,
        "No endpoints found that support image input for this model"
    ));
    assert!(!is_gone(429, "This model does not exist in your quota"));
    assert!(!is_gone(
        400,
        "Function call is missing a thought_signature"
    ));
}

#[test]
fn credit_is_read_only_when_it_is_there() {
    use cm_director::providers::credit;
    let k = json!({"data": {"usage": 9.0, "limit": 10.0, "limit_remaining": 7.5}});
    assert_eq!(credit(&k), Some((2.5, Some(10.0))));
    assert_eq!(
        credit(&json!({"data": {"usage": 3.0, "limit": null}})),
        Some((3.0, None))
    );
    assert_eq!(credit(&json!({"error": "no"})), None);
}

#[test]
fn a_busy_provider_says_how_long_to_wait() {
    use cm_director::providers::retry_after;
    assert_eq!(
        retry_after("Quota exceeded. Please retry in 34.2s."),
        Some(36)
    );
    assert_eq!(retry_after(r#"{"retryDelay": "12s"}"#), Some(13));
    assert_eq!(retry_after("Please try again in 1m2s"), Some(61));
    assert_eq!(retry_after("retry in 500ms"), Some(2));
    assert_eq!(retry_after("Please retry in 7h2m"), Some(25201));
    assert_eq!(retry_after("Too many requests"), None);
}

#[test]
fn a_used_up_free_plan_is_explained() {
    // As Google words it.
    let m = "You exceeded your current quota. * Quota exceeded for metric: generativelanguage.googleapis.com/generate_content_free_tier_requests, limit: 20, model: gemini-3-flash, description: Generate content requests per day limit exceeded on Free Tier. Please retry in 15h47m15.232302867s.";
    let wait = cm_director::providers::retry_after(m).unwrap();
    assert!(wait > 70);
    let t =
        cm_director::providers::quota_message("Google Gemini", "gemini-3-flash-preview", m, wait);
    assert!(
        t.contains("20 requests a day") && t.contains("hours") && t.contains("another model"),
        "{t}"
    );
}
