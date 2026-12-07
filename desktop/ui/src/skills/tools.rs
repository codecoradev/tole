//! The Connected tools tab: one card per server with its trust state.
//!
//! The trust word and its colour are the model's (`ToolTrust`, `trust_tone`):
//! only a trusted tool is green, one that changed or was never trusted is
//! amber and says so in words, and a removed one is quiet. The state is the
//! saved approval, not a live check, and the page says that too. Nothing here
//! trusts a tool.

use rune::{el, row, text, El};
use tole_desktop_model::strings::skills as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::tokens::Tone;
use tole_desktop_model::{trust_tone, CopyOffer, CopyPlace, SkillsPageState, ToolRow, ToolTrust};

use super::keys;
use super::parts::{caption, card, copy_for, line, list, mono, plain, small, title_row};
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The mark and the words of a trust state. The mark is filled for a tool
/// Tole can use or that changed, hollow for one it does not use; the words
/// carry the meaning (colour is never the only signal).
fn trust_cell(tool: &ToolRow) -> El {
    let ink = tokens::tone(trust_tone(tool.trust));
    let mark = el()
        .a11y_hidden()
        .size(size::DOT, size::DOT)
        .radius(size::DOT)
        .border(size::HAIRLINE, ink);
    let mark = if matches!(tool.trust, ToolTrust::Trusted | ToolTrust::Changed) {
        mark.fill(ink)
    } else {
        mark
    };
    row()
        .a11y_hidden()
        .items_center()
        .gap(size::GUTTER)
        .child(mark)
        .child(
            text(words::trust_label(tool.trust))
                .font(tokens::body())
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        )
}

fn tool_card<S: Host>(
    m: &Build,
    offers: &[CopyOffer],
    at: usize,
    tool: &ToolRow,
    probed: bool,
) -> El {
    let mut rows = vec![
        title_row(&tool.name, trust_cell(tool)),
        line(words::trust_line(tool.trust, probed)),
    ];
    if let Some(change) = &tool.change {
        rows.push(small(words::change_text(change), Tone::Attention));
    }
    rows.push(caption(words::tool_details(tool)));
    rows.push(mono(tool.state.clone()));
    rows.extend(copy_for::<S>(m, offers, CopyPlace::Tool(at)));
    card(
        keys::tool_card(at),
        matches!(tool.trust, ToolTrust::Changed | ToolTrust::NotTrusted),
        &tool.name,
        words::trust_label(tool.trust),
        rows,
    )
}

/// The column titles, over the cards. Decoration: each card has its own name
/// and trust for a reader.
fn columns() -> El {
    let [tool, trust] = words::TOOL_COLUMNS;
    let head = |words: &str| {
        text(words)
            .font(tokens::caption())
            .color(tokens::color(tokens::palette().text_faint))
            .a11y_hidden()
    };
    row()
        .key(keys::TOOLS_COLUMNS)
        .a11y_hidden()
        .w_full()
        .px(size::CARD_PADDING)
        .child(head(tool))
        .child(el().grow(1.0))
        .child(head(trust))
}

/// The servers, or the empty line when the model says the answer was complete
/// and there are none: a partial read never says "none".
pub fn cards<S: Host>(m: &Build, page: &SkillsPageState) -> El {
    let offers = m.skills.pane.copy_offers();
    let mut rows: Vec<El> = Vec::new();
    // Said first, above the cards: the state is the saved approval.
    if !page.tools_probed {
        rows.push(caption(words::TOOLS_LIVE_CHECK));
    }
    if page.no_connected_tools() {
        rows.push(plain(words::TOOLS_EMPTY));
    } else if !page.tools.is_empty() {
        rows.push(columns());
        rows.push(list(
            keys::TOOLS_LIST.to_owned(),
            words::TAB_TOOLS,
            page.tools
                .iter()
                .enumerate()
                .map(|(at, t)| tool_card::<S>(m, &offers, at, t, page.tools_probed))
                .collect(),
        ));
    }
    rune::col().w_full().gap(size::GUTTER).children(rows)
}
