//! A receipt as display text (#1519): the verdict, the page's words, the URL,
//! one line each, so a page cannot write a line of its own.

use crate::sanitize::sanitize_one_line;
use serde_json::Value;

/// Characters shown of the passage, the reason and the URL. A cut adds `…`, and
/// each line then stays within the 200 columns the TUI keeps of a row (it cuts
/// without a mark). A `none`, whose reason can be long, has 21 before it.
const PART_CHARS: usize = 175;

/// `verify_quote`'s output as at most three lines; `None` for anything else.
pub(super) fn lines(out: &Value) -> Option<String> {
    let mut text = match out["supported"].as_str()? {
        "full" => "full: the page says this".to_string(),
        "partial" => {
            let percent = out["similarity"].as_u64().unwrap_or(0) / 10;
            format!("partial: the page says something close ({percent}% alike)")
        }
        "none" => "none: not confirmed".to_string(),
        _ => return None,
    };
    if let Some(r) = out["reason"].as_str() {
        text += &format!("; {}", one_line(r));
    }
    if let Some(q) = out["matched_quote"].as_str() {
        text += &format!("\n\u{201c}{}\u{201d}", one_line(q));
    }
    if let Some(u) = out["url"].as_str() {
        text += &format!("\n{}", one_line(u));
    }
    Some(text)
}

/// `s` on one line, control and invisible characters made visible, cut to
/// [`PART_CHARS`].
fn one_line(s: &str) -> String {
    let words = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = sanitize_one_line(&words);
    let mut out: String = clean.chars().take(PART_CHARS).collect();
    if clean.chars().count() > PART_CHARS {
        out.push('…');
    }
    out
}
