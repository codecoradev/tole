//! One round of a report: its number, how it ended, what it cost, what the
//! note-taker made of it and the parts of its digest.

use rune::{col, row, El};
use tole_desktop_model::discussions::{Gate, Round, Summary};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::{size, Tone};

use super::keys;
use super::parts::{caption, label, words as wrapped};
use crate::approvals::parts::pill;
use crate::tokens;

/// The round at `at` of the report.
pub fn round(at: usize, r: &Round) -> El {
    let p = tokens::palette();
    let mut head = row()
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(label(&words::round_title(r.number)).grow(1.0));
    if let Some(gate) = r.gate {
        let word = words::round_gate(gate);
        if !word.is_empty() {
            let tone = match gate {
                Gate::Report => Tone::Good,
                Gate::Escalate(_) => Tone::Attention,
                _ => Tone::Neutral,
            };
            head = head.child(pill(word, p.tone(tone), p.raised));
        }
    }
    let mut card = col()
        .key(keys::round(at))
        .role("listitem")
        .w_full()
        .gap(size::GUTTER)
        .padding(size::PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .child(head.child(caption(words::round_meta(r)).nowrap()))
        .child(wrapped(
            words::round_summary_line(&r.summary, &r.speakers),
            tokens::body(),
            p.text_secondary,
        ));
    if let Summary::Digest(d) = &r.summary {
        for (title, lines) in words::digest_sections(d) {
            let mut part = col().w_full().gap(size::ROW_GAP).child(caption(title));
            for line in lines {
                part = part.child(wrapped(line, tokens::small(), p.text_primary));
            }
            card = card.child(part);
        }
    }
    card
}
