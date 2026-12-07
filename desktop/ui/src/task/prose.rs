//! An answer's Markdown as elements, from the model's own parser
//! (`tole_desktop_model::markdown`).
//!
//! Tole's answers are written by a model, so they are drawn from the small
//! subset the model understands and never from a general Markdown renderer: a
//! link reads "label (url)" and is plain text, an image, a table or raw HTML
//! stays as the text it is. Nothing here makes an element that can be pressed,
//! opens an address or fetches anything, so an answer cannot make the window go
//! anywhere. The text is already printable (the transcript cleaned it when it
//! entered).

use std::cell::RefCell;
use std::sync::Arc;

use rune::{col, el, row, text, El, Span as Run};
use tole_desktop_model::markdown::{Block, ListItem, Span};
use tole_desktop_model::markdown_cache::Cache;
use tole_desktop_model::strings::task as words;
use tole_desktop_model::tokens::{font, size, Rgb};

use crate::tokens;

thread_local! {
    /// The answers drawn lately, parsed: a repaint of the same text does not
    /// parse it again. The window draws on one thread.
    static PARSED: RefCell<Cache> = RefCell::new(Cache::default());
}

fn blocks_of(source: &str) -> Arc<Vec<Block>> {
    PARSED.with(|cache| cache.borrow_mut().blocks(source))
}

/// Body text with the line height of prose.
fn prose() -> rune::TextStyle {
    tokens::body().lh(font::BODY * font::LINE)
}

/// The spans of a line as one wrapping text in colour `base`.
fn line(spans: &[Span], base: Rgb) -> El {
    let p = tokens::palette();
    let mut all = String::new();
    let mut runs = Vec::new();
    for span in spans {
        let start = all.len();
        all.push_str(&span.text);
        let mut run = Run::new(start, all.len());
        let mut styled = false;
        if span.style.bold {
            run = run.bold();
            styled = true;
        }
        if span.style.italic {
            run = run.italic();
            styled = true;
        }
        if span.style.code {
            run = run
                .mono()
                .color(tokens::color(p.text_primary))
                .bg(tokens::color(p.raised), 2.0);
            styled = true;
        }
        if styled && start < all.len() {
            runs.push(run);
        }
    }
    text(all)
        .font(prose())
        .color(tokens::color(base))
        .wrap()
        .min_w(0.0)
        .selectable(true)
        .spans(runs)
}

fn item(item: &ListItem) -> El {
    let p = tokens::palette();
    let marker = item
        .number
        .map_or_else(|| words::BULLET.to_owned(), words::list_number);
    row()
        .w_full()
        .pl(size::INDENT * f32::from(item.depth))
        .child(
            el().w(size::MARKER_WIDTH).child(
                text(marker)
                    .font(prose())
                    .color(tokens::color(p.text_muted))
                    .a11y_hidden(),
            ),
        )
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(line(&item.spans, p.text_primary)),
        )
}

fn block(block: &Block) -> El {
    let p = tokens::palette();
    match block {
        Block::Paragraph(spans) => line(spans, p.text_primary),
        Block::Heading { level, spans } => {
            let all: String = spans.iter().map(|s| s.text.as_str()).collect();
            let px = if *level > 2 {
                font::BODY
            } else {
                font::HEADING
            };
            text(all)
                .role("heading")
                .level(u32::from(*level).min(6))
                .font(rune::TextStyle::new(px, tokens::MEDIUM).lh(px * font::LINE))
                .color(tokens::color(p.text_primary))
                .wrap()
                .min_w(0.0)
        }
        Block::List(items) => col()
            .w_full()
            .gap(size::ROW_GAP)
            .children(items.iter().map(item)),
        Block::Code(code) => col()
            .w_full()
            .px(size::BUBBLE_PAD_X)
            .py(size::BUBBLE_PAD_Y)
            .radius(size::RADIUS)
            .fill(tokens::color(p.raised))
            .child(
                text(code.clone())
                    .font(tokens::small().mono())
                    .color(tokens::color(p.text_primary))
                    .wrap()
                    .min_w(0.0)
                    .selectable(true),
            ),
        Block::Quote(spans) => row()
            .w_full()
            .child(
                el().w(size::HAIRLINE * 2.0)
                    .fill(tokens::color(p.line))
                    .a11y_hidden(),
            )
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .pl(size::INDENT)
                    .child(line(spans, p.text_muted)),
            ),
        Block::Rule => el()
            .w_full()
            .h(size::HAIRLINE)
            .fill(tokens::color(p.line))
            .a11y_hidden(),
    }
}

/// The answer, block by block; the last line says when it was cut.
pub fn answer(source: &str, cut: bool) -> El {
    let p = tokens::palette();
    col()
        .w_full()
        .gap(size::GUTTER)
        .children(blocks_of(source).iter().map(block))
        .children(cut.then(|| {
            text(words::ANSWER_CUT)
                .font(tokens::small())
                .color(tokens::color(p.text_faint))
                .wrap()
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_answer_is_parsed_once() {
        let source = "one **two** [x](https://example.invalid)";
        let first = blocks_of(source);
        let again = blocks_of(source);
        assert!(Arc::ptr_eq(&first, &again));
    }
}
