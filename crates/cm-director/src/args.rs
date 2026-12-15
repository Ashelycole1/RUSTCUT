//! Small helpers for reading tool arguments with actionable errors and for
//! writing compact JSON Schemas.

use cm_core::Rational;
use serde_json::{json, Map, Value};

pub type R<T> = Result<T, String>;

pub fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(|x| x.as_str())
}
pub fn req_s<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    s(v, k).ok_or_else(|| format!("missing required string '{k}'"))
}
pub fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| {
        x.as_f64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    })
}
pub fn b(v: &Value, k: &str) -> Option<bool> {
    v.get(k).and_then(|x| x.as_bool())
}
pub fn t(v: &Value, k: &str) -> R<Option<Rational>> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => serde_json::from_value::<Rational>(x.clone())
            .map(Some)
            .map_err(|e| format!("'{k}': {e}")),
    }
}
pub fn req_t(v: &Value, k: &str) -> R<Rational> {
    t(v, k)?.ok_or_else(|| format!("missing required time '{k}' (seconds, e.g. 1.5)"))
}
pub fn strs(v: &Value, k: &str) -> Vec<String> {
    match v.get(k) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => vec![],
    }
}

/// A property for [`obj`]: (name, schema, required).
pub type P = (&'static str, Value, bool);

pub fn obj(props: Vec<P>) -> Value {
    let mut m = Map::new();
    let mut req = vec![];
    for (k, v, r) in props {
        if r {
            req.push(json!(k));
        }
        m.insert(k.into(), v);
    }
    json!({"type": "object", "properties": m, "required": req, "additionalProperties": true})
}

pub fn st(d: &str) -> Value {
    json!({"type": "string", "description": d})
}
pub fn num(d: &str) -> Value {
    json!({"type": "number", "description": d})
}
pub fn time(d: &str) -> Value {
    json!({"type": ["number", "string"], "description": format!("{d} (seconds, e.g. 2.5, or exact fraction \"1001/30000\")")})
}
pub fn boo(d: &str) -> Value {
    json!({"type": "boolean", "description": d})
}
pub fn en(d: &str, vals: &[&str]) -> Value {
    json!({"type": "string", "enum": vals, "description": d})
}
pub fn arr(d: &str, items: Value) -> Value {
    json!({"type": "array", "items": items, "description": d})
}
pub fn any(d: &str) -> Value {
    json!({"description": d})
}
