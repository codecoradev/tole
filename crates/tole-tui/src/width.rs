//! Text measured in terminal cells, not chars (#1540).
//!
//! A wide char (CJK, most emoji) takes two cells. Counting chars let ratatui
//! cut the tail of a row it was told would fit, so part of an approval prompt
//! was never drawn. Everything that wraps, clips or tails text for the screen
//! goes through here.
//!
//! The width of a char is its `unicode-width` width, with one conservative
//! exception: U+FE0F (emoji presentation) counts as one cell, because it can
//! widen the char before it to two cells. Over-counting only wraps a row
//! early; under-counting would let the terminal cut it. Zero-width chars
//! (combining marks) stay with the char before them: a row never ends
//! between the two.

use unicode_width::UnicodeWidthChar;

/// Cells one char takes on screen.
pub(crate) fn cell_width(c: char) -> usize {
    if c == '\u{FE0F}' {
        return 1;
    }
    c.width().unwrap_or(0)
}

/// Cells a string takes on screen.
pub(crate) fn str_width(s: &str) -> usize {
    s.chars().map(cell_width).sum()
}

/// Hard-wrap `s` into rows of at most `width` cells. A char that does not fit
/// on the row moves to the next one whole, never split. Only a char wider
/// than `width` itself (a wide char at width 1) makes a row wider than
/// `width`; [`rows_fit`] tells the caller. Empty text is one empty row.
pub(crate) fn rows(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    let (mut row, mut used) = (String::new(), 0);
    for c in s.chars() {
        let w = cell_width(c);
        if used + w > width && !row.is_empty() {
            out.push(std::mem::take(&mut row));
            used = 0;
        }
        row.push(c);
        used += w;
    }
    if !row.is_empty() || out.is_empty() {
        out.push(row);
    }
    out
}

/// Whether every row is at most `width` cells wide.
pub(crate) fn rows_fit(rows: &[String], width: usize) -> bool {
    rows.iter().all(|r| str_width(r) <= width)
}

/// `s` cut to at most `max` cells, the cut marked with a trailing `…` (which
/// takes one of the `max` cells).
pub(crate) fn clip(s: &str, max: usize) -> String {
    if str_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = cell_width(c);
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    if max > 0 {
        out.push('…');
    }
    out
}

/// The end of `s` that fits in `width` cells: the live line shows the newest
/// part of the stream.
pub(crate) fn tail(s: &str, width: usize) -> String {
    let mut used = 0;
    let mut start = s.len();
    for (i, c) in s.char_indices().rev() {
        let w = cell_width(c);
        if used + w > width {
            break;
        }
        used += w;
        start = i;
    }
    s[start..].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_chars_count_two_cells() {
        assert_eq!(str_width("ab"), 2);
        assert_eq!(str_width("日本"), 4);
        assert_eq!(str_width("🙂"), 2);
        assert_eq!(str_width("e\u{301}"), 1, "a combining mark takes no cell");
        assert_eq!(str_width("❤\u{FE0F}"), 2, "VS16 is counted conservatively");
    }

    #[test]
    fn rows_never_exceed_the_width_nor_split_a_char() {
        let r = rows("a日日日", 4);
        assert_eq!(r, vec!["a日", "日日"]);
        assert!(rows_fit(&r, 4));
        assert_eq!(rows("日日", 3), vec!["日", "日"]);
        assert_eq!(rows("", 5), vec![String::new()]);
        assert_eq!(rows("abc", 0), vec!["a", "b", "c"]);
        // A combining mark stays on the row of its base char.
        assert_eq!(rows("abe\u{301}c", 3), vec!["abe\u{301}", "c"]);
        // Nothing is lost.
        let s = "echo 日日日 ; rm -rf ~ ; echo done";
        assert_eq!(rows(s, 7).concat(), s);
    }

    #[test]
    fn a_char_wider_than_the_row_is_reported() {
        let r = rows("日", 1);
        assert_eq!(r, vec!["日"]);
        assert!(!rows_fit(&r, 1));
    }

    #[test]
    fn clip_fits_the_cells_including_the_mark() {
        assert_eq!(clip("abc", 3), "abc");
        assert_eq!(clip("abcd", 3), "ab…");
        assert_eq!(clip("日日日", 4), "日…");
        assert_eq!(clip("日日日", 5), "日日…");
        assert!(str_width(&clip("日日日日日日", 7)) <= 7);
        assert_eq!(clip("abc", 0), "");
    }

    #[test]
    fn tail_keeps_the_end_within_the_cells() {
        assert_eq!(tail("abcdef", 3), "def");
        assert_eq!(tail("日日日", 5), "日日");
        assert_eq!(tail("ab", 5), "ab");
    }
}
