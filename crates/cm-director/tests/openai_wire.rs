//! The agent drives a real HTTP round trip to an OpenAI-compatible server
//! (a fake one on localhost): no network, no key, no cost.
use cm_director::agent::Agent;
use cm_director::Studio;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[test]
fn agent_edits_through_an_openai_compatible_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let proj = dir
        .path()
        .join("p")
        .display()
        .to_string()
        .replace('\\', "/");
    let replies = vec![
        json!({"model": "local-test", "choices": [{"finish_reason": "tool_calls", "message": {"role": "assistant", "content": "Making the project.",
            "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "project_create",
                "arguments": json!({"name": "Wire Test", "aspect": "9:16", "dir": proj}).to_string()}}]}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
        json!({"model": "local-test", "choices": [{"finish_reason": "stop", "message": {"role": "assistant", "content": "Done: a 9:16 project."}}]}),
    ];
    let seen: Arc<Mutex<Vec<(String, String, Value)>>> = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for reply in replies {
            let (mut s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let (mut len, mut auth) = (0, String::new());
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let lower = h.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                if lower.starts_with("authorization:") {
                    auth = h.trim().to_string();
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            log.lock()
                .unwrap()
                .push((line, auth, serde_json::from_slice(&body).unwrap()));
            let out = reply.to_string();
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
        }
    });

    // This test binary runs this one test, so setting the environment is safe.
    std::env::set_var("CINEMIND_PROVIDER", "custom");
    std::env::set_var("CINEMIND_BASE_URL", format!("http://127.0.0.1:{port}/v1"));
    std::env::set_var("CINEMIND_API_KEY", "test-key-not-a-secret");
    std::env::set_var("CINEMIND_MODEL", "local-test");
    let st = Studio::new(dir.path().to_path_buf());
    let mut agent = Agent::from_env(dir.path()).unwrap();
    let r = agent
        .run(&st, "make a vertical project", &AtomicBool::new(false))
        .unwrap();
    assert_eq!(r.text, "Done: a 9:16 project.");
    assert!(st.with(|ws| Ok(ws.project.name.clone())).unwrap() == "Wire Test");

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(
        seen[0].0.starts_with("POST /v1/chat/completions"),
        "{}",
        seen[0].0
    );
    assert_eq!(seen[0].1, "Authorization: Bearer test-key-not-a-secret");
    assert_eq!(seen[0].2["model"], "local-test");
    assert!(seen[0].2["tools"].as_array().unwrap().len() > 50);
    // The second request carries the tool call and its result.
    let m = seen[1].2["messages"].as_array().unwrap();
    assert!(m
        .iter()
        .any(|x| x["role"] == "tool" && x["tool_call_id"] == "c1"));
}
