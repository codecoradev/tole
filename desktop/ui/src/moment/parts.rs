//! The pieces a moment is made of: the mark, the lines, the checklist and the
//! next step. Words come from the model's view (cleaned and cut by the model);
//! colours and lengths are the model's tokens. Where an element carries its
//! words as its label, the drawn text is hidden from the accessibility tree so
//! a reader hears each thing once.

use rune::{col, el, icon, row, text, Align, El, TextStyle};
use tole_desktop_model::tokens::{font, size, Tone};
use tole_desktop_model::{Glyph, MomentView, Next, OwnerAction, Step};

use super::{keys, marks};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The tile with a moment's mark: a rounded square, the mark in the colour of
/// the tone. Decoration for the tree (the title and the state say it).
pub fn mark(glyph: Glyph, tone: Tone, side: f32) -> El {
    let p = tokens::palette();
    let ink = tokens::tone(tone);
    el().a11y_hidden()
        .size(side, side)
        .radius(size::RADIUS)
        .fill(tokens::color(p.raised))
        .border(size::HAIRLINE, ink)
        .center()
        .child(
            icon(marks::glyph(glyph), size::ICON)
                .color(ink)
                .a11y_hidden(),
        )
}

/// The title of a page: the model's page title size.
pub fn page_title() -> TextStyle {
    TextStyle::new(font::TITLE, tokens::MEDIUM)
}

/// The title in `style`. Its words are the region's label, so the drawn text
/// is hidden from the tree.
pub fn title(view: &MomentView, centred: bool, style: TextStyle) -> El {
    let p = tokens::palette();
    let t = text(view.title.clone())
        .key(keys::TITLE)
        .font(style)
        .color(tokens::color(p.text_primary))
        .wrap_anywhere()
        .a11y_hidden();
    if centred {
        t.w_full().align(Align::Center)
    } else {
        t
    }
}

/// The model's lines, in order. The first is part of the region's label (see
/// `MomentView::label`), so it is hidden from the tree; the others are read.
pub fn lines(view: &MomentView, centred: bool) -> Vec<El> {
    let p = tokens::palette();
    view.lines
        .iter()
        .filter(|line| !line.is_empty())
        .enumerate()
        .map(|(at, line)| {
            let t = text(line.clone())
                .font(tokens::body())
                .color(tokens::color(p.text_muted))
                .wrap_anywhere();
            let t = if at == 0 { t.a11y_hidden() } else { t };
            if centred {
                t.w_full().align(Align::Center)
            } else {
                t.min_w(0.0)
            }
        })
        .collect()
}

/// The checklist of setup steps: a list, a row per step with its mark, its
/// name, its state in words and its note.
pub fn steps(view: &MomentView) -> Option<El> {
    if view.steps.is_empty() {
        return None;
    }
    let p = tokens::palette();
    Some(
        col()
            .key(keys::STEPS)
            .role("list")
            .label(tole_desktop_model::strings::moments::STEPS_LABEL)
            .w_full()
            .radius(size::RADIUS)
            .border(size::HAIRLINE, tokens::color(p.line))
            .fill(tokens::color(p.panel))
            .children(view.steps.iter().enumerate().map(|(at, s)| step(at, s))),
    )
}

/// One step. The row's label is the model's words for a reader
/// (`Step::label`: the name, the state word, the note); what is drawn is the
/// same words in three places, so it is hidden from the tree.
fn step(at: usize, step: &Step) -> El {
    let p = tokens::palette();
    let tone = marks::step_tone(step.state);
    let ink = tokens::tone(tone);
    let state = tole_desktop_model::strings::moments::step_state_label(step.state);
    row()
        .key(keys::step(at))
        .role("listitem")
        .label(step.label())
        .w_full()
        .gap(size::GUTTER)
        .items_start()
        .px(size::CARD_PADDING)
        .py(size::CARD_PADDING)
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(
            icon(marks::step(step.state), size::ICON)
                .color(ink)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(size::ROW_GAP)
                .child(
                    text(step.name)
                        .font(tokens::body_medium())
                        .color(tokens::color(p.text_primary))
                        .wrap_anywhere()
                        .a11y_hidden(),
                )
                .child(
                    text(step.note.clone())
                        .font(tokens::small())
                        .color(tokens::color(p.text_muted))
                        .wrap_anywhere()
                        .a11y_hidden(),
                ),
        )
        .child(
            text(state)
                .font(tokens::caption())
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        )
}

/// The one next step: a button, words, or nothing. A button is drawn only
/// where `press` says there is one (the build's `moment_press`: an app to press
/// it on); a press is the same one the notice's button was (`press_owner_action`).
pub fn next<S: Host>(
    m: &Build,
    view: &MomentView,
    press: Option<(OwnerAction, &'static str)>,
    centred: bool,
) -> Option<El> {
    let p = tokens::palette();
    match (&view.next, press) {
        (Next::Press { .. }, Some((action, label))) => Some(button::<S>(m, action, label)),
        (Next::Words(words), _) => {
            let t = text(words.clone())
                .key(keys::WORDS)
                .font(tokens::body_medium())
                .color(tokens::color(p.text_primary))
                .wrap_anywhere();
            Some(if centred {
                t.w_full().align(Align::Center)
            } else {
                t
            })
        }
        _ => None,
    }
}

/// The button: the model's label, a Tab stop at its place in the build's order.
fn button<S: Host>(m: &Build, action: OwnerAction, label: &'static str) -> El {
    let p = tokens::palette();
    el().key(keys::ACTION)
        .role("button")
        .label(label)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Moment))
        .h(size::ROW_HEIGHT)
        .min_w(size::BUTTON_MIN_WIDTH)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center()
        .fill(tokens::color(p.accent))
        .hover_fill(tokens::color(p.accent))
        .on_press(move |s: &mut S| s.shell_mut().press_owner_action(action))
        .child(
            text(label)
                .font(tokens::body_medium())
                .color(tokens::color(p.background))
                .nowrap()
                .a11y_hidden(),
        )
}
