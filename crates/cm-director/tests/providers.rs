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
