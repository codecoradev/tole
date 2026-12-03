//! The status line at the foot of the page: where tole is connected and how
//! far, in words (the rail's ring is the same fact as a colour, and colour is
//! never the only signal), and the usage when the model has one.

use rune::{el, row, text, El};
use tole_desktop_model::tokens::size;

use crate::model::ShellModel;
use crate::{keys, tokens};

/// The words of the line: the indicator as the model words it, then the usage
/// when its share is known.
pub fn words(m: &ShellModel) -> Vec<String> {
    let indicator = m.state.connection_indicator();
    let mut out = vec![format!("{}, {}", indicator.target, indicator.status)];
    out.extend(m.usage.as_ref().and_then(|u| u.context_text()));
    out
}

/// The line: a dot in the status colour and the words, usage at the right.
pub fn line(m: &ShellModel) -> El {
    let p = tokens::palette();
    let indicator = m.state.connection_indicator();
    let words = words(m);
    let mut line = row()
        .key(keys::STATUS_LINE)
        .role("contentinfo")
        .label(words.join(", "))
        .w_full()
        .h(tokens::status_line_height())
        .px(size::PADDING)
        .gap(size::GUTTER)
        .items_center()
        .border_sides([size::HAIRLINE, 0.0, 0.0, 0.0], tokens::color(p.line))
        .child(
            el().a11y_hidden()
                .size(size::DOT, size::DOT)
                .radius(size::DOT)
                .fill(tokens::tone(indicator.tone)),
        )
        .child(
            text(words[0].clone())
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(el().grow(1.0));
    if let Some(usage) = words.get(1) {
        line = line.child(
            text(usage.clone())
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .nowrap()
                .a11y_hidden(),
        );
    }
    line
}
