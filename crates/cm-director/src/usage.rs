//! Who has been working in the studio, and how much: one row for each
//! connected agent, and one for the built-in Director. Kept while RustCut runs.
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

pub const DIRECTOR: &str = "Director";
const MOST: usize = 24;

#[derive(Clone, Debug, Default)]
struct Row {
    name: String,
    calls: u64,
    failed: u64,
    seconds: f64,
    tokens_in: u64,
    tokens_out: u64,
    last_tool: String,
    /// Unix time, in milliseconds.
    first: i64,
    last: i64,
}

#[derive(Default)]
pub struct Usage(Mutex<Vec<Row>>);

/// What people call the program behind an MCP client name. A name we don't
/// know is shown as it is, cut to something that fits a label.
pub fn agent_name(raw: &str) -> String {
    const KNOWN: &[(&str, &str)] = &[
        ("claude-code", "Claude Code"),
        ("claude-ai", "Claude Desktop"),
        ("claude desktop", "Claude Desktop"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
        ("gemini", "Gemini CLI"),
        ("kiro", "Kiro"),
        ("cursor", "Cursor"),
        ("opencode", "OpenCode"),
        ("windsurf", "Windsurf"),
        ("copilot", "GitHub Copilot"),
        ("visual studio code", "VS Code"),
        ("vscode", "VS Code"),
    ];
    let low = raw.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(k, _)| low.contains(k)) {
        return name.to_string();
    }
    let clean: String = raw
        .chars()
        .map(|c| match c {
            c if c.is_alphanumeric() || " .-+".contains(c) => c,
            _ => ' ',
        })
        .take(32)
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The row an actor belongs to. A person's own edits are nobody's usage.
fn row_name(actor: &str) -> Option<&str> {
    match actor {
        "agent" => Some(DIRECTOR),
        "mcp" => Some("Connected agent"),
        _ => actor.strip_prefix("mcp:").filter(|n| !n.is_empty()),
    }
}

impl Usage {
    fn with(&self, actor: &str, f: impl FnOnce(&mut Row)) {
        let Some(name) = row_name(actor) else { return };
        let now = chrono::Utc::now().timestamp_millis();
        let mut rows = self.0.lock().unwrap();
        let i = match rows.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                if rows.len() >= MOST {
                    let oldest = (0..rows.len()).min_by_key(|&i| rows[i].last).unwrap();
                    rows.remove(oldest);
                }
                rows.push(Row {
                    name: name.into(),
                    first: now,
                    ..Row::default()
                });
                rows.len() - 1
            }
        };
        rows[i].last = now;
        f(&mut rows[i]);
    }

    /// An agent said hello, before doing anything.
    pub fn joined(&self, actor: &str) {
        self.with(actor, |_| {});
    }

    pub fn call(&self, actor: &str, tool: &str, ok: bool, took: Duration) {
        self.with(actor, |r| {
            r.calls += 1;
            r.failed += u64::from(!ok);
            r.seconds += took.as_secs_f64();
            r.last_tool = tool.into();
        });
    }

    /// Add what a model's answer cost. Text read from the cache counts as read.
    pub fn tokens(&self, actor: &str, usage: &Value) {
        let n = |k: &str| usage[k].as_u64().unwrap_or(0);
        self.with(actor, |r| {
            r.tokens_in +=
                n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
            r.tokens_out += n("output_tokens");
        });
    }

    /// Most recent first.
    pub fn list(&self) -> Value {
        let mut rows = self.0.lock().unwrap().clone();
        rows.sort_by_key(|r| std::cmp::Reverse(r.last));
        rows.iter()
            .map(|r| {
                json!({"name": r.name, "calls": r.calls, "failed": r.failed,
                    "seconds": (r.seconds * 10.0).round() / 10.0,
                    "tokens_in": r.tokens_in, "tokens_out": r.tokens_out,
                    "last_tool": r.last_tool, "first": r.first, "last": r.last})
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_names_read_like_the_program() {
        for (raw, want) in [
            ("claude-code", "Claude Code"),
            ("codex-mcp-client", "Codex"),
            ("gemini-cli-mcp-client", "Gemini CLI"),
            ("Kiro", "Kiro"),
            ("my_agent<b>", "my agent b"),
            ("", ""),
        ] {
            assert_eq!(agent_name(raw), want);
        }
        assert!(agent_name(&"x".repeat(500)).len() <= 32);
    }

    #[test]
    fn counts_agents_apart_and_never_the_person() {
        let u = Usage::default();
        u.call("user", "timeline_split", true, Duration::ZERO);
        assert_eq!(u.list(), json!([]));
        u.joined("mcp:Codex");
        u.call("mcp:Codex", "timeline_split", true, Duration::from_secs(1));
        u.call("mcp:Codex", "fx_apply", false, Duration::from_secs(1));
        u.tokens(
            "agent",
            &json!({"input_tokens": 5, "cache_read_input_tokens": 10, "output_tokens": 2}),
        );
        let l = u.list();
        let row = |n: &str| {
            l.as_array()
                .unwrap()
                .iter()
                .find(|r| r["name"] == n)
                .unwrap()
                .clone()
        };
        assert_eq!(row("Codex")["calls"], 2);
        assert_eq!(row("Codex")["failed"], 1);
        assert_eq!(row("Codex")["seconds"], 2.0);
        assert_eq!(row(DIRECTOR)["tokens_in"], 15);
        assert_eq!(row(DIRECTOR)["tokens_out"], 2);
    }

    #[test]
    fn the_list_stays_short() {
        let u = Usage::default();
        for i in 0..100 {
            u.joined(&format!("mcp:agent {i}"));
        }
        assert_eq!(u.list().as_array().unwrap().len(), MOST);
    }
}
