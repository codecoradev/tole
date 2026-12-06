//! Bounding what a server sends before it is copied into the model's mirror
//! types: a bound on the size of the copy, never a second cleaning.

/// Longest text field kept. Far above what the model draws.
pub(super) const TEXT_MAX: usize = 4_096;
/// Longest report text kept; the model keeps 4,000 of it.
pub(super) const REPORT_MAX: usize = 8_192;

/// The first `max` characters of `s`, and an ellipsis when it was longer. A cut
/// value never reads as a known word: nothing the model compares against ends
/// in an ellipsis.
pub(super) fn bounded(s: &str, max: usize) -> String {
    if s.len() <= max || s.chars().nth(max).is_none() {
        return s.to_owned();
    }
    let mut kept: String = s.chars().take(max).collect();
    kept.push('\u{2026}');
    kept
}
