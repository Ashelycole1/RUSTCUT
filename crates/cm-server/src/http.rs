//! Minimal HTTP/1.1 on std: enough for a local editor (requests with bodies,
//! static files, byte ranges for video scrubbing, server-sent events).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .get(&k.to_ascii_lowercase())
            .map(|s| s.as_str())
    }
    pub fn json(&self) -> Result<serde_json::Value, String> {
        if self.body.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(serde_json::json!({}));
        }
        serde_json::from_slice(&self.body).map_err(|e| format!("invalid JSON body: {e}"))
    }
}

const MAX_BODY: usize = 64 * 1024 * 1024;

pub fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let mut r = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or("empty request")?.to_string();
    let target = parts.next().ok_or("no target")?.to_string();
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
        if headers.len() > 100 {
            return Err("too many headers".into());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err("body too large".into());
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    let query = q
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (decode(k), decode(v))
        })
        .collect();
    Ok(Request {
        method,
        path: decode(path),
        query,
        headers,
        body,
    })
}

/// Percent-decoding (and `+` → space in queries is not needed for our API).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        416 => "Range Not Satisfiable",
        _ => "Error",
    }
}

pub fn respond(
    stream: &mut TcpStream,
    code: u16,
    ctype: &str,
    body: &[u8],
    extra: &[(&str, String)],
) {
    let mut head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        status_text(code),
        body.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

pub fn json(stream: &mut TcpStream, code: u16, v: &serde_json::Value) {
    respond(
        stream,
        code,
        "application/json; charset=utf-8",
        serde_json::to_string(v).unwrap().as_bytes(),
        &[],
    );
}

pub fn mime(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "srt" | "vtt" | "md" | "txt" | "ass" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

/// Serve a file with `Range` support so the browser can scrub video.
pub fn send_file(stream: &mut TcpStream, req: &Request, path: &std::path::Path) {
    let Ok(mut f) = std::fs::File::open(path) else {
        return json(stream, 404, &serde_json::json!({"error": "file not found"}));
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ctype = mime(&path.to_string_lossy());
    let range = req
        .header("range")
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| {
            let (a, b) = r.split_once('-')?;
            let (start, end) = if a.is_empty() {
                let n: u64 = b.parse().ok()?;
                (len.saturating_sub(n), len.saturating_sub(1))
            } else {
                let s: u64 = a.parse().ok()?;
                let e: u64 = if b.is_empty() {
                    len.saturating_sub(1)
                } else {
                    b.parse::<u64>().ok()?.min(len.saturating_sub(1))
                };
                (s, e)
            };
            Some((start, end))
        });
    let (code, start, end) = match range {
        Some((s, e)) if s <= e && s < len => (206, s, e),
        Some(_) => {
            return respond(
                stream,
                416,
                "text/plain",
                b"",
                &[("Content-Range", format!("bytes */{len}"))],
            );
        }
        None => (200, 0, len.saturating_sub(1)),
    };
    let n = if len == 0 { 0 } else { end - start + 1 };
    let mut head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        status_text(code)
    );
    if code == 206 {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_err() || req.method == "HEAD" {
        return;
    }
    use std::io::Seek;
    if f.seek(std::io::SeekFrom::Start(start)).is_ok() {
        let _ = std::io::copy(&mut f.take(n), stream);
    }
}

/// Why a request to the local server got no answer.
#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    /// The server cannot have received the request: safe to do it elsewhere.
    NotSent(String),
    /// The request went out but no answer came back: it may have run.
    Lost(String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::NotSent(e) | CallError::Lost(e) => f.write_str(e),
        }
    }
}

/// Tiny HTTP client for talking to a local Cinemind server (MCP proxy mode).
pub fn local_call(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    timeout: std::time::Duration,
) -> Result<(u16, Vec<u8>), CallError> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(400))
        .map_err(|e| CallError::NotSent(e.to_string()))?;
    s.set_read_timeout(Some(timeout)).ok();
    let b = body
        .map(|b| serde_json::to_vec(b).unwrap())
        .unwrap_or_default();
    let lost = |e: std::io::Error| CallError::Lost(e.to_string());
    let head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
    s.write_all(head.as_bytes()).map_err(lost)?;
    s.write_all(&b).map_err(lost)?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).map_err(lost)?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| CallError::Lost("bad response".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let code = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    Ok((code, raw[split + 4..].to_vec()))
}

/// [`local_call`] with a plain error message.
pub fn local_request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    timeout: std::time::Duration,
) -> Result<(u16, Vec<u8>), String> {
    local_call(port, method, path, body, timeout).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(super::decode("/files/my%20clip.mp4"), "/files/my clip.mp4");
        assert_eq!(super::decode("100%"), "100%");
        assert_eq!(super::decode("%e2%9c%93"), "✓");
    }
}
