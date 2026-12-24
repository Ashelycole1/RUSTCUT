//! Minimal HTTP/1.1 on std: enough for a local editor (requests with bodies,
//! static files, byte ranges for video scrubbing, server-sent events).
//!
//! A connection is kept open only when the client asks for it with
//! `Connection: keep-alive` (browsers and [`Client`] do), so a client that
//! reads until the connection closes keeps working.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// How long the server keeps a quiet connection open.
pub const IDLE: Duration = Duration::from_secs(60);
/// How long one read of a request that has started may take.
const READ: Duration = Duration::from_secs(30);

thread_local! {
    /// Whether this thread's connection stays open after the current response.
    /// Each connection is served by one thread, so this is per connection; it
    /// keeps `respond`, `json` and `send_file` callable with just the stream.
    static KEEP: Cell<bool> = const { Cell::new(false) };
}

/// The `Connection` header for the response being written.
fn connection() -> &'static str {
    if KEEP.get() {
        "keep-alive"
    } else {
        "close"
    }
}

/// Close this connection once the current response is out (a request body was
/// left unread, or a response was cut short).
pub fn close_after() {
    KEEP.set(false);
}

/// Whether the connection can take another request.
pub fn stays_open() -> bool {
    KEEP.get()
}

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

const MAX_BODY: u64 = 64 * 1024 * 1024;
const MAX_LINE: u64 = 64 * 1024;

/// The server's side of one connection. The buffered reader lives as long as
/// the connection, so bytes of a next request that arrive early are not lost.
pub struct Conn {
    r: BufReader<TcpStream>,
    /// Bytes of the current request's body not read yet.
    left: u64,
}

impl Conn {
    pub fn new(stream: &TcpStream) -> std::io::Result<Self> {
        Ok(Conn {
            r: BufReader::new(stream.try_clone()?),
            left: 0,
        })
    }

    fn line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        (&mut self.r)
            .take(MAX_LINE)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if line.len() as u64 >= MAX_LINE {
            return Err("header line too long".into());
        }
        Ok(line)
    }

    /// The next request without its body; `None` when the client is done.
    pub fn next_head(&mut self) -> Result<Option<Request>, String> {
        KEEP.set(false);
        self.r.get_ref().set_read_timeout(Some(IDLE)).ok();
        match self.r.fill_buf() {
            Ok([]) | Err(_) => return Ok(None),
            Ok(_) => {}
        }
        self.r.get_ref().set_read_timeout(Some(READ)).ok();
        let (req, len) = self.head()?;
        self.left = len;
        Ok(Some(req))
    }

    /// Declared length of the body still to be read.
    pub fn body_len(&self) -> u64 {
        self.left
    }

    /// Read the body into the request.
    pub fn read_body(&mut self, req: &mut Request) -> Result<(), String> {
        if self.left > MAX_BODY {
            return Err("body too large".into());
        }
        let mut body = vec![0; self.left as usize];
        self.r.read_exact(&mut body).map_err(|e| e.to_string())?;
        self.left = 0;
        req.body = body;
        Ok(())
    }

    /// Copy the whole body into `out`; an error when the client stops early.
    pub fn stream_body(&mut self, out: &mut impl Write) -> std::io::Result<u64> {
        let mut buf = vec![0; 256 * 1024];
        let mut n = 0;
        while self.left > 0 {
            let want = buf.len().min(self.left.min(usize::MAX as u64) as usize);
            let got = self.r.read(&mut buf[..want])?;
            if got == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            self.left -= got as u64;
            n += got as u64;
            out.write_all(&buf[..got])?;
        }
        Ok(n)
    }

    /// End the connection gently: send the end of the stream at once, then take
    /// in what is still arriving for a moment. Closing with anything unread
    /// makes Windows reset the connection, and the client can lose the answer.
    pub fn finish(&mut self) {
        let _ = self.r.get_ref().shutdown(std::net::Shutdown::Write);
        let end = Instant::now() + Duration::from_secs(2);
        self.r
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(500)))
            .ok();
        let mut buf = [0; 16 * 1024];
        while Instant::now() < end && matches!(self.r.read(&mut buf), Ok(n) if n > 0) {}
    }

    fn head(&mut self) -> Result<(Request, u64), String> {
        let line = self.line()?;
        let mut parts = line.split_whitespace();
        let method = parts.next().ok_or("empty request")?.to_string();
        let target = parts.next().ok_or("no target")?.to_string();
        let http11 = parts.next() == Some("HTTP/1.1");
        let mut headers = HashMap::new();
        loop {
            let h = self.line()?;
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
        // Where one request ends must be certain before the next is read.
        if headers.contains_key("transfer-encoding") {
            return Err("send a Content-Length instead of Transfer-Encoding".into());
        }
        let len: u64 = match headers.get("content-length") {
            Some(v) => v.parse().map_err(|_| "bad Content-Length")?,
            None => 0,
        };
        let has = |k: &str, v: &str| {
            headers
                .get(k)
                .is_some_and(|h: &String| h.split(',').any(|t| t.trim().eq_ignore_ascii_case(v)))
        };
        KEEP.set(http11 && has("connection", "keep-alive"));
        if len > 0 && has("expect", "100-continue") {
            let _ = self.r.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        Ok((request(method, &target, headers), len))
    }
}

fn request(method: String, target: &str, headers: HashMap<String, String>) -> Request {
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let query = q
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (decode(k), decode(v))
        })
        .collect();
    Request {
        method,
        path: decode(path),
        query,
        headers,
        body: vec![],
    }
}

/// Percent-decoding (and `+` → space in queries is not needed for our API).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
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
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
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
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n",
        status_text(code),
        body.len(),
        connection()
    );
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    if send(stream, head, body).is_err() {
        close_after();
    }
}

/// Head and body in one write, so a small answer is one packet and never waits
/// on the client's delayed acknowledgement.
fn send(stream: &mut TcpStream, head: String, body: &[u8]) -> std::io::Result<()> {
    let mut out = head.into_bytes();
    if body.len() <= 1024 * 1024 {
        out.extend_from_slice(body);
        return stream.write_all(&out);
    }
    stream.write_all(&out)?;
    stream.write_all(body)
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
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n",
        status_text(code),
        connection()
    );
    if code == 206 {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
    }
    head.push_str("\r\n");
    let sent = (|| {
        if req.method == "HEAD" {
            return stream.write_all(head.as_bytes());
        }
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(start))?;
        let mut first = vec![0; n.min(256 * 1024) as usize];
        f.read_exact(&mut first)?;
        let rest = n - first.len() as u64;
        send(stream, head, &first)?;
        if std::io::copy(&mut (&mut f).take(rest), stream)? < rest {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    })();
    if sent.is_err() {
        close_after(); // the client cannot tell where a short body ends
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

/// A client for the local Cinemind server that keeps its connection open.
pub struct Client {
    port: u16,
    conn: Option<(BufReader<TcpStream>, Instant)>,
}

impl Client {
    pub fn new(port: u16) -> Self {
        Client { port, conn: None }
    }

    fn connect(&self) -> Result<BufReader<TcpStream>, CallError> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let s = TcpStream::connect_timeout(&addr, Duration::from_millis(400))
            .map_err(|e| CallError::NotSent(e.to_string()))?;
        s.set_nodelay(true).ok();
        Ok(BufReader::new(s))
    }

    /// The open connection, if it can still be used. One that has been quiet for
    /// half the server's limit is dropped, so a request never races its close.
    fn reuse(&mut self) -> Option<BufReader<TcpStream>> {
        let (c, last) = self.conn.take()?;
        if last.elapsed() > IDLE / 2 || !c.buffer().is_empty() {
            return None;
        }
        let s = c.get_ref();
        s.set_nonblocking(true).ok()?;
        let quiet =
            matches!(s.peek(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
        s.set_nonblocking(false).ok()?;
        quiet.then_some(c)
    }

    /// Send one request. It goes out again on a new connection only when the
    /// first one could not take all of it, so the server never runs it twice.
    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), CallError> {
        let b = body
            .map(|b| serde_json::to_vec(b).unwrap())
            .unwrap_or_default();
        let mut msg = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n", self.port, b.len()).into_bytes();
        msg.extend_from_slice(&b);
        let mut c = match self.reuse() {
            Some(mut c) => match c.get_mut().write_all(&msg) {
                Ok(()) => c,
                Err(_) => self.fresh(&msg)?,
            },
            None => self.fresh(&msg)?,
        };
        c.get_ref().set_read_timeout(Some(timeout)).ok();
        let (code, body, keep) = read_response(&mut c).map_err(CallError::Lost)?;
        if keep {
            self.conn = Some((c, Instant::now()));
        }
        Ok((code, body))
    }

    /// Connect and send. A request that did not go out whole was not received
    /// whole, and the server runs only whole requests.
    fn fresh(&self, msg: &[u8]) -> Result<BufReader<TcpStream>, CallError> {
        let mut c = self.connect()?;
        c.get_mut()
            .write_all(msg)
            .map_err(|e| CallError::NotSent(e.to_string()))?;
        Ok(c)
    }
}

/// Status, body, and whether the connection can be used again.
fn read_response(r: &mut BufReader<TcpStream>) -> Result<(u16, Vec<u8>, bool), String> {
    let mut line = String::new();
    let err = |e: std::io::Error| e.to_string();
    if r.read_line(&mut line).map_err(err)? == 0 {
        return Err("the connection closed without an answer".into());
    }
    let code = line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("bad response")?;
    let (mut len, mut keep) = (None, false);
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(err)? == 0 {
            return Err("bad response".into());
        }
        let h = line.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse::<usize>().ok();
            } else if k.eq_ignore_ascii_case("connection") {
                keep = v.trim().eq_ignore_ascii_case("keep-alive");
            }
        }
    }
    let mut body = vec![];
    match len {
        Some(n) => {
            body.resize(n, 0);
            r.read_exact(&mut body).map_err(err)?;
        }
        None => {
            r.read_to_end(&mut body).map_err(err)?;
        }
    }
    Ok((code, body, keep && len.is_some()))
}

/// One request on its own connection.
pub fn local_request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    timeout: Duration,
) -> Result<(u16, Vec<u8>), String> {
    Client::new(port)
        .request(method, path, body, timeout)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(super::decode("/files/my%20clip.mp4"), "/files/my clip.mp4");
        assert_eq!(super::decode("100%"), "100%");
        assert_eq!(super::decode("%aé"), "%aé");
        assert_eq!(super::decode("%e2%9c%93"), "✓");
    }
}
