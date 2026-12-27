use cm_director::Studio;
use cm_server::http::local_request;
use cm_server::{mcp::Mcp, Server};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::time::Duration;

fn start() -> (u16, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let srv = Server::new(Studio::new(dir.path().to_path_buf()), port);
    std::thread::spawn(move || srv.serve(l));
    (port, dir)
}

fn call(port: u16, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let (c, b) = local_request(port, method, path, body.as_ref(), Duration::from_secs(60)).unwrap();
    (c, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn raw(port: u16, req: &str) -> String {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn api_tools_project_files_and_guards() {
    let (port, dir) = start();
    assert_eq!(call(port, "GET", "/api/health", None).1["ok"], true);
    assert!(
        call(port, "GET", "/api/tools", None).1["tools"]
            .as_array()
            .unwrap()
            .len()
            > 60
    );
    assert_eq!(call(port, "GET", "/api/project", None).1["open"], false);

    let pdir = dir.path().join("proj");
    let (c, v) = call(
        port,
        "POST",
        "/api/tools/project_create",
        Some(json!({"name": "Srv", "dir": pdir.display().to_string()})),
    );
    assert_eq!(c, 200, "{v}");
    let (c, v) = call(
        port,
        "POST",
        "/api/tools/timeline_add_text",
        Some(json!({"text": "Hello", "start": 0, "duration": 2})),
    );
    assert_eq!(c, 200, "{v}");
    let p = call(port, "GET", "/api/project", None).1;
    assert_eq!(p["open"], true);
    assert_eq!(p["can_undo"], true);
    // The chat counts a turn's edits from this, so it must be right on load.
    assert_eq!(p["undo_depth"], 1);
    let (c, v) = call(port, "POST", "/api/tools/timeline_nope", Some(json!({})));
    assert_eq!(c, 400);
    assert!(v["error"].as_str().unwrap().contains("unknown tool"));

    // Files: inside the project only, with byte ranges.
    std::fs::write(pdir.join("clip.bin"), b"0123456789").unwrap();
    let r = raw(
        port,
        &format!(
            "GET /files/clip.bin HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nRange: bytes=2-5\r\n\r\n"
        ),
    );
    assert!(r.starts_with("HTTP/1.1 206"), "{r}");
    assert!(r.ends_with("2345"));
    let r = raw(
        port,
        &format!("GET /files/../../secret HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
    );
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");

    // DNS rebinding and cross-site writes are refused.
    let r = raw(
        port,
        "GET /api/health HTTP/1.1\r\nHost: evil.example:80\r\n\r\n",
    );
    assert!(r.starts_with("HTTP/1.1 403"));
    let r = raw(port, &format!("POST /api/tools/project_undo HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nContent-Length: 2\r\n\r\n{{}}"));
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");

    // The UI is served.
    let r = raw(
        port,
        &format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
    );
    assert!(r.starts_with("HTTP/1.1 200") && r.contains("text/html"));
}

#[test]
fn ui_bridge_round_trip_over_sse() {
    let (port, _dir) = start();
    // An "editor tab": subscribe to events and answer ui commands.
    let mut sse = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    sse.write_all(
        format!("GET /api/events?client=editor HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")
            .as_bytes(),
    )
    .unwrap();
    sse.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    std::thread::spawn(move || {
        let mut buf = String::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = sse.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
            while let Some(i) = buf.find("\n\n") {
                let ev: String = buf.drain(..i + 2).collect();
                if let Some(d) = ev.lines().find_map(|l| l.strip_prefix("data: ")) {
                    let v: Value = serde_json::from_str(d).unwrap_or(Value::Null);
                    if v["type"] == "ui_command" {
                        let res = json!({"id": v["id"], "result": {"frame": v["args"]["frame"], "ok": true}});
                        local_request(
                            port,
                            "POST",
                            "/api/ui/result",
                            Some(&res),
                            Duration::from_secs(5),
                        )
                        .unwrap();
                    }
                }
            }
        }
    });
    for _ in 0..50 {
        if call(port, "GET", "/api/health", None).1["tabs"] == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let (c, v) = call(
        port,
        "POST",
        "/api/tools/ui_navigate?actor=agent",
        Some(json!({"frame": "timeline"})),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["data"]["frame"], "timeline");
}

#[test]
fn mcp_initialize_list_and_call() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path().to_path_buf(), 9); // nothing listens on port 9
    let init = m.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "rustcut");
    assert!(m
        .handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .is_none());
    let list = m
        .handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
        .unwrap();
    assert!(list["result"]["tools"][0]["inputSchema"].is_object());
    let pdir = dir.path().join("m");
    let r = m.handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "project_create", "arguments": {"name": "M", "dir": pdir.display().to_string()}}})).unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = m.handle(&json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "ui_click", "arguments": {"target": "x"}}})).unwrap();
    assert_eq!(r["result"]["isError"], true);
    let res = m
        .handle(&json!({"jsonrpc": "2.0", "id": 5, "method": "resources/list"}))
        .unwrap();
    let uri = res["result"]["resources"][0]["uri"]
        .as_str()
        .unwrap()
        .to_string();
    let rd = m
        .handle(
            &json!({"jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": {"uri": uri}}),
        )
        .unwrap();
    assert!(rd["result"]["contents"][0]["text"].as_str().unwrap().len() > 100);
    let bad = m
        .handle(&json!({"jsonrpc": "2.0", "id": 7, "method": "nope"}))
        .unwrap();
    assert_eq!(bad["error"]["code"], -32601);
}

fn tool(m: &mut Mcp, name: &str, args: Value) -> Value {
    m.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}))
        .unwrap()["result"]
        .clone()
}

#[test]
fn mcp_finds_a_server_that_was_already_running_on_its_first_call() {
    let (port, dir) = start();
    let mut m = Mcp::new(dir.path().to_path_buf(), port);
    let r = tool(
        &mut m,
        "project_create",
        json!({"name": "Live", "dir": dir.path().join("p").display().to_string()}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(
        call(port, "GET", "/api/project", None).1["open"],
        true,
        "the edit went through the running server"
    );
}

#[test]
fn mcp_switches_to_a_server_that_appears_later() {
    let dir = tempfile::tempdir().unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let mut m = Mcp::new(dir.path().to_path_buf(), port);
    let r = tool(&mut m, "skills_list", json!({}));
    assert_eq!(r["isError"], false, "in-process with no server: {r}");

    let l = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let srv = Server::new(Studio::new(dir.path().to_path_buf()), port);
    let rx = srv.studio.bus.subscribe();
    std::thread::spawn(move || srv.serve(l));
    let end = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        tool(&mut m, "skills_list", json!({}));
        if rx.try_iter().any(|e| e.contains("\"actor\":\"mcp\"")) {
            break;
        }
        assert!(std::time::Instant::now() < end, "never reached the server");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Read exactly one response off a kept-open connection.
fn one(r: &mut impl std::io::BufRead) -> (String, String) {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert_ne!(r.read_line(&mut head).unwrap(), 0, "closed after {head:?}");
    }
    let len = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .map(|n| n.trim().parse::<usize>().unwrap())
        .unwrap();
    let mut body = vec![0; len];
    r.read_exact(&mut body).unwrap();
    (head, String::from_utf8(body).unwrap())
}

#[test]
fn keep_alive_serves_many_requests_including_pipelined_ranges() {
    let (port, dir) = start();
    let pdir = dir.path().join("proj");
    call(
        port,
        "POST",
        "/api/tools/project_create",
        Some(json!({"name": "K", "dir": pdir.display().to_string()})),
    );
    std::fs::write(pdir.join("clip.bin"), b"0123456789").unwrap();
    let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut r = std::io::BufReader::new(s);
    let h = format!("Host: 127.0.0.1:{port}\r\nConnection: keep-alive\r\n");
    // Three requests in one packet: the reader must not drop the later ones.
    r.get_mut()
        .write_all(
            format!("GET /files/clip.bin HTTP/1.1\r\n{h}Range: bytes=2-5\r\n\r\nPOST /api/tools/project_history HTTP/1.1\r\n{h}Content-Length: 2\r\n\r\n{{}}HEAD /files/clip.bin HTTP/1.1\r\n{h}\r\n")
                .as_bytes(),
        )
        .unwrap();
    let (head, body) = one(&mut r);
    assert!(head.starts_with("HTTP/1.1 206") && head.contains("Connection: keep-alive"));
    assert_eq!(body, "2345");
    assert!(one(&mut r).1.contains("\"ok\":true"));
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        std::io::BufRead::read_line(&mut r, &mut head).unwrap();
    }
    assert!(head.contains("Content-Length: 10"), "{head}");
    // An error answer keeps the connection too.
    r.get_mut()
        .write_all(format!("GET /api/nope HTTP/1.1\r\n{h}\r\n").as_bytes())
        .unwrap();
    assert!(one(&mut r).0.starts_with("HTTP/1.1 404"));
}

#[test]
fn close_and_http_1_0_clients_and_bad_framing_get_a_closed_connection() {
    let (port, _dir) = start();
    let r = raw(port, "GET /api/health HTTP/1.0\r\n\r\n");
    assert!(
        r.contains("Connection: close") && r.contains("\"ok\":true"),
        "{r}"
    );
    let r = raw(
        port,
        &format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert!(r.contains("Connection: close"), "{r}");
    // Two readings of where the body ends would let a second request hide in it.
    for bad in ["Transfer-Encoding: chunked", "Content-Length: x"] {
        let r = raw(
            port,
            &format!("POST /api/tools/project_undo HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: keep-alive\r\n{bad}\r\n\r\n0\r\n\r\n"),
        );
        assert!(r.starts_with("HTTP/1.1 400"), "{r}");
    }
    // The guard holds on every request of a connection, not just the first.
    let r = raw(
        port,
        &format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: keep-alive\r\n\r\nGET /api/health HTTP/1.1\r\nHost: evil.example\r\nConnection: keep-alive\r\n\r\n"),
    );
    assert!(r.contains("HTTP/1.1 403"), "{r}");
}

/// A server that answers `answers` requests on a connection and then drops the
/// next one after reading it, counting what it received.
fn flaky(answers: usize) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(AtomicUsize::new(0));
    let n = seen.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            for i in 0..=answers {
                let mut buf = [0; 4096];
                if s.read(&mut buf).unwrap_or(0) == 0 {
                    break;
                }
                n.fetch_add(1, Ordering::SeqCst);
                if i < answers {
                    s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\n{}",
                    )
                    .unwrap();
                }
            }
        }
    });
    (port, seen)
}

#[test]
fn a_call_the_server_may_have_received_is_never_sent_twice() {
    use cm_server::http::{CallError, Client};
    let (port, seen) = flaky(1);
    let mut c = Client::new(port);
    let t = Duration::from_secs(5);
    assert!(c.request("POST", "/x", Some(&json!({})), t).is_ok());
    let r = c.request("POST", "/x", Some(&json!({})), t);
    assert!(matches!(r, Err(CallError::Lost(_))), "{r:?}");
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 2);
    // The next call gets a connection of its own.
    assert!(c.request("POST", "/x", Some(&json!({})), t).is_ok());
}

#[test]
fn a_connection_the_server_closed_while_idle_is_replaced_without_an_error() {
    use cm_server::http::Client;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut buf = [0; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n",
            );
        } // closed here, though it said keep-alive
    });
    let mut c = Client::new(port);
    for _ in 0..3 {
        assert!(c
            .request("POST", "/x", None, Duration::from_secs(5))
            .is_ok());
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn mcp_edits_made_in_process_reach_an_editor_that_opens_later() {
    let dir = tempfile::tempdir().unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let pdir = dir.path().join("p");
    let mut m = Mcp::new(dir.path().to_path_buf(), port);
    tool(&mut m, "project_create", json!({"name": "S", "dir": pdir}));
    tool(
        &mut m,
        "timeline_add_marker",
        json!({"time": 1, "label": "in process"}),
    );

    // The editor opens on the same project: the marker was handed over on disk.
    let l = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let editor = Studio::new(dir.path().to_path_buf());
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let srv = Server::new(editor.clone(), port);
    let rx = editor.bus.subscribe();
    std::thread::spawn(move || srv.serve(l));
    loop {
        tool(&mut m, "skills_list", json!({}));
        if rx.try_iter().any(|e| e.contains("skills_list")) {
            break;
        }
        assert!(std::time::Instant::now() < end, "never reached the server");
        std::thread::sleep(Duration::from_millis(100));
    }
    let r = tool(&mut m, "project_open", json!({"path": pdir}));
    assert_eq!(r["isError"], false, "{r}");
    let n = editor.with(|w| Ok(w.project.markers.len())).unwrap();
    assert_eq!(n, 1);
}

#[track_caller]
fn upload(port: u16, name: &str, extra: &str, len: u64, body: &[u8]) -> String {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("POST /api/upload?name={name} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{extra}Content-Length: {len}\r\n\r\n").as_bytes()).unwrap();
    s.write_all(body).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    let mut out = String::new();
    let r = s.read_to_string(&mut out);
    assert!(r.is_ok(), "{name}, {len} bytes: {r:?} after {out:?}");
    out
}

#[test]
fn uploads_are_stored_safely_and_refused_with_a_reason() {
    let (port, dir) = start();
    let r = upload(port, "a.mp4", "", 3, b"abc");
    assert!(
        r.starts_with("HTTP/1.1 409") && r.contains("No project"),
        "{r}"
    );
    let pdir = dir.path().join("proj");
    call(
        port,
        "POST",
        "/api/tools/project_create",
        Some(json!({"name": "U", "dir": pdir})),
    );
    let r = upload(port, "a.mp4", "Origin: https://evil.example\r\n", 3, b"abc");
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");
    let r = upload(port, "page.html", "", 3, b"abc");
    assert!(r.starts_with("HTTP/1.1 415"), "{r}");
    let r = upload(port, "a.mp4", "", 0, b"");
    assert!(r.starts_with("HTTP/1.1 411"), "{r}");
    let r = upload(port, "a.mp4", "", 1 << 50, b"abc");
    assert!(r.starts_with("HTTP/1.1 413"), "{r}");
    let r = upload(port, "a.mp4", "", 100, b"abc");
    assert!(
        r.starts_with("HTTP/1.1 400") && r.contains("stopped"),
        "{r}"
    );
    // Not a real video: reported, and nothing is left behind.
    let r = upload(port, "a.mp4", "", 3, b"abc");
    assert!(r.contains("\"assets\":[]"), "{r}");
    let left = |d: &str| {
        std::fs::read_dir(pdir.join(d))
            .map(|r| r.count())
            .unwrap_or(0)
    };
    assert_eq!((left("media"), left(".rustcut/uploads")), (0, 0));
}

#[test]
fn an_upload_is_imported_and_never_overwrites_a_file() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let (port, dir) = start();
    let pdir = dir.path().join("proj");
    call(
        port,
        "POST",
        "/api/tools/project_create",
        Some(json!({"name": "U", "dir": pdir})),
    );
    let clip = dir.path().join("c.mp4");
    cm_media::generate_test_clip(&clip, 1.0, 320, 180, "testsrc", 440).unwrap();
    let bytes = std::fs::read(&clip).unwrap();
    for (name, stored) in [
        ("..%2f..%2fmy%20clip.mp4", "my clip.mp4"),
        ("my%20clip.mp4", "my clip-2.mp4"),
    ] {
        let r = upload(port, name, "", bytes.len() as u64, &bytes);
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        let v: Value = serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert!(v["data"]["assets"][0]["id"].is_string(), "{v}");
        assert_eq!(
            std::fs::read(pdir.join("media").join(stored)).unwrap(),
            bytes
        );
    }
    let p = call(port, "GET", "/api/project", None).1;
    let paths: Vec<_> = p["project"]["assets"]
        .as_object()
        .unwrap()
        .values()
        .map(|a| a["path"].as_str().unwrap().to_string())
        .collect();
    assert!(
        paths.contains(&"media/my clip.mp4".to_string()),
        "{paths:?}"
    );
}

#[test]
fn chat_uploads_are_attachments_and_bad_messages_are_refused() {
    let (port, dir) = start();
    let (code, v) = call(port, "GET", "/api/agent/history", None);
    assert_eq!(code, 409);
    assert!(v["error"].as_str().unwrap().contains("No project is open"));
    let pdir = dir.path().join("proj");
    call(
        port,
        "POST",
        "/api/tools/project_create",
        Some(json!({"name": "C", "dir": pdir})),
    );
    let r = upload(port, "..%2f..%2fidea.md&purpose=chat", "", 5, b"hello");
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    let v: Value = serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    let a = &v["attachment"];
    assert_eq!(
        (a["name"].as_str(), a["kind"].as_str(), a["size"].as_u64()),
        (Some("idea.md"), Some("text"), Some(5))
    );
    let shown = raw(
        port,
        &format!(
            "GET {} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n",
            a["url"].as_str().unwrap()
        ),
    );
    assert!(shown.ends_with("hello"), "{shown}");
    assert!(!pdir.join("media").join("idea.md").exists());

    let r = upload(port, "x.html&purpose=chat", "", 1, b"x");
    assert!(
        r.starts_with("HTTP/1.1 415") && r.contains("Attach an image"),
        "{r}"
    );
    let r = upload(port, "x.md&purpose=other", "", 1, b"x");
    assert!(r.starts_with("HTTP/1.1 400"), "{r}");
    let r = upload(
        port,
        "x.md&purpose=chat",
        "Origin: https://evil.example\r\n",
        1,
        b"x",
    );
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");

    // Checked before any model is asked, so no key is needed here.
    for bad in [
        json!({"message": ""}),
        json!({"message": "m", "attachments": [{"id": "att_00000000"}]}),
        json!({"message": "m", "attachments": [{"id": "../../x"}]}),
    ] {
        assert_eq!(call(port, "POST", "/api/agent", Some(bad)).0, 400);
    }
    assert_eq!(
        call(port, "GET", "/api/agent/history", None).1,
        json!({"messages": []})
    );
    assert_eq!(
        call(port, "POST", "/api/agent/reset", Some(json!({}))).0,
        200
    );
}

#[test]
fn a_connected_agent_is_named_and_its_work_is_counted() {
    let (port, dir) = start();
    let mut m = Mcp::new(dir.path().to_path_buf(), port);
    let hello = |name: &str| json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": name, "version": "1"}}});
    m.handle(&hello("gemini-cli-mcp-client")).unwrap();
    let rows = || call(port, "GET", "/api/agents", None).1["usage"].clone();
    assert_eq!(
        rows()[0]["name"],
        "Gemini CLI",
        "shown before its first edit"
    );
    assert_eq!(rows()[0]["calls"], 0);
    tool(&mut m, "skills_list", json!({}));
    tool(&mut m, "no_such_tool", json!({}));
    tool(&mut m, "skills_read", json!({"name": "no such skill"}));
    assert_eq!(rows()[0]["calls"], 2, "{}", rows());
    assert_eq!(rows()[0]["failed"], 1);
    assert_eq!(rows()[0]["last_tool"], "skills_read");

    // A name with odd characters can't change the request it travels in.
    m.handle(&hello("Zed&actor=user /x")).unwrap();
    tool(&mut m, "skills_list", json!({}));
    assert_eq!(rows()[0]["name"], "Zed actor user x");
    let (c, _) = call(
        port,
        "POST",
        "/api/agents/connect",
        Some(json!({"id": "nope"})),
    );
    assert_eq!(c, 400);
}

/// Every agent has its own limits on tools; stay inside the strictest.
#[test]
fn tool_schemas_suit_every_agent() {
    fn check(v: &Value, at: &str, one_type: bool) {
        match v {
            Value::Object(m) => {
                if m.get("type").is_some_and(|t| t == "array") {
                    assert!(m.contains_key("items"), "{at}: a list must say of what");
                }
                assert!(
                    !one_type || !m.get("type").is_some_and(Value::is_array),
                    "{at}"
                );
                m.iter()
                    .for_each(|(k, v)| check(v, &format!("{at}.{k}"), one_type));
            }
            Value::Array(a) => a.iter().for_each(|v| check(v, at, one_type)),
            _ => {}
        }
    }
    let dir = tempfile::tempdir().unwrap();
    for (client, one_type) in [("codex-mcp-client", false), ("gemini-cli-mcp-client", true)] {
        let mut m = Mcp::new(dir.path().to_path_buf(), 9);
        m.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientInfo": {"name": client}}}));
        let list = m
            .handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.len() < 100, "Antigravity stops at 100 tools");
        for t in tools {
            let name = t["name"].as_str().unwrap();
            assert!(name.len() < 48, "{name}");
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
            check(&t["inputSchema"], name, one_type);
        }
    }
}
