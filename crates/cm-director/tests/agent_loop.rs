//! The agent loop against a scripted model: no network, no key.
use cm_director::agent::{Agent, Transport};
use cm_director::Studio;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

struct Scripted {
    replies: Vec<Value>,
    seen: Arc<Mutex<Vec<Value>>>,
}

impl Transport for Scripted {
    fn send(&mut self, body: &Value) -> Result<Value, String> {
        self.seen.lock().unwrap().push(body.clone());
        Ok(self.replies.remove(0))
    }
}

#[test]
fn agent_calls_tools_and_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let seen = Arc::new(Mutex::new(vec![]));
    let replies = vec![
        json!({"stop_reason": "tool_use", "model": "claude-opus-5-5", "content": [
            {"type": "thinking", "thinking": "Need a project first.", "signature": "sig"},
            {"type": "text", "text": "Creating the project."},
            {"type": "tool_use", "id": "t1", "name": "project_create", "input": {"name": "Agent Test", "aspect": "9:16", "dir": dir.path().join("p").display().to_string()}},
            {"type": "tool_use", "id": "t2", "name": "no_such_tool", "input": {}}
        ]}),
        json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "Done: vertical project ready."}]}),
    ];
    let mut agent = Agent::new(Box::new(Scripted {
        replies,
        seen: seen.clone(),
    }));
    // Not the provider this computer's settings happen to name.
    agent.model = "claude-opus-5-5".into();
    let rx = st.bus.subscribe();
    let r = agent
        .run(&st, "make me a vertical project", &AtomicBool::new(false))
        .unwrap();
    assert_eq!(r.text, "Done: vertical project ready.");
    assert_eq!(r.steps, 2);
    assert!(st.ws.lock().unwrap().is_some(), "project_create ran");

    let bodies = seen.lock().unwrap();
    let first = &bodies[0];
    assert_eq!(first["model"], "claude-opus-5-5");
    assert_eq!(first["thinking"]["type"], "adaptive");
    assert!(first.get("temperature").is_none());
    assert!(first["tools"].as_array().unwrap().len() > 60);
    assert!(first["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("<editor_state>"));
    // Second request: assistant turn echoed unchanged, then ONE user message with both results.
    let msgs = bodies[1]["messages"].as_array().unwrap();
    assert_eq!(msgs[1]["content"][0]["type"], "thinking");
    let results = msgs[2]["content"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["tool_use_id"], "t1");
    assert!(results[0].get("is_error").is_none());
    assert_eq!(results[1]["is_error"], true);

    let kinds: Vec<String> = rx
        .try_iter()
        .filter_map(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|e| e["type"] == "agent")
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    for k in ["thinking", "text", "tool", "tool_result", "done"] {
        assert!(kinds.iter().any(|x| x == k), "missing {k} in {kinds:?}");
    }
}

#[test]
fn transport_error_keeps_conversation_valid() {
    struct Down;
    impl Transport for Down {
        fn send(&mut self, _: &Value) -> Result<Value, String> {
            Err("API 529: overloaded".into())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let st = Studio::new(dir.path().to_path_buf());
    let mut agent = Agent::new(Box::new(Down));
    assert!(agent.run(&st, "hi", &AtomicBool::new(false)).is_err());
    assert!(agent.messages.is_empty());
}
