//! Percent-decoding of the ids a request names (a path segment or a query value).
//!
//! `tole-client` percent-encodes every path segment and query value it sends
//! (`weekly report` is `weekly%20report`), so the server decodes the ones it reads
//! as an id or a name. One place does it, strictly:
//!
//! - It runs AFTER routing. `route` still splits the RAW path on `/` and `?` and
//!   matches the raw static parts, so a decoded `/`, `?` or `&` is data of one
//!   value and can never add a segment, start a query or reach another route.
//! - A value with no `%` in it is returned as it came, byte for byte: what needed
//!   no encoding behaves as before.
//! - A `%` must be followed by two hex digits and the decoded bytes must be valid
//!   UTF-8 (no lossy replacement): anything else is a `400`, never a panic.
//! - A value that decodes to a `/`, a NUL or a control character names nothing
//!   (no id holds one), so it is not decoded: the route looks up the raw text,
//!   which no id equals and which answers its usual "no such" (`404`, or the
//!   route's own `400` for an id of the wrong shape), as it did before decoding.
//! - One pass only: `%252F` is the three characters `%2F`, never decoded again.
//! - `+` is a plus, in a path and in a query: the client sends a plus as `%2B`
//!   and a space as `%20`, so a form-style `+` is not read as a space.
//!
//! The decoded value then meets the same checks the route always applied (a
//! session id is `[A-Za-z0-9_-]`, 1..=64; a discussion id its own rule; a job is
//! looked up by exact id), so an encoded form of a valid id decodes to that id and
//! nothing else becomes valid.

use std::borrow::Cow;

use serde_json::{json, Value};

/// Why a value was refused.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum DecodeError {
    /// A `%` not followed by two hex digits.
    BadEscape,
    /// The decoded bytes are not UTF-8.
    NotUtf8,
    /// The decoded text holds a `/`, a NUL or a control character.
    Forbidden,
}

impl DecodeError {
    fn message(&self) -> &'static str {
        match self {
            DecodeError::BadEscape => "malformed percent-escape in the request target",
            DecodeError::NotUtf8 => "percent-decoded value is not valid UTF-8",
            DecodeError::Forbidden => {
                "percent-decoded value holds a '/', a NUL or a control character"
            }
        }
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode one path segment or query value. See the module doc for the rules.
/// [`DecodeError::Forbidden`] is for the caller to turn into "names nothing".
pub(super) fn decode(raw: &str) -> Result<Cow<'_, str>, DecodeError> {
    if !raw.contains('%') {
        return Ok(Cow::Borrowed(raw));
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied().and_then(hex);
            let lo = bytes.get(i + 2).copied().and_then(hex);
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(DecodeError::BadEscape);
            };
            out.push(hi << 4 | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(out).map_err(|_| DecodeError::NotUtf8)?;
    if text.chars().any(|c| c == '/' || c.is_control()) {
        return Err(DecodeError::Forbidden);
    }
    Ok(Cow::Owned(text))
}

/// The `400` answer of a refused value.
fn refusal(e: &DecodeError) -> (u16, Value) {
    (400, json!({"error": e.message()}))
}

/// [`decode`] for a route: the id, or the `400` to answer. A value that decodes
/// to a `/`, a NUL or a control character is returned as its raw text (see the
/// module doc), never as the decoded one.
pub(super) fn id(raw: &str) -> Result<Cow<'_, str>, (u16, Value)> {
    match decode(raw) {
        Err(DecodeError::Forbidden) => Ok(Cow::Borrowed(raw)),
        other => other.map_err(|e| refusal(&e)),
    }
}

/// The raw value of the first `key=` of a query string (`a=1&b=2`).
pub(super) fn raw_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// The decoded value of the first `key=` of a query string: `Ok(None)` when it
/// is absent, the `400` to answer when its value is refused.
pub(super) fn param<'a>(query: &'a str, key: &str) -> Result<Option<Cow<'a, str>>, (u16, Value)> {
    raw_param(query, key).map(id).transpose()
}

/// The id of a route shaped `{prefix}{id}{suffix}`, or `None` when the path is
/// not of that shape. The id may be empty (`/discussions//resume`) and the
/// caller refuses it. A path that is only the suffix after the collection
/// (`/discussions/resume`) starts with the prefix and ends with the suffix at
/// once, and slicing it by the two lengths made a reversed range and a panic,
/// so the prefix is stripped first and the suffix from what is left.
pub(super) fn id_between<'a>(path: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    path.strip_prefix(prefix)?.strip_suffix(suffix)
}

/// Runs `f` with the percent-decoded id of a route matched by [`id_between`]
/// (the match is on the raw path, the id is decoded after it: see `pct`), or
/// answers the `400` of a value that does not decode.
pub(super) fn with_id(
    raw: Option<&str>,
    f: impl FnOnce(&str) -> (u16, serde_json::Value),
) -> (u16, serde_json::Value) {
    match id(raw.unwrap_or_default()) {
        Ok(id) => f(&id),
        Err(refused) => refused,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/serve_pct_tests.rs"]
mod tests;
