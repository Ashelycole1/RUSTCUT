//! `project_batch`: many tool calls in one round trip, as one undo step.
//!
//! **Edits from someone else.** While a batch runs it is the only editor. An
//! edit from a person or another agent waits until the batch is over and then
//! applies on top of it, so it is never lost, never lands inside the batch's
//! undo step, and never makes a rollback ambiguous. Editing batches take
//! milliseconds. One that also imports, analyses or renders can take longer:
//! after [`crate::studio::BATCH_WAIT`] the waiting edit fails with a message
//! instead of hanging. Reading (the summary, frames) is never blocked and can
//! see a batch half done. Background results (a finished proxy) are not edits
//! and are kept even when the batch rolls back.

use crate::args::*;
use crate::studio::Studio;
use crate::tools::{find, unknown_tool, Out};
use serde_json::{json, Value};

const MAX_CALLS: usize = 1000;

/// Why a tool cannot run inside a batch, if it cannot.
fn refusal(tool: &str, atomic: bool) -> Option<&'static str> {
    match tool {
        "project_batch" => Some("batches do not nest; put the calls in this one"),
        "project_undo" | "project_redo" => {
            Some("a batch is one undo step; undo or redo outside it")
        }
        t if t.starts_with("ui_") => {
            Some("the editor screen answers outside batches; call it alone")
        }
        t if t.starts_with("export_") => Some("exports cannot be undone; call it after the batch"),
        "project_create" | "project_open" | "project_save_version" if atomic => {
            Some("it cannot be rolled back; call it before the batch, or pass atomic=false")
        }
        _ => None,
    }
}

struct Call<'a> {
    tool: &'static crate::Tool,
    args: &'a Value,
}

fn parse(v: &Value, atomic: bool) -> R<Vec<Call<'_>>> {
    static NONE: Value = Value::Null;
    let list = v
        .get("calls")
        .and_then(|c| c.as_array())
        .filter(|c| !c.is_empty())
        .ok_or("give 'calls': [{\"tool\": \"timeline_add_clip\", \"args\": {...}}, ...]")?;
    if list.len() > MAX_CALLS {
        return Err(format!(
            "{} calls; a batch takes at most {MAX_CALLS}",
            list.len()
        ));
    }
    // Every call is checked before the first one runs.
    list.iter()
        .enumerate()
        .map(|(i, c)| {
            let at = |e: String| format!("call {i}: {e}. Nothing was run.");
            let name = s(c, "tool")
                .or_else(|| s(c, "name"))
                .ok_or_else(|| at("missing 'tool'".into()))?;
            let tool = find(name).ok_or_else(|| at(unknown_tool(name)))?;
            if let Some(why) = refusal(name, atomic) {
                return Err(at(format!("{name} cannot be in a batch: {why}")));
            }
            let args = c
                .get("args")
                .or_else(|| c.get("arguments"))
                .unwrap_or(&NONE);
            if !(args.is_object() || args.is_null()) {
                return Err(at("'args' must be an object".into()));
            }
            Ok(Call { tool, args })
        })
        .collect()
}

/// Replace every string that is exactly a reference (`$2.clip_id`,
/// `$0.assets.1.id`) with that value from an earlier result. `$$` at the start
/// of a string is a literal `$`.
fn resolve(v: &Value, done: &[Option<Value>]) -> R<Value> {
    Ok(match v {
        Value::String(t) => match t.strip_prefix('$') {
            Some(rest) if rest.starts_with('$') => json!(rest),
            Some(rest) => match reference(rest) {
                Some((i, path)) => lookup(t, i, &path, done)?,
                None => v.clone(),
            },
            None => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve(x, done)).collect::<R<_>>()?),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| Ok((k.clone(), resolve(x, done)?)))
                .collect::<R<_>>()?,
        ),
        _ => v.clone(),
    })
}

/// `2.clip_id` or `0.assets[1].id` → call index and path; `None` for other text
/// ("5 dollars"), which stays as it is.
fn reference(t: &str) -> Option<(usize, Vec<String>)> {
    let t = t.replace('[', ".").replace(']', "");
    let mut parts = t.split('.');
    let i = parts.next()?.parse().ok()?;
    let path: Vec<String> = parts.map(String::from).collect();
    let word = |p: &String| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    };
    path.iter().all(word).then_some((i, path))
}

fn lookup(text: &str, i: usize, path: &[String], done: &[Option<Value>]) -> R<Value> {
    let hint = format!("For the literal text write \"${text}\"");
    let mut v = match done.get(i) {
        Some(Some(v)) => v,
        Some(None) => return Err(format!("'{text}': call {i} failed, so it has no result")),
        None => {
            return Err(format!(
                "'{text}' points at call {i}, which has not run yet (calls count from 0). {hint}"
            ))
        }
    };
    for p in path {
        let next = match v {
            Value::Array(a) => p.parse::<usize>().ok().and_then(|n| a.get(n)),
            _ => v.get(p),
        };
        v = next.ok_or_else(|| {
            let has = match v {
                Value::Object(o) => format!(
                    "it has: {}",
                    o.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
                Value::Array(a) => format!("it is a list of {}", a.len()),
                _ => "it is a single value".into(),
            };
            format!("'{text}': no '{p}' in the result of call {i} ({has}). {hint}")
        })?;
    }
    Ok(v.clone())
}

/// One line per call: the data when there is any, else the summary.
fn compact(tool: &str, o: &Out) -> Value {
    let empty = match &o.data {
        Value::Null => true,
        Value::Object(m) => m.is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    };
    if empty {
        json!({"tool": tool, "summary": o.summary})
    } else {
        json!({"tool": tool, "data": o.data})
    }
}

pub(crate) fn project_batch(st: &Studio, v: &Value) -> R<Out> {
    let atomic = b(v, "atomic").unwrap_or(true);
    let stop = b(v, "stop_on_error").unwrap_or(true);
    let calls = parse(v, atomic)?;
    let total = calls.len();
    let label = s(v, "label")
        .map(String::from)
        .unwrap_or_else(|| format!("{total} edits"));

    let batch = st.begin_batch(atomic, &label)?;
    let mut done: Vec<Option<Value>> = Vec::with_capacity(total);
    let mut results = Vec::with_capacity(total);
    let mut failed: Vec<String> = vec![];
    let mut image = None;
    for (i, c) in calls.iter().enumerate() {
        let r = match c.args {
            Value::Null => Ok(json!({})),
            a => resolve(a, &done),
        }
        .and_then(|args| (c.tool.run)(batch.studio(), &args));
        match r {
            Ok(o) => {
                results.push(compact(c.tool.name, &o));
                image = o.image.or(image);
                done.push(Some(o.data));
            }
            Err(e) => {
                failed.push(format!("call {i} ({}) failed: {e}", c.tool.name));
                results.push(json!({"tool": c.tool.name, "error": e}));
                done.push(None);
                if stop {
                    break;
                }
            }
        }
    }

    if atomic && !failed.is_empty() {
        let undone = done.iter().flatten().count();
        batch.rollback()?;
        return Err(format!(
            "{}. Nothing was changed: the {undone} other call(s) that ran were rolled back.",
            failed.join("; ")
        ));
    }
    batch.commit()?;
    let ok = done.iter().flatten().count();
    let summary = if failed.is_empty() {
        format!("{label}: {total} calls done (one undo step)")
    } else {
        format!(
            "{label}: {ok} of {total} calls done and kept (one undo step); {}{}",
            failed.join("; "),
            if done.len() < total {
                format!(". Calls {}..{} did not run", done.len(), total - 1)
            } else {
                String::new()
            }
        )
    };
    Ok(Out {
        summary,
        data: json!({"ok": failed.is_empty(), "results": results}),
        image,
    })
}

pub(crate) fn schema() -> Value {
    obj(vec![
        (
            "calls",
            arr(
                "calls in order; args may use results of earlier calls: \"$0.clip_id\", \"$2.assets.0.id\" (call number from 0, then the path in its data)",
                json!({"type": "object", "properties": {"tool": {"type": "string"}, "args": {"type": "object"}}, "required": ["tool"]}),
            ),
            true,
        ),
        ("label", st("name of the undo step"), false),
        (
            "atomic",
            boo("default true: if a call fails, nothing is changed. false keeps what worked and allows project_create/project_open"),
            false,
        ),
        (
            "stop_on_error",
            boo("default true. false runs the remaining calls and reports every failure"),
            false,
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_resolve_anywhere_and_other_dollars_stay() {
        let done = vec![
            Some(json!({"assets": [{"id": "a1"}, {"id": "a2"}], "n": 3})),
            None,
        ];
        let v = json!({"x": "$0.assets.1.id", "l": ["$0.assets[0].id", "$0.n"], "t": "$5 off", "u": "costs $0.n", "e": "$$0.n", "d": "$"});
        assert_eq!(
            resolve(&v, &done).unwrap(),
            json!({"x": "a2", "l": ["a1", 3], "t": "$5 off", "u": "costs $0.n", "e": "$0.n", "d": "$"})
        );
        for (bad, why) in [
            ("$0.asset", "it has: assets, n"),
            ("$0.assets.9", "list of 2"),
            ("$1.id", "failed"),
            ("$5.99", "$$5.99"),
        ] {
            let e = resolve(&json!(bad), &done).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }
}
