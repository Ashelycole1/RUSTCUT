//! `cinemind bench`: how long an agent waits for each kind of call.
//!
//! It is measured from the outside: this program starts itself as an MCP server
//! and talks to it over stdio, as Claude Code or Codex would, on media it makes
//! itself in a temporary folder.

use crate::Args;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const CLIPS: usize = 100;

type R<T> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// A child process that does not outlive the benchmark.
struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Removed at the end, unless something in it is still in use.
struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// An MCP client on a server's stdin and stdout.
struct Agent {
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    child: Kill,
}

impl Agent {
    fn start(root: &Path, port: u16) -> R<Agent> {
        let mut c = Command::new(std::env::current_exe().map_err(text)?)
            .args(["mcp", "--port", &port.to_string()])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(text)?;
        let to = c.stdin.take();
        let from = BufReader::new(c.stdout.take().ok_or("no stdout")?);
        Ok(Agent {
            to,
            from,
            child: Kill(c),
        })
    }

    fn rpc(&mut self, method: &str, params: Value) -> R<Value> {
        let to = self.to.as_mut().ok_or("the server was closed")?;
        let mut line =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        line.push('\n');
        to.write_all(line.as_bytes()).map_err(text)?;
        to.flush().map_err(text)?;
        let mut answer = String::new();
        if self.from.read_line(&mut answer).map_err(text)? == 0 {
            return Err(format!("the server stopped during {method}"));
        }
        let mut v: Value = serde_json::from_str(&answer).map_err(text)?;
        Ok(v["result"].take())
    }

    /// Milliseconds the call took, and its data.
    fn call(&mut self, tool: &str, args: Value) -> R<(f64, Value)> {
        let t = Instant::now();
        let r = self.rpc("tools/call", json!({"name": tool, "arguments": args}))?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let said = r["content"][0]["text"].as_str().unwrap_or("");
        if r["isError"] != false {
            return Err(format!("{tool}: {said}"));
        }
        let data = said
            .split_once('\n')
            .and_then(|(_, d)| serde_json::from_str(d).ok());
        Ok((ms, data.unwrap_or(Value::Null)))
    }

    /// End the session the way a client does, so the project is saved.
    fn close(mut self) {
        self.to = None;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && matches!(self.child.0.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Row {
    what: &'static str,
    ms: Vec<f64>,
}

impl Row {
    fn median(&self) -> f64 {
        let mut v = self.ms.clone();
        v.sort_by(f64::total_cmp);
        let n = v.len();
        (v[(n - 1) / 2] + v[n / 2]) / 2.0
    }
    fn max(&self) -> f64 {
        self.ms.iter().copied().fold(0.0, f64::max)
    }
    fn json(&self) -> Value {
        let r = |x: f64| (x * 100.0).round() / 100.0;
        json!({"what": self.what, "n": self.ms.len(), "median_ms": r(self.median()), "max_ms": r(self.max()), "total_ms": r(self.ms.iter().sum())})
    }
}

/// Run `n` calls and keep their times.
fn times(n: usize, mut f: impl FnMut(usize) -> R<f64>) -> R<Vec<f64>> {
    (0..n).map(&mut f).collect()
}

fn free_port() -> R<u16> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(text)?;
    Ok(l.local_addr().map_err(text)?.port())
}

/// Start an editor server on `port` and wait until it answers.
fn serve(root: &Path, port: u16) -> R<Kill> {
    let k = Kill(
        Command::new(std::env::current_exe().map_err(text)?)
            .args(["serve", "--port", &port.to_string()])
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(text)?,
    );
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        let wait = Duration::from_secs(1);
        if cm_server::http::local_request(port, "GET", "/api/health", None, wait).is_ok() {
            return Ok(k);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!("the editor server did not start on port {port}"))
}

fn measure(a: &mut Agent, media: &[PathBuf]) -> R<Vec<Row>> {
    let mut rows = vec![];
    let mut row = |what: &'static str, ms: Vec<f64>| {
        eprintln!("  measured: {what}");
        rows.push(Row { what, ms });
    };
    a.rpc("initialize", json!({"protocolVersion": "2025-06-18"}))?;
    a.call(
        "project_create",
        json!({"name": "bench", "aspect": "16:9", "dir": "project"}),
    )?;
    let (ms, d) = a.call("assets_import", json!({"paths": media}))?;
    row("import 2 clips", vec![ms]);
    let ids: Vec<Value> = d["assets"]
        .as_array()
        .ok_or("the import returned no assets")?
        .iter()
        .map(|x| x["id"].clone())
        .collect();
    if ids.len() != media.len() {
        return Err(format!("the import failed: {}", d["errors"]));
    }
    let clip = |i: usize| json!({"asset_id": ids[i % ids.len()], "source_in": (i % 40) as f64 / 10.0, "duration": 1});
    let mut clips = vec![];
    row(
        "add clip",
        times(CLIPS, |i| {
            let (ms, d) = a.call("timeline_add_clip", clip(i))?;
            clips.push(d["clip_id"].clone());
            Ok(ms)
        })?,
    );
    row(
        "update clip",
        times(CLIPS, |i| {
            let v = json!({"clip_id": clips[i], "patch": {"opacity": 0.9}});
            Ok(a.call("timeline_update_clip", v)?.0)
        })?,
    );
    row(
        "undo",
        times(CLIPS / 2, |_| Ok(a.call("project_undo", json!({}))?.0))?,
    );
    row(
        "inspect (100 clips)",
        times(10, |_| Ok(a.call("project_inspect", json!({}))?.0))?,
    );
    row(
        "inspect, brief, 10 s",
        times(10, |_| {
            let v = json!({"clips_from": 40, "clips_to": 50, "fields": "brief"});
            Ok(a.call("project_inspect", v)?.0)
        })?,
    );
    let calls: Vec<Value> = (0..CLIPS)
        .map(|i| json!({"tool": "timeline_add_clip", "args": clip(i)}))
        .collect();
    row(
        "batch: add 100 clips",
        times(3, |_| {
            let (ms, _) = a.call("project_batch", json!({"calls": calls}))?;
            a.call("project_undo", json!({}))?;
            Ok(ms)
        })?,
    );
    let at = [3.5, 21.5, 47.5, 66.5, 92.5];
    row(
        "frame, new",
        times(at.len(), |i| {
            Ok(a.call("review_render_frame", json!({"time": at[i]}))?.0)
        })?,
    );
    row(
        "frame, same again",
        times(5, |_| {
            Ok(a.call("review_render_frame", json!({"time": 47.5}))?.0)
        })?,
    );
    let sheet = json!({"times": [2.5, 12.5, 30.5, 55.5, 70.5, 95.5]});
    row(
        "contact sheet of 6, new",
        vec![a.call("review_contact_sheet", sheet.clone())?.0],
    );
    row(
        "contact sheet, same again",
        times(2, |_| Ok(a.call("review_contact_sheet", sheet.clone())?.0))?,
    );
    Ok(rows)
}

pub fn run(args: &Args) -> R<()> {
    cm_media::tools().map_err(text)?;
    let started = Instant::now();
    let root = std::env::temp_dir().join(format!("cinemind-bench-{}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(text)?;
    let root = Folder(root);
    eprintln!("Making test media in {} ...", root.0.display());
    // At 720p the editor makes no background proxies, which would compete with
    // what is measured.
    let media: Vec<PathBuf> = ["testsrc2", "smptehdbars"]
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let f = root.0.join(format!("clip{i}.mp4"));
            cm_media::generate_test_clip(&f, 6.0, 1280, 720, p, 220 * (i as u32 + 1))
                .map_err(text)?;
            Ok(f)
        })
        .collect::<R<_>>()?;
    let port = match args.flag("port") {
        Some(p) => p.parse().map_err(|_| "--port takes a number")?,
        None => free_port()?,
    };
    let server = args
        .has("server")
        .then(|| serve(&root.0, port))
        .transpose()?;
    let mut agent = Agent::start(&root.0, port)?;
    let rows = measure(&mut agent, &media);
    agent.close();
    drop(server);
    let rows = rows?;

    let through = if args.has("server") {
        "MCP through a running editor server"
    } else {
        "MCP, no editor open"
    };
    let build = if cfg!(debug_assertions) {
        "debug build, slower than a release"
    } else {
        "release build"
    };
    if args.has("json") {
        let v = json!({"version": env!("CARGO_PKG_VERSION"), "build": build, "through": through, "seconds": started.elapsed().as_secs(), "results": rows.iter().map(Row::json).collect::<Vec<_>>()});
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return Ok(());
    }
    println!("\n{through} ({build})\n");
    println!(
        "{:<28}{:>6}{:>12}{:>12}",
        "", "calls", "median ms", "slowest ms"
    );
    for r in &rows {
        println!(
            "{:<28}{:>6}{:>12.1}{:>12.1}",
            r.what,
            r.ms.len(),
            r.median(),
            r.max()
        );
    }
    println!("\nTook {} s.", started.elapsed().as_secs());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Row;

    #[test]
    fn the_median_is_the_middle_value() {
        let m = |ms: &[f64]| {
            Row {
                what: "",
                ms: ms.to_vec(),
            }
            .median()
        };
        assert_eq!(m(&[9.0, 1.0, 2.0]), 2.0);
        assert_eq!(m(&[4.0, 1.0, 2.0, 100.0]), 3.0);
        assert_eq!(m(&[5.0]), 5.0);
    }
}
