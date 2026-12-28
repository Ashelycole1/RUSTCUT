//! `rustcut` — the AI-native video editor.
#![forbid(unsafe_code)]

use cm_director::{agent, Studio};
use cm_server::{connect, mcp::Mcp, Server, DEFAULT_PORT};
use serde_json::{json, Value};
use std::path::PathBuf;
mod app;
mod bench;

use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

const HELP: &str = "rustcut — the AI-native video editor

USAGE
  rustcut serve [--port 7878] [--open] [--project <path>]   Editor UI + API + live agent
  rustcut app [--project <path>] [--install]                The editor as a desktop app (--install adds shortcuts)
  rustcut connect [agent | all]                             Add RustCut to Claude Code, Codex, Gemini, Kiro, OpenCode...
  rustcut mcp [--port 7878]                                 MCP server on stdio, for any agent
  rustcut agent \"<what you want>\" [--project <path>]        Let the AI director edit from the terminal
  rustcut demo [--dir rustcut-demo] [--no-export]          Zero-config demo: builds, critiques, exports
  rustcut init <name> [--aspect 9:16] [--dir <path>]        New project
  rustcut inspect <project>                                 Tracks, clips and times
  rustcut frame <project> <seconds> [--out frame.jpg]       Render one frame
  rustcut render <project> [--quality high] [--all-aspects] Export (runs loudness + credits)
  rustcut tools                                             List every tool the AI can call
  rustcut call <tool> ['<json args>'] [--project <path>]    Call one tool
  rustcut key set [provider] | use <provider> [--model m]   API key and provider for the in-app agent
  rustcut key status | clear                                (anthropic, openai, openrouter, gemini, groq,
                                                             deepseek, mistral, xai, qwen, moonshot, zai, minimax,
                                                             cohere, together, fireworks, cerebras, nvidia,
                                                             huggingface, vercel, lmstudio, ollama, custom)
  rustcut bench [--server] [--json]                         Time agent calls on made-up media (about a minute)
  rustcut doctor                                            Check ffmpeg, filters, whisper, key
  rustcut setup whisper [tiny|base|small]                   Download a local whisper model

ENV
  ANTHROPIC_API_KEY, OPENAI_API_KEY, OPENROUTER_API_KEY, GEMINI_API_KEY, GROQ_API_KEY,
  DEEPSEEK_API_KEY, MISTRAL_API_KEY, XAI_API_KEY
                     keys for the in-app agent (or `rustcut key set`, or .env.local)
  RUSTCUT_PROVIDER  which provider to use when several keys exist
  RUSTCUT_MODEL     model id (default: the provider's, claude-opus-5-5 for Anthropic)
  RUSTCUT_BASE_URL  server address for ollama or any OpenAI-compatible server
  RUSTCUT_EFFORT    low | medium | high | xhigh | max (default high)
";

struct Args {
    pos: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(raw: Vec<String>) -> Args {
        let (mut pos, mut flags) = (vec![], vec![]);
        let mut it = raw.into_iter().peekable();
        while let Some(a) = it.next() {
            if let Some(f) = a.strip_prefix("--") {
                if let Some((k, v)) = f.split_once('=') {
                    flags.push((k.to_string(), Some(v.to_string())));
                } else {
                    let v = it.next_if(|n| !n.starts_with("--"));
                    flags.push((f.to_string(), v));
                }
            } else {
                pos.push(a);
            }
        }
        Args { pos, flags }
    }
    fn flag(&self, k: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(n, _)| n == k)
            .and_then(|(_, v)| v.as_deref())
    }
    fn has(&self, k: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == k)
    }
    fn port(&self) -> u16 {
        self.flag("port")
            .and_then(|p| p.parse().ok())
            .unwrap_or(DEFAULT_PORT)
    }
}

fn main() -> ExitCode {
    let mut raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.is_empty() {
        // A double-click (or plain `rustcut`) opens the editor, like `code`.
        return match open_desktop_app() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}\n\nRun `rustcut help` for every command.");
                ExitCode::FAILURE
            }
        };
    }
    if matches!(raw[0].as_str(), "-h" | "--help" | "help") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if matches!(raw[0].as_str(), "-V" | "--version") {
        println!("rustcut {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let cmd = raw.remove(0);
    let a = Args::parse(raw);
    match run(&cmd, &a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// First launch adds Desktop and Start-menu shortcuts, then the editor opens.
fn open_desktop_app() -> Result<(), String> {
    let marker = app::home().join(".rustcut").join("shortcuts-added");
    if needs_shortcuts(marker.exists()) {
        match app::install() {
            Ok(msg) => {
                eprintln!("{msg}");
                let _ = std::fs::write(&marker, env!("CARGO_PKG_VERSION"));
            }
            Err(e) => eprintln!("Could not add shortcuts ({e}); opening the editor anyway."),
        }
    }
    eprintln!("Opening the RustCut editor. Run `rustcut help` for every command.");
    #[cfg(windows)]
    return app::start_windowless(&[]);
    #[cfg(not(windows))]
    app::run(studio_with(None)?, DEFAULT_PORT)
}

/// Shortcuts are added once, on the first plain launch.
fn needs_shortcuts(marker_exists: bool) -> bool {
    !marker_exists
}

fn root() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn studio_with(project: Option<&str>) -> Result<cm_director::Shared, String> {
    let st = Studio::new(root());
    if let Some(p) = project {
        st.open(&PathBuf::from(p))?;
    }
    Ok(st)
}

/// Let background jobs finish and put every edit on disk before the process ends.
fn finish(st: &cm_director::Shared) -> Result<(), String> {
    st.wait_jobs(); // e.g. an import's proxy, so it lands in the project file
    st.flush()
}

fn print_out(o: &cm_director::Out) {
    println!("{}", o.summary);
    if !o.data.is_null() && o.data != json!({}) {
        println!("{}", serde_json::to_string_pretty(&o.data).unwrap());
    }
}

/// `rustcut connect`: list the agents, or add RustCut to one, or to all found.
fn connect_agents(which: Option<&str>) -> Result<(), String> {
    let home = cm_core::home::home().ok_or("no home folder")?;
    let program = connect::program();
    let list = connect::list(&home, &program);
    let rows = list.as_array().unwrap();
    let Some(which) = which else {
        for r in rows {
            let state = match (&r["connected"], &r["found"]) {
                (Value::Bool(true), _) => "connected",
                (_, Value::Bool(true)) => "found, not connected",
                _ => "not found",
            };
            println!(
                "{:<16} {:<16} {state}",
                r["id"].as_str().unwrap(),
                r["name"].as_str().unwrap()
            );
        }
        println!("\nConnect one with `rustcut connect <name>`, or everything found with `rustcut connect all`.\nAny other agent: paste this message into it, and it connects itself.\n{}\n\nOr add this to its MCP settings.\n{}", connect::ask(&program), serde_json::to_string_pretty(&connect::snippet(&program)).unwrap());
        return Ok(());
    };
    let mut failed = 0;
    for r in rows {
        if which == "all" && r["found"] != true || which != "all" && r["id"] != which {
            continue;
        }
        let c = connect::find(r["id"].as_str().unwrap()).unwrap();
        match connect::connect(c, &home, &program) {
            Ok(m) => println!("{m}"),
            Err(e) if which == "all" => {
                failed += 1;
                eprintln!("{}: {e}", c.name);
            }
            Err(e) => return Err(e),
        }
    }
    if which != "all" && connect::find(which).is_none() {
        return Err(format!(
            "no agent called '{which}'. Run `rustcut connect` to see the names."
        ));
    }
    if failed > 0 {
        return Err(format!("{failed} could not be connected"));
    }
    Ok(())
}

fn run(cmd: &str, a: &Args) -> Result<(), String> {
    match cmd {
        "serve" => {
            let port = a.port();
            let st = studio_with(a.flag("project"))?;
            let srv = Server::new(st, port);
            let url = format!("http://127.0.0.1:{port}");
            eprintln!("RustCut is running at {url}  (Ctrl+C to stop)");
            let k = agent::key_status(&root());
            if k["configured"] != true {
                eprintln!(
                    "  In-app agent: add a key in Settings (Anthropic, OpenAI, OpenRouter, Gemini…) or run `rustcut key set <provider>`."
                );
            }
            eprintln!("  Agents: `rustcut connect` lets Claude Code, Codex, Gemini, Kiro and others edit here.");
            if a.has("open") {
                open_browser(&url);
            }
            srv.run()
        }
        "app" => {
            if a.has("install") {
                eprintln!("{}", app::install()?);
                return Ok(());
            }
            #[cfg(windows)]
            if !a.has("windowless") {
                let mut pass = vec!["--port".to_string(), a.port().to_string()];
                if let Some(p) = a.flag("project") {
                    pass.extend(["--project".to_string(), p.to_string()]);
                }
                return app::start_windowless(&pass);
            }
            app::run(studio_with(a.flag("project"))?, a.port())
        }
        "mcp" => {
            Mcp::new(root(), a.port()).run();
            Ok(())
        }
        "connect" => connect_agents(a.pos.first().map(String::as_str)),
        "agent" => {
            let msg = a.pos.join(" ");
            if msg.trim().is_empty() {
                return Err(
                    "say what you want, e.g. rustcut agent \"cut my clips into a 30s reel\"".into(),
                );
            }
            let st = studio_with(a.flag("project"))?;
            let mut ag = agent::Agent::from_env(&root())?;
            let rx = st.bus.subscribe();
            std::thread::spawn(move || {
                for ev in rx {
                    let v: Value = serde_json::from_str(&ev).unwrap_or(Value::Null);
                    if v["type"] != "agent" {
                        continue;
                    }
                    match v["kind"].as_str().unwrap_or("") {
                        "thinking" => eprintln!(
                            "\x1b[2m· {}\x1b[0m",
                            first_line(v["text"].as_str().unwrap_or(""))
                        ),
                        "text" => println!("\n{}", v["text"].as_str().unwrap_or("")),
                        "tool" => eprintln!(
                            "\x1b[36m→ {}\x1b[0m {}",
                            v["name"].as_str().unwrap_or(""),
                            short(&v["input"])
                        ),
                        "tool_result" => eprintln!(
                            "  {} {}",
                            if v["ok"] == true {
                                "\x1b[32m✓\x1b[0m"
                            } else {
                                "\x1b[31m✗\x1b[0m"
                            },
                            first_line(v["summary"].as_str().unwrap_or(""))
                        ),
                        "error" => eprintln!("\x1b[31m{}\x1b[0m", v["text"].as_str().unwrap_or("")),
                        _ => {}
                    }
                }
            });
            let r = ag.run(&st, &msg, &AtomicBool::new(false));
            finish(&st)?;
            let r = r?;
            std::thread::sleep(std::time::Duration::from_millis(100));
            eprintln!("\n({} steps, {})", r.steps, r.stop_reason);
            Ok(())
        }
        "bench" => bench::run(a),
        "demo" => {
            let dir = PathBuf::from(a.flag("dir").unwrap_or("rustcut-demo"));
            eprintln!(
                "Building the demo in {} (generates media, edits, critiques{})…",
                dir.display(),
                if a.has("no-export") { "" } else { ", exports" }
            );
            let st = Studio::new(root());
            let v = cm_director::run_demo(&st, &dir, !a.has("no-export"));
            finish(&st)?;
            let v = v?;
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            Ok(())
        }
        "init" => {
            let name = a.pos.first().ok_or("name required: rustcut init <name>")?;
            let st = Studio::new(root());
            let mut args = json!({"name": name, "aspect": a.flag("aspect").unwrap_or("9:16")});
            if let Some(d) = a.flag("dir") {
                args["dir"] = json!(d);
            }
            print_out(&cm_director::call(&st, "project_create", &args, "user")?);
            finish(&st)?;
            Ok(())
        }
        "inspect" => {
            let st = studio_with(Some(a.pos.first().ok_or("project path required")?))?;
            print_out(&cm_director::call(
                &st,
                "project_inspect",
                &json!({}),
                "user",
            )?);
            Ok(())
        }
        "frame" => {
            let st = studio_with(Some(a.pos.first().ok_or("project path required")?))?;
            let t: f64 = a
                .pos
                .get(1)
                .and_then(|s| s.parse().ok())
                .ok_or("time in seconds required")?;
            let o = cm_director::call(
                &st,
                "review_render_frame",
                &json!({"time": t, "scale": 1.0}),
                "user",
            )?;
            if let (Some(src), Some(out)) = (&o.image, a.flag("out")) {
                std::fs::copy(src, out).map_err(|e| e.to_string())?;
                println!("{out}");
            } else {
                print_out(&o);
            }
            Ok(())
        }
        "render" => {
            let st = studio_with(Some(a.pos.first().ok_or("project path required")?))?;
            let mut args = json!({"quality": a.flag("quality").unwrap_or("high")});
            if a.has("all-aspects") {
                args["all_aspects"] = json!(true);
            }
            for k in ["codec", "output", "name"] {
                if let Some(v) = a.flag(k) {
                    args[k] = json!(v);
                }
            }
            print_out(&cm_director::call(&st, "export_render", &args, "user")?);
            finish(&st)?;
            Ok(())
        }
        "tools" => {
            for t in cm_director::registry() {
                println!("{:<26} {}", t.name, t.description);
            }
            Ok(())
        }
        "call" => {
            let name = a.pos.first().ok_or("tool name required")?;
            let args: Value = match a.pos.get(1) {
                Some(j) => {
                    serde_json::from_str(j).map_err(|e| format!("args must be JSON: {e}"))?
                }
                None => json!({}),
            };
            let st = studio_with(a.flag("project"))?;
            let r = cm_director::call(&st, name, &args, "user");
            finish(&st)?;
            print_out(&r?);
            Ok(())
        }
        "key" => match a.pos.first().map(|s| s.as_str()).unwrap_or("status") {
            "set" => {
                let p = a
                    .pos
                    .get(1)
                    .map(|p| {
                        cm_director::providers::get(p).ok_or_else(|| {
                            format!(
                                "unknown provider '{p}'. One of: {}",
                                cm_director::providers::PROVIDERS
                                    .iter()
                                    .map(|p| p.id)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        })
                    })
                    .transpose()?
                    .unwrap_or(&cm_director::providers::PROVIDERS[0]);
                eprintln!(
                    "Paste your {} API key and press Enter (it is stored in {}):",
                    p.name,
                    agent::config_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                );
                let mut k = String::new();
                std::io::stdin()
                    .read_line(&mut k)
                    .map_err(|e| e.to_string())?;
                let k = k.trim();
                if k.len() < 16 {
                    return Err("that does not look like an API key".into());
                }
                let mut keys = agent::read_config()["api_keys"].clone();
                if !keys.is_object() {
                    keys = json!({});
                }
                keys[p.id] = json!(k);
                agent::write_config(&json!({"api_keys": keys, "provider": p.id}))?;
                eprintln!("Saved. The in-app agent now uses {}.", p.name);
                Ok(())
            }
            "use" => {
                let p = a
                    .pos
                    .get(1)
                    .and_then(|p| cm_director::providers::get(p))
                    .ok_or("say which provider, e.g. rustcut key use openrouter")?;
                let mut patch = json!({"provider": p.id});
                if let Some(m) = a.flag("model") {
                    let mut models = agent::read_config()["models"].clone();
                    if !models.is_object() {
                        models = json!({});
                    }
                    models[p.id] = json!(m);
                    patch["models"] = models;
                }
                agent::write_config(&patch)?;
                eprintln!(
                    "The in-app agent now uses {} ({}).",
                    p.name,
                    agent::model_for(p)
                );
                Ok(())
            }
            "clear" => {
                agent::write_config(&json!({"anthropic_api_key": null, "api_keys": null}))?;
                eprintln!("Removed the stored keys.");
                Ok(())
            }
            _ => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&agent::key_status(&root())).unwrap()
                );
                Ok(())
            }
        },
        "doctor" => doctor(),
        "setup" => match a.pos.first().map(|s| s.as_str()) {
            Some("whisper") => {
                let size = a.pos.get(1).map(|s| s.as_str()).unwrap_or("base");
                if !matches!(
                    size,
                    "tiny"
                        | "base"
                        | "small"
                        | "tiny.en"
                        | "base.en"
                        | "small.en"
                        | "medium"
                        | "large-v3-turbo"
                        | "large-v3-turbo-q5_0"
                ) {
                    return Err("model must be tiny, base or small (optionally .en), medium, large-v3-turbo-q5_0 or large-v3-turbo".into());
                }
                let dir = cm_analysis::transcribe::models_dir();
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let out = dir.join(format!("ggml-{size}.bin"));
                let url = format!(
                    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{size}.bin"
                );
                eprintln!("Downloading {url}\n  → {}", out.display());
                let ok = std::process::Command::new("curl")
                    .args(["-L", "--fail", "-o"])
                    .arg(&out)
                    .arg(&url)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if ok {
                    Ok(())
                } else {
                    Err("download failed".into())
                }
            }
            _ => Err("usage: rustcut setup whisper [tiny|base|small]".into()),
        },
        other => Err(format!("unknown command '{other}'. Run `rustcut help`.")),
    }
}

fn doctor() -> Result<(), String> {
    let mark = |ok: bool| {
        if ok {
            "\x1b[32m✓\x1b[0m"
        } else {
            "\x1b[33m!\x1b[0m"
        }
    };
    let ff = cm_media::tools();
    println!(
        "{} ffmpeg      {}",
        mark(ff.is_ok()),
        match &ff {
            Ok(t) => t.ffmpeg.display().to_string(),
            Err(e) => e.to_string(),
        }
    );
    if ff.is_ok() {
        println!("  {}", cm_media::version().unwrap_or_default());
        for f in [
            "subtitles",
            "xfade",
            "loudnorm",
            "sidechaincompress",
            "lut3d",
            "whisper",
            "zscale",
        ] {
            println!("  {} filter {f}", mark(cm_media::has_filter(f)));
        }
    }
    let model = cm_analysis::transcribe::find_model();
    println!(
        "{} whisper     {}",
        mark(model.is_some() || cm_media::has_filter("whisper")),
        model
            .map(|m| m.display().to_string())
            .unwrap_or_else(|| "no local model (run `rustcut setup whisper`)".into())
    );
    let k = agent::key_status(&root());
    println!(
        "{} agent key   {}",
        mark(k["configured"] == true),
        if k["configured"] == true {
            format!(
                "{} · key from {} · model {}",
                k["provider_name"].as_str().unwrap_or(""),
                k["source"].as_str().unwrap_or(""),
                k["model"].as_str().unwrap_or("")
            )
        } else {
            "not set (optional; `rustcut key set`)".into()
        }
    );
    let curl = std::process::Command::new("curl")
        .arg("--version")
        .output()
        .is_ok();
    println!(
        "{} curl        {}",
        mark(curl),
        if curl {
            "available (agent + stock assets)"
        } else {
            "missing"
        }
    );
    Ok(())
}

pub(crate) fn open_browser(url: &str) {
    let r = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if r.is_err() {
        eprintln!("Open {url} in your browser.");
    }
}

fn first_line(s: &str) -> String {
    let l = s.lines().next().unwrap_or("");
    if l.chars().count() > 140 {
        format!("{}…", l.chars().take(140).collect::<String>())
    } else {
        l.to_string()
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 120 {
        format!("{}…", s.chars().take(120).collect::<String>())
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_only_on_the_first_plain_launch() {
        assert!(needs_shortcuts(false));
        assert!(!needs_shortcuts(true));
    }

    #[test]
    fn help_still_lists_the_app_command() {
        assert!(HELP.contains("rustcut app"));
    }
}
