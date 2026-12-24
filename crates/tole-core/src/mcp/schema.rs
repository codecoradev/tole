//! The input schema a server declared for a tool, made fit for a request
//! (#1553). It is server-controlled text: bounded in size and depth, its
//! strings cleaned, and dropped (the caller then sends the generic object)
//! when it is not a self-contained object schema. It only describes the
//! arguments; nothing reads it for the risk tier or the approval text.

use super::sanitize_one_line;
use serde_json::{json, Map, Value};

/// Largest schema sent, in serialized bytes.
pub const MAX_SCHEMA_BYTES: usize = 8 * 1024;
/// Deepest nesting sent.
pub const MAX_SCHEMA_DEPTH: usize = 16;
/// Longest single description or title, in characters; longer ones are cut.
const MAX_PROSE_CHARS: usize = 400;
/// Keywords that hold definitions a `$ref` points at from the schema's root.
const DEFS: [&str; 2] = ["$defs", "definitions"];

/// The tool's `parameters` with `declared` under `arguments`, the shape the
/// call is made in, or `None` when `declared` is oversized or malformed.
pub fn wire_parameters(declared: &Value) -> Option<Value> {
    let mut args = match clean(declared, "", 0)? {
        Value::Object(m) => m,
        _ => return None,
    };
    args.remove("$schema");
    let kind = args.entry("type").or_insert_with(|| json!("object"));
    if kind != "object" || args.get("properties").is_some_and(|p| !p.is_object()) {
        return None;
    }
    let mut out = Map::new();
    // `#/$defs/X` is resolved from the root of the whole schema, which is now
    // one level up: the definitions move there and the references hold.
    for key in DEFS {
        if let Some(defs) = args.remove(key) {
            if !defs.is_object() {
                return None;
            }
            out.insert(key.into(), defs);
        }
    }
    out.insert("type".into(), json!("object"));
    out.insert("properties".into(), json!({ "arguments": args }));
    out.insert("required".into(), json!(["arguments"]));
    let out = Value::Object(out);
    (refs_resolve(&out, &out) && out.to_string().len() <= MAX_SCHEMA_BYTES).then_some(out)
}

/// Whether every `$ref` in `v` names something in `root`: a provider may
/// refuse a request over a dangling one.
fn refs_resolve(v: &Value, root: &Value) -> bool {
    match v {
        Value::Array(items) => items.iter().all(|i| refs_resolve(i, root)),
        Value::Object(m) => m.iter().all(|(k, v)| match v {
            Value::String(s) if k == "$ref" => s
                .strip_prefix('#')
                .is_some_and(|p| root.pointer(p).is_some()),
            v => refs_resolve(v, root),
        }),
        _ => true,
    }
}

/// Whether cleaning would leave `v` as it is: plain strings, not too deep.
fn is_plain(v: &Value, depth: usize) -> bool {
    depth <= MAX_SCHEMA_DEPTH
        && match v {
            Value::String(s) => sanitize_one_line(s) == *s,
            Value::Array(items) => items.iter().all(|i| is_plain(i, depth + 1)),
            Value::Object(m) => m
                .iter()
                .all(|(k, v)| sanitize_one_line(k) == *k && is_plain(v, depth + 1)),
            _ => true,
        }
}

/// `v` with its strings cleaned; `key` is the keyword it stands under.
fn clean(v: &Value, key: &str, depth: usize) -> Option<Value> {
    if depth > MAX_SCHEMA_DEPTH {
        return None;
    }
    Some(match v {
        Value::String(s) => Value::String(clean_str(s, key)?),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|i| clean(i, key, depth + 1))
                .collect::<Option<_>>()?,
        ),
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                // A changed name would make the model send the wrong one.
                if sanitize_one_line(k) != *k {
                    return None;
                }
                // A sample value is sent as it is or not at all, never altered.
                // Under these keywords `k` is a name, not the keyword.
                let names = ["properties", "patternProperties", DEFS[0], DEFS[1]].contains(&key);
                if !names && matches!(k.as_str(), "default" | "examples") {
                    if is_plain(v, depth + 1) {
                        out.insert(k.clone(), v.clone());
                    }
                    continue;
                }
                out.insert(k.clone(), clean(v, k, depth + 1)?);
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

fn clean_str(s: &str, key: &str) -> Option<String> {
    match key {
        "description" | "title" | "$comment" => {
            let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut chars = line.chars();
            let mut cut: String = chars.by_ref().take(MAX_PROSE_CHARS).collect();
            if chars.next().is_some() {
                cut.push('…');
            }
            Some(sanitize_one_line(&cut))
        }
        "$ref" => {
            let local = DEFS.iter().any(|d| s.starts_with(&format!("#/{d}/")));
            (local && sanitize_one_line(s) == s).then(|| s.to_string())
        }
        // These change what a `$ref` resolves against.
        "$id" | "$dynamicRef" | "$recursiveRef" => None,
        // A name or value the server compares (`required`, `enum`, ...).
        _ => (sanitize_one_line(s) == s).then(|| s.to_string()),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/mcp_schema_tests.rs"]
mod tests;
