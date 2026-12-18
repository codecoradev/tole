//! The optional self-check card of an agent cron run (#990). A run may end its
//! final message with one fenced block whose info string is `verification`:
//! JSON with `verified` (claims and their sources), `cut` (claims dropped and
//! why), `score` and `threshold`. [`extract`] reads it into a small, bounded,
//! sanitized object that rides along as `data.verification` of the
//! `cron_run_finished` event and as `TOLE_CRON_VERIFICATION` of a `command:`
//! delivery, so a gateway can render the draft and the card together.
//!
//! The block is model-written DATA. It is never an error and never an
//! instruction: anything that is not exactly the documented shape is no card
//! (the run's text is delivered unchanged either way), unknown keys are
//! ignored, and nothing read here widens a destination, a target or a tool.

use serde_json::{json, Map, Value};

/// The block body, at most; a larger one is no card.
pub const MAX_BLOCK_BYTES: usize = 8 * 1024;
/// Entries kept per list; more are dropped and `truncated` is set.
pub const MAX_ITEMS: usize = 10;
/// Each text field, in bytes after redaction; longer is cut and `truncated` set.
pub const MAX_TEXT_BYTES: usize = 200;

/// The body of the one `verification` fence of `text`, if there is exactly one.
/// A fence is CommonMark's: 3+ backticks or tildes (at most 3 spaces of
/// indent), closed by a line of the same character, at least as long and
/// nothing else, so a block inside another fence (a quoted example) is text.
fn find_block(text: &str) -> Option<&str> {
    let (mut pos, mut found, mut count) = (0, None, 0);
    // (fence char, length, is ours, body start)
    let mut open: Option<(u8, usize, bool, usize)> = None;
    for raw in text.split('\n') {
        let start = pos;
        pos += raw.len() + 1;
        let line = raw.trim_end_matches('\r');
        let t = line.trim_start_matches(' ');
        let run = |c: u8| t.bytes().take_while(|&b| b == c).count();
        let fence = match t.bytes().next() {
            Some(c @ (b'`' | b'~')) if line.len() - t.len() <= 3 && run(c) >= 3 => {
                Some((c, run(c)))
            }
            _ => None,
        };
        match (open, fence) {
            (None, Some((c, n))) => {
                let info = t[n..].trim();
                // A backtick fence's info string has no backtick (else it is inline code).
                if c == b'~' || !info.contains('`') {
                    open = Some((c, n, info == "verification", pos));
                }
            }
            (Some((c, n, ours, body)), Some((c2, n2)))
                if c2 == c && n2 >= n && t[n2..].trim().is_empty() =>
            {
                if ours {
                    count += 1;
                    found = Some(&text[body..start]);
                }
                open = None;
            }
            _ => {}
        }
    }
    // An unclosed block of ours, or a second one, is ambiguous: no card.
    (count == 1 && !matches!(open, Some((_, _, true, _)))).then_some(found?)
}

/// Format and control characters become spaces (they can hide or reorder text).
fn flat(c: char) -> char {
    let format = matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
    if c.is_control() || format {
        ' '
    } else {
        c
    }
}

/// `s` redacted (after JSON unescaping, so an escaped secret is still caught),
/// flattened and cut to [`MAX_TEXT_BYTES`] at a character boundary.
fn clean(s: &str, redact: &dyn Fn(&str) -> String, cut: &mut bool) -> String {
    let text: String = redact(s).chars().map(flat).collect();
    let text = text.trim();
    let mut end = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    *cut |= end < text.len();
    text[..end].to_string()
}

/// A text field of `o`: absent or `null` is `Some(None)`, a string is its
/// cleaned text, anything else is `None` (an invalid block).
fn text(
    o: &Map<String, Value>,
    key: &str,
    redact: &dyn Fn(&str) -> String,
    cut: &mut bool,
) -> Option<Option<String>> {
    match o.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(clean(s, redact, cut))),
        Some(_) => None,
    }
}

/// One list: `claim` (required) and the optional `extra` text of each entry.
fn list(
    v: Option<&Value>,
    extra: &str,
    redact: &dyn Fn(&str) -> String,
    cut: &mut bool,
) -> Option<Vec<Value>> {
    let items = match v {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Array(a)) => a,
        Some(_) => return None,
    };
    *cut |= items.len() > MAX_ITEMS;
    let mut out = Vec::new();
    for item in items.iter().take(MAX_ITEMS) {
        let o = item.as_object()?;
        let claim = text(o, "claim", redact, cut)?.filter(|c| !c.is_empty())?;
        let mut entry = json!({ "claim": claim });
        if let Some(x) = text(o, extra, redact, cut)?.filter(|x| !x.is_empty()) {
            entry[extra] = json!(x);
        }
        out.push(entry);
    }
    Some(out)
}

/// A number field: absent or `null` is `Some(None)`, a number is itself,
/// anything else is `None` (an invalid block).
fn number(v: Option<&Value>) -> Option<Option<f64>> {
    match v {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(n)) => n.as_f64().filter(|f| f.is_finite()).map(Some),
        Some(_) => None,
    }
}

/// The card of `output`, or `None` when it has none or an invalid one:
/// `{"verified": [{"claim", "source"?}], "cut": [{"claim", "reason"?}],
/// "score"?, "threshold"?, "truncated"?}`. `redact` is applied to every text.
pub fn extract(output: &str, redact: &dyn Fn(&str) -> String) -> Option<Value> {
    let body = find_block(output).filter(|b| b.len() <= MAX_BLOCK_BYTES)?;
    let parsed: Value = serde_json::from_str(body.trim()).ok()?;
    let o = parsed.as_object()?;
    let mut cut = false;
    let verified = list(o.get("verified"), "source", redact, &mut cut)?;
    let dropped = list(o.get("cut"), "reason", redact, &mut cut)?;
    let (score, threshold) = (number(o.get("score"))?, number(o.get("threshold"))?);
    if verified.is_empty() && dropped.is_empty() && score.is_none() && threshold.is_none() {
        return None;
    }
    let mut card = json!({ "verified": verified, "cut": dropped });
    for (key, n) in [("score", score), ("threshold", threshold)] {
        if let Some(n) = n {
            card[key] = json!(n);
        }
    }
    if cut {
        card["truncated"] = json!(true);
    }
    Some(card)
}
