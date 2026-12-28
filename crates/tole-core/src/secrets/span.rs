//! Redacting one passage of a text by what the whole text shows (#1519). A
//! secret shape may need words outside the passage to be recognised
//! (`API_KEY=` before it), so the text is redacted as a whole and the passage
//! is cut out of the result. What is returned is therefore always a slice of a
//! redacted text, whatever the page holds: a wrong guess about positions can
//! show a different slice, never a hidden value.

use super::SecretSet;
use std::borrow::Cow;
use std::ops::Range;

/// Returned when the passage cannot be placed in the redacted text.
const UNPLACED: &str = "[REDACTED:passage]";
const MASK: &str = "[REDACTED:";

impl SecretSet {
    /// The part of the redacted text that stands for `text[passage]`. A mask
    /// that covers any byte of the passage is returned whole, with the masks
    /// that stand directly next to it. `passage` must lie on character
    /// boundaries of `text`.
    ///
    /// Some shapes want their name and value on one line (`Bearer <value>`),
    /// so the result is redacted once more with its line breaks as spaces: a
    /// value in the next line or block is masked too, and line breaks come
    /// back as spaces.
    pub(crate) fn redact_passage(&self, text: &str, passage: Range<usize>) -> String {
        let place = |text: String, passage: Range<usize>| {
            // not the memo: it would keep a copy of the page
            let shown = match self.redact_uncached(&text) {
                Cow::Borrowed(_) => return Some((text, passage)),
                Cow::Owned(s) => s,
            };
            let at = place(&text, &shown, &self.inner.markers_longest_first, &passage)?;
            Some((shown, at))
        };
        let lines = place(text.to_string(), passage);
        let one = lines.and_then(|(t, at)| place(t.replace(['\n', '\r'], " "), at));
        one.map_or_else(|| UNPLACED.to_string(), |(t, at)| t[at].to_string())
    }
}

/// The byte range of the first mask in `s`: `[REDACTED:<kind>]` (a kind is
/// lower case letters and `-`, so an unclosed `[REDACTED:` of the page is not
/// one) or one of `known`, the set's own `«NAME»` markers.
fn next_mask(s: &str, known: &[String]) -> Option<Range<usize>> {
    s.char_indices().find_map(|(i, c)| {
        let here = &s[i..];
        let len = match c {
            '[' => here
                .strip_prefix(MASK)
                .map(|kind| kind.trim_start_matches(|c: char| c.is_ascii_lowercase() || c == '-'))
                .filter(|rest| rest.starts_with(']'))
                .map(|rest| here.len() - rest.len() + 1),
            '«' => (known.iter().find(|m| here.starts_with(m.as_str()))).map(String::len),
            _ => None,
        };
        len.map(|n| i..i + n)
    })
}

/// Where `text[passage]` is in `shown`. `shown` is `text` with some stretches
/// replaced by masks, so its pieces between the masks occur in `text` in the
/// same order; each is taken at its first possible place. `None` when they do
/// not line up.
fn place(
    text: &str,
    shown: &str,
    known: &[String],
    passage: &Range<usize>,
) -> Option<Range<usize>> {
    let (mut at, mut out) = (0, 0); // read so far of `text` and of `shown`
    let (mut from, mut to) = (None, None);
    // `t` of the text is `s` of the shown text; a kept piece maps byte by byte
    let mut step = |t: Range<usize>, s: Range<usize>, kept: bool| {
        if t.start < passage.end && t.end > passage.start {
            let (skip, drop) = if kept {
                (
                    passage.start.saturating_sub(t.start),
                    t.end.saturating_sub(passage.end),
                )
            } else {
                (0, 0)
            };
            from.get_or_insert(s.start + skip);
            to = Some(s.end - drop);
        }
    };
    let mut mask: Option<Range<usize>> = None; // the mask before the piece
    loop {
        let next = next_mask(&shown[out..], known).map(|r| out + r.start..out + r.end);
        let piece = &shown[out..next.as_ref().map_or(shown.len(), |r| r.start)];
        if let (Some(m), Some(n), true) = (&mut mask, &next, piece.is_empty()) {
            // nothing tells where one ends in `text`: they stand together
            m.end = n.end;
            out = n.end;
            continue;
        }
        let start = match (&mask, &next) {
            (None, _) => text.starts_with(piece).then_some(0)?,
            (Some(_), None) => (text.len().checked_sub(piece.len()))
                .filter(|&i| i >= at && text.as_bytes().ends_with(piece.as_bytes()))?,
            (Some(_), Some(_)) => at + text[at..].find(piece)?,
        };
        if let Some(m) = mask.take() {
            step(at..start, m, false);
        }
        at = start + piece.len();
        step(start..at, out..out + piece.len(), true);
        match next {
            Some(m) => {
                out = m.end;
                mask = Some(m);
            }
            None => break,
        }
    }
    Some(from?..to?)
}

#[cfg(test)]
#[path = "../../tests/unit/secrets_span_tests.rs"]
mod tests;
