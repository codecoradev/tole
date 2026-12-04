//! The preview of a card: the diff of a file, or the command to run.

use rune::{col, el, row, text, El, ScrollSpec};
use tole_desktop_model::approvals::{strings, LineKind, Preview, PreviewLine, Shape};
use tole_desktop_model::tokens::{size, tint};

use super::keys;
use crate::tokens;

/// The lines of `preview`: a file's diff with line numbers and green and red
/// lines, or text as it is, in the monospace font. A cut marker of the server
/// is drawn as "9 more lines", never as content. Every line is already safe
/// to draw (the model's `bound`), and a line with no space to break at wraps
/// anywhere.
pub fn block(preview: &Preview) -> El {
    let p = tokens::palette();
    let mut number = 0;
    let rows: Vec<El> = preview
        .lines
        .iter()
        .map(|line| {
            if !line.kind.is_cut() {
                number += 1;
            }
            line_row(line, preview.shape, number)
        })
        .collect();
    col()
        .key(keys::PREVIEW)
        .role("group")
        .w_full()
        .max_h(size::PREVIEW_MAX_HEIGHT)
        .scroll(ScrollSpec::default())
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel))
        .children(rows)
}

fn line_row(line: &PreviewLine, shape: Shape, number: usize) -> El {
    let p = tokens::palette();
    let (mark, fill, ink) = match line.kind {
        LineKind::Added => (Some("+"), Some(tint::ADDED), p.text_primary),
        LineKind::Removed => (Some("-"), Some(tint::REMOVED), p.text_primary),
        LineKind::Plain => (None, None, p.text_primary),
        LineKind::CutAdded | LineKind::CutRemoved | LineKind::Cut => (None, None, p.text_faint),
    };
    let cut = line.kind.is_cut();
    let words = match cut {
        true => strings::more_lines(line.omitted),
        false => line.text.clone(),
    };
    let style = tokens::small().mono();
    let mut line_el = row().w_full().gap(size::GUTTER).px(size::GUTTER);
    if shape == Shape::Diff {
        // The line number is decoration for a reader; the + or - is not (it
        // says which side of the change the line is on), and a cut marker
        // has neither.
        let number = match cut {
            true => el().w(size::LINE_NUMBER_WIDTH),
            false => text(number.to_string())
                .font(style)
                .color(tokens::color(p.text_faint))
                .w(size::LINE_NUMBER_WIDTH)
                .nowrap()
                .a11y_hidden(),
        };
        let mark = match mark {
            Some(mark) => text(mark)
                .font(style)
                .color(tokens::color(ink))
                .w(size::GUTTER)
                .nowrap(),
            None => el().w(size::GUTTER),
        };
        line_el = line_el.child(number).child(mark);
    }
    line_el = line_el.child(
        text(words)
            .font(style)
            .color(tokens::color(ink))
            .wrap_anywhere()
            .grow(1.0)
            .min_w(0.0),
    );
    match fill {
        Some(fill) => line_el.fill(tokens::color(fill)),
        None => line_el,
    }
}
