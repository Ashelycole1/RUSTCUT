//! Adding RustCut to other programs' MCP settings, so any agent can edit.
//!
//! Each program keeps a settings file in the person's home folder. RustCut adds
//! one entry named `rustcut` and leaves everything else as it was. A file it
//! can't read is never written, and the first change keeps a copy beside it.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

enum How {
    /// JSON with an `mcpServers` object.
    Json,
    /// GitHub Copilot: the same, but each entry also says its kind and tools.
    Copilot,
    /// OpenCode: servers under `mcp`, or `mcp.servers` once a file is in the
    /// version 2 layout. Version 2 still reads the first kind.
    OpenCode,
    /// Codex: a TOML table for each server.
    Toml,
    /// Claude Code owns its file and changes it while running, so it is asked.
    Claude,
}

pub struct Client {
    pub id: &'static str,
    pub name: &'static str,
    how: How,
    /// Settings file, from the home folder. The first is the current one; the
    /// others are older places, changed only when they already exist.
    files: &'static [&'static str],
    /// The program is here if any of these exist.
    signs: &'static [&'static str],
}

const CLAUDE_DESKTOP: &str = if cfg!(windows) {
    "AppData/Roaming/Claude/claude_desktop_config.json"
} else if cfg!(target_os = "macos") {
    "Library/Application Support/Claude/claude_desktop_config.json"
} else {
    ".config/Claude/claude_desktop_config.json"
};
const CLAUDE_DESKTOP_DIR: &str = if cfg!(windows) {
    "AppData/Roaming/Claude"
} else if cfg!(target_os = "macos") {
    "Library/Application Support/Claude"
} else {
    ".config/Claude"
};

pub const CLIENTS: &[Client] = &[
    Client {
        id: "claude",
        name: "Claude Code",
        how: How::Claude,
        files: &[".claude.json"],
        signs: &[".claude.json"],
    },
    Client {
        id: "codex",
        name: "Codex",
        how: How::Toml,
        files: &[".codex/config.toml"],
        signs: &[".codex"],
    },
    Client {
        id: "gemini",
        name: "Gemini CLI",
        how: How::Json,
        files: &[".gemini/settings.json"],
        signs: &[".gemini/settings.json"],
    },
    Client {
        id: "antigravity",
        name: "Antigravity",
        how: How::Json,
        files: &[
            ".gemini/config/mcp_config.json",
            ".gemini/antigravity/mcp_config.json",
        ],
        signs: &[".gemini/config", ".gemini/antigravity"],
    },
    Client {
        id: "kiro",
        name: "Kiro",
        how: How::Json,
        files: &[".kiro/settings/mcp.json"],
        signs: &[".kiro"],
    },
    Client {
        id: "cursor",
        name: "Cursor",
        how: How::Json,
        files: &[".cursor/mcp.json"],
        signs: &[".cursor"],
    },
    Client {
        id: "opencode",
        name: "OpenCode",
        how: How::OpenCode,
        files: &[
            ".config/opencode/opencode.json",
            ".config/opencode/opencode.jsonc",
        ],
        signs: &[".config/opencode"],
    },
    Client {
        id: "copilot",
        name: "GitHub Copilot",
        how: How::Copilot,
        files: &[".copilot/mcp-config.json"],
        signs: &[".copilot"],
    },
    Client {
        id: "windsurf",
        name: "Windsurf",
        how: How::Json,
        files: &[".codeium/windsurf/mcp_config.json"],
        signs: &[".codeium/windsurf"],
    },
    Client {
        id: "claude-desktop",
        name: "Claude Desktop",
        how: How::Json,
        files: &[CLAUDE_DESKTOP],
        signs: &[CLAUDE_DESKTOP_DIR],
    },
];

pub fn find(id: &str) -> Option<&'static Client> {
    CLIENTS.iter().find(|c| c.id == id)
}

/// The program that agents should start: this one.
pub fn program() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "rustcut".into())
}

/// The entry for programs that aren't in the list.
pub fn snippet(program: &str) -> Value {
    json!({"mcpServers": {"rustcut": {"command": program, "args": ["mcp"]}}})
}

/// A message to paste into any agent, so that it connects itself.
pub fn ask(program: &str) -> String {
    format!("Add a local MCP server named \"rustcut\" to your own settings, for all projects. It runs over stdio. Command: {program} Arguments: mcp. Keep my other servers as they are, and tell me if I need to restart you.")
}

fn read(file: &Path) -> Result<String, String> {
    match std::fs::read_to_string(file) {
        Ok(s) => Ok(s.trim_start_matches('\u{feff}').to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("can't read {}: {e}", file.display())),
    }
}

/// The whole file is replaced at once, so a crash can't leave half of it.
fn write(file: &Path, old: &str, new: &str) -> Result<(), String> {
    // A link to a shared file stays a link: change what it points at.
    let real = std::fs::canonicalize(file);
    let file = real.as_deref().unwrap_or(file);
    if old == new {
        return Ok(());
    }
    let err = |e: std::io::Error| format!("can't write {}: {e}", file.display());
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(err)?;
    }
    let beside = |end: &str| {
        let mut p = file.as_os_str().to_owned();
        p.push(end);
        PathBuf::from(p)
    };
    let copy = beside(".before-rustcut");
    if !old.is_empty() && !copy.exists() {
        std::fs::copy(file, copy).map_err(err)?;
    }
    let tmp = beside(".rustcut-tmp");
    std::fs::write(&tmp, new).map_err(err)?;
    std::fs::rename(&tmp, file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err(e)
    })
}

fn parse(text: &str, file: &Path) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(format!(
            "{} has something in it RustCut can't read (comments, perhaps), so it was left alone. Add the entry by hand.",
            file.display()
        )),
    }
}

fn with_json(text: &str, file: &Path, entry: Value) -> Result<String, String> {
    let mut all = parse(text, file)?;
    let servers = all.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err(format!(
            "mcpServers in {} is not a list of servers, so it was left alone.",
            file.display()
        ));
    };
    // Settings the person added to our entry (an env, a switch) stay.
    match (
        servers.get_mut("rustcut").and_then(Value::as_object_mut),
        entry,
    ) {
        (Some(old), Value::Object(new)) => old.extend(new),
        (_, entry) => {
            servers.insert("rustcut".into(), entry);
        }
    }
    Ok(serde_json::to_string_pretty(&all).unwrap() + "\n")
}

/// OpenCode reads either name; use the one that is there.
fn opencode_file(home: &Path) -> PathBuf {
    let [json, jsonc] = ["", "c"].map(|c| home.join(format!(".config/opencode/opencode.json{c}")));
    if jsonc.exists() && !json.exists() {
        jsonc
    } else {
        json
    }
}

fn with_opencode(text: &str, file: &Path, program: &str) -> Result<String, String> {
    let mut all = parse(text, file)?;
    let mcp = all.entry("mcp").or_insert_with(|| json!({}));
    let mut entry = json!({"type": "local", "command": [program, "mcp"]});
    let at = if mcp["servers"].is_object() {
        &mut mcp["servers"]
    } else {
        entry["enabled"] = json!(true);
        // Milliseconds: an export can take many minutes. Version 2 waits by itself.
        entry["timeout"] = json!(3_600_000);
        mcp
    };
    let Some(at) = at.as_object_mut() else {
        return Err(format!(
            "mcp in {} is not a list of servers, so it was left alone.",
            file.display()
        ));
    };
    at.insert("rustcut".into(), entry);
    Ok(serde_json::to_string_pretty(&all).unwrap() + "\n")
}

const TABLE: &str = "[mcp_servers.rustcut]";

fn is_table(line: &str) -> bool {
    line.split('#').next().unwrap_or("").trim().replace('"', "") == TABLE
}

/// Codex's file is edited as text, so comments and order stay as they were.
fn with_toml(text: &str, program: &str) -> String {
    // A JSON string is also a valid TOML one.
    let program = Value::from(program);
    // Codex gives up on a tool after a minute; exports take longer than that.
    let ours = format!("{TABLE}\ncommand = {program}\nargs = [\"mcp\"]\ntool_timeout_sec = 3600\n");
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().position(|l| is_table(l)) else {
        let gap = if text.trim().is_empty() { "" } else { "\n\n" };
        return format!("{}{gap}{ours}", text.trim_end());
    };
    let end = lines[at + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |n| at + 1 + n);
    let mut out = lines[..at].join("\n");
    if at > 0 {
        out.push('\n');
    }
    out.push_str(&ours);
    if end < lines.len() {
        out.push('\n');
        out.push_str(&lines[end..].join("\n"));
        out.push('\n');
    }
    out
}

/// The program our entry starts now, if there is one.
fn current(c: &Client, home: &Path) -> Option<String> {
    if let How::OpenCode = c.how {
        let v: Value = serde_json::from_str(&read(&opencode_file(home)).ok()?).ok()?;
        let mcp = &v["mcp"];
        return [&mcp["servers"]["rustcut"], &mcp["rustcut"]]
            .into_iter()
            .find(|e| e.is_object())
            .map(|e| e["command"][0].as_str().unwrap_or("").to_string());
    }
    let text = read(&home.join(c.files[0])).ok()?;
    if let How::Toml = c.how {
        let mut lines = text.lines().skip_while(|l| !is_table(l));
        lines.next()?;
        return lines
            .take_while(|l| !l.trim_start().starts_with('['))
            .find_map(|l| {
                l.trim()
                    .strip_prefix("command")?
                    .trim_start()
                    .strip_prefix('=')
            })
            .map(|v| {
                let v = v.trim();
                serde_json::from_str(v).unwrap_or_else(|_| v.trim_matches('\'').to_string())
            });
    }
    let v: Value = serde_json::from_str(&text).ok()?;
    let e = &v["mcpServers"]["rustcut"];
    e.is_object()
        .then(|| e["command"].as_str().unwrap_or("").to_string())
}

/// Every program RustCut knows how to connect, and where it stands.
pub fn list(home: &Path, program: &str) -> Value {
    CLIENTS
        .iter()
        .map(|c| {
            let now = current(c, home);
            json!({
                "id": c.id,
                "name": c.name,
                "file": home.join(c.files[0]),
                "found": c.signs.iter().any(|s| home.join(s).exists()),
                "connected": now.as_deref() == Some(program),
                // Connected to a RustCut somewhere else: an older copy, say.
                "other": now.filter(|p| p != program),
            })
        })
        .collect()
}

/// Add RustCut to one program. Returns what to tell the person.
pub fn connect(c: &Client, home: &Path, program: &str) -> Result<String, String> {
    match c.how {
        How::Claude => ask_claude(program, current(c, home).is_some())?,
        How::Toml => {
            let f = home.join(c.files[0]);
            let old = read(&f)?;
            write(&f, &old, &with_toml(&old, program))?;
        }
        How::OpenCode => {
            let f = opencode_file(home);
            let old = read(&f)?;
            write(&f, &old, &with_opencode(&old, &f, program)?)?;
        }
        How::Json | How::Copilot => {
            let mut entry = json!({"command": program, "args": ["mcp"]});
            if let How::Copilot = c.how {
                entry["type"] = json!("local");
                entry["tools"] = json!(["*"]);
            }
            for (i, rel) in c.files.iter().enumerate() {
                let f = home.join(rel);
                if i > 0 && !f.exists() {
                    continue;
                }
                let old = read(&f)?;
                write(&f, &old, &with_json(&old, &f, entry.clone())?)?;
            }
        }
    }
    Ok(format!(
        "{} is connected. Restart it, or start a new chat, and ask it to edit with RustCut.",
        c.name
    ))
}

fn ask_claude(program: &str, again: bool) -> Result<(), String> {
    let run = |args: &[&str]| {
        // Installed with npm, the command on Windows is a .cmd file.
        ["claude", "claude.cmd"]
            .iter()
            .find_map(|exe| Command::new(exe).args(args).output().ok())
    };
    if again {
        run(&["mcp", "remove", "--scope", "user", "rustcut"]);
    }
    match run(&["mcp", "add", "--scope", "user", "rustcut", "--", program, "mcp"]) {
        Some(o) if o.status.success() => Ok(()),
        Some(o) => Err(format!(
            "Claude Code said: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        None => Err(format!(
            "The claude command was not found. In a terminal that has it, run: claude mcp add --scope user rustcut -- \"{program}\" mcp"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Apps\rustcut\rustcut.exe";

    fn json_of(p: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn every_file_based_client_connects_and_shows_it() {
        for c in CLIENTS.iter().filter(|c| !matches!(c.how, How::Claude)) {
            let t = tempfile::tempdir().unwrap();
            assert_eq!(current(c, t.path()), None);
            // Twice: connecting again changes nothing.
            for _ in 0..2 {
                connect(c, t.path(), EXE).unwrap();
                assert_eq!(current(c, t.path()).as_deref(), Some(EXE), "{}", c.id);
            }
            let l = list(t.path(), EXE);
            let row = l.as_array().unwrap().iter().find(|r| r["id"] == c.id);
            assert_eq!(row.unwrap()["connected"], true, "{}", c.id);
            assert_eq!(row.unwrap()["found"], true, "{}", c.id);
        }
    }

    #[test]
    fn other_servers_and_settings_are_kept_with_a_copy_of_the_original() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join(".kiro/settings/mcp.json");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let before = r#"{"theme":"dark","mcpServers":{"db":{"url":"http://x"},"rustcut":{"command":"old","env":{"A":"1"}}}}"#;
        std::fs::write(&f, before).unwrap();
        connect(find("kiro").unwrap(), t.path(), EXE).unwrap();
        let v = json_of(&f);
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["db"]["url"], "http://x");
        assert_eq!(v["mcpServers"]["rustcut"]["command"], EXE);
        assert_eq!(v["mcpServers"]["rustcut"]["env"]["A"], "1");
        let copy = t.path().join(".kiro/settings/mcp.json.before-rustcut");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), before);
    }

    #[test]
    fn opencode_works_in_both_of_its_layouts_and_names() {
        let c = find("opencode").unwrap();
        for (old, at) in [
            (r#"{"model":"m","mcp":{"db":{"type":"remote"}}}"#, "/mcp"),
            (
                r#"{"model":"m","mcp":{"servers":{"db":{"type":"remote"}}}}"#,
                "/mcp/servers",
            ),
        ] {
            let t = tempfile::tempdir().unwrap();
            let f = t.path().join(".config/opencode/opencode.jsonc");
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, old).unwrap();
            connect(c, t.path(), EXE).unwrap();
            assert_eq!(current(c, t.path()).as_deref(), Some(EXE));
            let v = json_of(&f);
            assert_eq!(v["model"], "m");
            let servers = v.pointer(at).unwrap();
            assert_eq!(servers["db"]["type"], "remote");
            assert_eq!(servers["rustcut"]["command"], json!([EXE, "mcp"]));
            assert!(!t.path().join(".config/opencode/opencode.json").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_a_link() {
        let t = tempfile::tempdir().unwrap();
        let new = t.path().join(".gemini/config/mcp_config.json");
        let old = t.path().join(".gemini/antigravity/mcp_config.json");
        for f in [&new, &old] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        }
        std::fs::write(&new, "{}").unwrap();
        std::os::unix::fs::symlink(&new, &old).unwrap();
        connect(find("antigravity").unwrap(), t.path(), EXE).unwrap();
        assert!(old.is_symlink());
        assert_eq!(json_of(&new)["mcpServers"]["rustcut"]["command"], EXE);
    }

    #[test]
    fn a_file_we_cannot_read_is_left_alone() {
        for text in ["{ // a comment\n}", "[1]", r#"{"mcpServers": 3}"#] {
            let t = tempfile::tempdir().unwrap();
            let f = t.path().join(".cursor/mcp.json");
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, text).unwrap();
            assert!(connect(find("cursor").unwrap(), t.path(), EXE).is_err());
            assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
        }
    }

    #[test]
    fn codex_keeps_its_comments_other_tables_and_our_env() {
        let old = "# mine\nmodel = \"x\"\n\n[mcp_servers.rustcut] # old\ncommand = 'c:\\old.exe'\nargs = []\n\n[mcp_servers.rustcut.env]\nA = \"1\"\n\n[tui]\nx = 1\n";
        let new = with_toml(old, EXE);
        assert!(new.starts_with("# mine\nmodel = \"x\"\n\n[mcp_servers.rustcut]\n"));
        assert_eq!(new.matches(TABLE).count(), 1);
        assert!(!new.contains("old.exe"));
        assert!(new.contains("[mcp_servers.rustcut.env]\nA = \"1\"\n\n[tui]\nx = 1\n"));
        assert!(new.contains(r#"command = "C:\\Apps\\rustcut\\rustcut.exe""#));
        assert_eq!(with_toml(&new, EXE), new);
        assert!(with_toml("a = 1", EXE).starts_with("a = 1\n\n[mcp_servers.rustcut]\n"));
    }

    #[test]
    fn an_older_place_is_updated_only_if_it_exists() {
        let t = tempfile::tempdir().unwrap();
        let old = t.path().join(".gemini/antigravity/mcp_config.json");
        let c = find("antigravity").unwrap();
        connect(c, t.path(), EXE).unwrap();
        assert!(!old.exists());
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "").unwrap();
        connect(c, t.path(), EXE).unwrap();
        assert_eq!(json_of(&old)["mcpServers"]["rustcut"]["command"], EXE);
    }
}
