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
/// The serialized card, at most: entries are dropped from the end of the
/// longer list (and `truncated` set) until it fits. With the 4 KiB summary
/// cap (8 KiB at worst once JSON-escaped) and the envelope fields, a card this
/// size can never push the body over `event::MAX_BODY`, so it never costs the
/// run's text its place in the event.
pub const MAX_CARD_BYTES: usize = 3 * 1024;
/// Each text field, in bytes after redaction; longer is cut and `truncated` set.
pub const MAX_TEXT_BYTES: usize = 200;
/// Shown for a claim or a summary that [`unseen`] finds nothing visible in.
pub const NO_VISIBLE_TEXT: &str = "(no visible text)";

/// The body of the one `verification` fence of `text`, if there is exactly one
/// and it ENDS the text: only whitespace may follow its closing line, so a
/// block quoted mid-draft (a web page, an issue body) is no card.
/// A fence is CommonMark's: 3+ backticks or tildes (at most 3 spaces of
/// indent), closed by a line of the same character, at least as long and
/// nothing else, so a block inside another fence (a quoted example) is text.
fn find_block(text: &str) -> Option<&str> {
    let (mut pos, mut found, mut count, mut after) = (0, None, 0, 0);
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
                    after = pos.min(text.len());
                }
                open = None;
            }
            _ => {}
        }
    }
    // An unclosed block of ours, a second one, or text after it: no card.
    let closed = !matches!(open, Some((_, _, true, _)));
    (count == 1 && closed && text[after..].trim().is_empty()).then_some(found?)
}

/// Control characters and every invisible or reordering one become spaces
/// (they can hide or reorder text): the C0/C1 controls, soft hyphen, Arabic
/// letter mark, Mongolian vowel separator, zero-width and bidi marks and
/// controls (U+200B..200F, 202A..202E, 2066..2069, 206A..206F), line and
/// paragraph separators, word joiner and invisible operators, BOM, variation
/// selectors and the Tag block (hidden-text smuggling).
fn flat(c: char) -> char {
    let hidden = matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        | '\u{FE00}'..='\u{FE0F}' | '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}');
    if c.is_control() || hidden {
        ' '
    } else {
        c
    }
}

/// Text made only of what [`flat`] turns into a space (and at least one such
/// character): there is something, but nothing a reader would see.
pub fn unseen(s: &str) -> bool {
    s.chars().any(|c| flat(c) != c) && s.chars().all(|c| flat(c).is_whitespace())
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
        // A claim with nothing visible costs its own text, not the whole card (#1520).
        let hidden = o.get("claim").and_then(Value::as_str).is_some_and(unseen);
        let claim = match text(o, "claim", redact, cut)? {
            Some(c) if !c.is_empty() => c,
            _ if hidden => NO_VISIBLE_TEXT.to_string(),
            _ => return None,
        };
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
    let (mut verified, mut dropped) = (verified, dropped);
    loop {
        let mut card = json!({ "verified": verified, "cut": dropped });
        for (key, n) in [("score", score), ("threshold", threshold)] {
            if let Some(n) = n {
                card[key] = json!(n);
            }
        }
        if cut {
            card["truncated"] = json!(true);
        }
        if card.to_string().len() <= MAX_CARD_BYTES || (verified.is_empty() && dropped.is_empty()) {
            return Some(card);
        }
        cut = true;
        if verified.len() >= dropped.len() {
            verified.pop();
        } else {
            dropped.pop();
        }
    }
}
