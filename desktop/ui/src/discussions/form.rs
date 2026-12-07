//! The new-discussion form (board S15, right side): the question, what a good
//! answer needs, who takes part, the limits, and then the cost check and the
//! one button that starts. The estimate and the start are in `estimate`.
//!
//! The rules are the model's (`DiscussionsPage`, `NewForm`): which helpers
//! can be chosen, that "Let Tole choose" is a choice only with a proposal to
//! confirm, what a request needs. The owner's words stay in the boxes as
//! typed; the page's form takes them on every change.

use rune::{auto_grow, col, edit_access, row, text_input, El};
use tole_desktop_model::discussions::{
    DiscussionStop, HelperMode, HelpersState, BUDGET_CHOICES, MAX_QUESTION_CHARS, ROUND_CHOICES,
};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::Load;

use super::parts::{caption, choice, heading, label, status_line, words as wrapped, Choice};
use super::{estimate, keys};
use crate::approvals::parts::note;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The form, on the right of the page.
pub fn form<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    col()
        .key(keys::FORM)
        .role("form")
        .label(words::FORM_TITLE)
        .w_full()
        .max_w(size::PAGE_MAX_WIDTH)
        .padding(size::PADDING)
        .gap(size::PADDING)
        .child(heading(words::FORM_TITLE, 2))
        .child(wrapped(words::FORM_SUBTITLE, tokens::body(), p.text_muted))
        .child(question::<S>(m))
        .child(criteria::<S>(m))
        .child(who::<S>(m))
        .child(limits::<S>(m))
        .child(estimate::block::<S>(m))
}

/// A box the owner types in: it grows with its text.
fn field<S: Host>(
    m: &Build,
    stop: DiscussionStop,
    key: &'static str,
    name: &'static str,
    placeholder: &'static str,
    edit: fn(&mut S) -> &mut rune::TextEdit,
    changed: fn(&mut S),
) -> El {
    let p = tokens::palette();
    let state = match stop {
        DiscussionStop::Question => &m.discussions.question,
        _ => &m.discussions.criteria,
    };
    let scroll = match stop {
        DiscussionStop::Question => keys::QUESTION_SCROLL,
        _ => keys::CRITERIA_SCROLL,
    };
    let input = text_input(state, tokens::body())
        .key(key)
        .label(name)
        .placeholder(placeholder, tokens::color(p.text_faint))
        .color(tokens::color(p.text_primary))
        .tab_index(m.tab_index(&Stop::Discussion(stop)))
        .on_edit(edit_access(edit))
        .on_input_change(move |s: &mut S, _| changed(s))
        .w_full();
    col()
        .w_full()
        .px(size::BUBBLE_PAD_X)
        .py(size::GUTTER)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel))
        .child(auto_grow(input, 3, 8).key(scroll))
}

fn question<S: Host>(m: &Build) -> El {
    let count = words::question_count(m.discussions.page.form.question_chars(), MAX_QUESTION_CHARS);
    col()
        .w_full()
        .gap(size::GUTTER)
        .child(label(words::QUESTION_LABEL))
        .child(field::<S>(
            m,
            DiscussionStop::Question,
            keys::QUESTION,
            words::QUESTION_LABEL,
            words::QUESTION_PLACEHOLDER,
            |s| &mut s.shell_mut().discussions.question,
            |s| s.shell_mut().discussions_question_changed(),
        ))
        .child(caption(count).key(keys::QUESTION_COUNT))
}

fn criteria<S: Host>(m: &Build) -> El {
    col()
        .w_full()
        .gap(size::GUTTER)
        .child(label(words::CRITERIA_LABEL))
        .child(caption(words::CRITERIA_HINT))
        .child(field::<S>(
            m,
            DiscussionStop::Criteria,
            keys::CRITERIA,
            words::CRITERIA_LABEL,
            words::CRITERIA_PLACEHOLDER,
            |s| &mut s.shell_mut().discussions.criteria,
            |s| s.shell_mut().discussions_criteria_changed(),
        ))
}

/// Who takes part: the two ways to choose, then the helpers to pick from.
fn who<S: Host>(m: &Build) -> El {
    let page = &m.discussions.page;
    let mode = |at: usize, mode: HelperMode, enabled: bool| {
        let detail = if enabled || mode == HelperMode::Owner {
            words::mode_body(mode)
        } else {
            words::MODE_TOLE_UNAVAILABLE
        };
        choice::<S>(
            Choice {
                key: keys::mode(at),
                role: "radio",
                name: words::mode_title(mode).to_owned(),
                detail: Some(detail),
                on: page.form.mode == mode,
                index: m.tab_index(&Stop::Discussion(DiscussionStop::Mode(mode))),
                enabled,
            },
            move |s: &mut S| s.shell_mut().discussions_mode(mode),
        )
        .grow(1.0)
    };
    let mut part = col()
        .w_full()
        .gap(size::GUTTER)
        .child(label(words::WHO_LABEL))
        .child(
            row()
                .key(keys::MODES)
                .role("radiogroup")
                .label(words::WHO_LABEL)
                .w_full()
                .gap(size::GUTTER)
                .child(mode(0, HelperMode::Owner, true))
                .child(mode(1, HelperMode::Tole, page.form.proposal.is_some())),
        );
    match (&page.form.mode, &page.form.proposal) {
        (HelperMode::Tole, Some(names)) => {
            part = part.child(caption(words::proposal_line(names)));
        }
        _ => part = part.child(helpers::<S>(m)),
    }
    part
}

/// The helpers the owner can pick, or what stands where they would be.
fn helpers<S: Host>(m: &Build) -> El {
    let state: &HelpersState = &m.discussions.page.view.helpers;
    let form = &m.discussions.page.form;
    if state.helpers.is_empty() {
        return match &state.load {
            Load::Idle | Load::Loading => {
                status_line(keys::HELPERS_STATUS, words::HELPERS_READING, None)
            }
            Load::Failed(why) => {
                status_line(keys::HELPERS_STATUS, words::HELPERS_FAILED, Some(why))
            }
            Load::Ready => status_line(keys::HELPERS_STATUS, words::HELPERS_NONE, None),
        };
    }
    let chips = state.helpers.iter().enumerate().map(|(at, h)| {
        let name = h.name.clone();
        choice::<S>(
            Choice {
                key: keys::helper(at),
                role: "checkbox",
                name: words::helper_label(h),
                detail: None,
                on: form.chosen.contains(&h.name),
                index: m.tab_index(&Stop::Discussion(DiscussionStop::Helper(h.name.clone()))),
                enabled: true,
            },
            move |s: &mut S| s.shell_mut().discussions_helper(&name),
        )
    });
    let mut part = col().w_full().gap(size::GUTTER).child(
        row()
            .key(keys::HELPERS)
            .role("group")
            .label(words::WHO_LABEL)
            .w_full()
            .flex_wrap()
            .gap(size::GUTTER)
            .children(chips),
    );
    if matches!(state.load, Load::Failed(_)) {
        part = part.child(note(words::HELPERS_OUT_OF_DATE));
    }
    if state.left_out > 0 {
        part = part.child(caption(words::helpers_not_shown(state.left_out)));
    }
    part
}

/// The rounds and the token limit: one choice of each.
fn limits<S: Host>(m: &Build) -> El {
    let form = &m.discussions.page.form;
    let set = |key: &'static str, title: &'static str, chips: Vec<El>| {
        col().w_full().gap(size::GUTTER).child(label(title)).child(
            row()
                .key(key)
                .role("radiogroup")
                .label(title)
                .w_full()
                .flex_wrap()
                .gap(size::GUTTER)
                .children(chips),
        )
    };
    let rounds = ROUND_CHOICES
        .iter()
        .enumerate()
        .map(|(at, n)| {
            let n = *n;
            choice::<S>(
                Choice {
                    key: keys::rounds(at),
                    role: "radio",
                    name: words::rounds_label(n),
                    detail: None,
                    on: form.rounds == n,
                    index: m.tab_index(&Stop::Discussion(DiscussionStop::Rounds(n))),
                    enabled: true,
                },
                move |s: &mut S| s.shell_mut().discussions_rounds(n),
            )
        })
        .collect();
    let budgets = BUDGET_CHOICES
        .iter()
        .enumerate()
        .map(|(at, n)| {
            let n = *n;
            choice::<S>(
                Choice {
                    key: keys::budget(at),
                    role: "radio",
                    name: words::budget_label(n),
                    detail: None,
                    on: form.budget == n,
                    index: m.tab_index(&Stop::Discussion(DiscussionStop::Budget(n))),
                    enabled: true,
                },
                move |s: &mut S| s.shell_mut().discussions_budget(n),
            )
        })
        .collect();
    col()
        .w_full()
        .gap(size::PADDING)
        .child(set(keys::ROUNDS, words::ROUNDS_LABEL, rounds))
        .child(set(keys::BUDGETS, words::BUDGET_LABEL, budgets))
        .child(caption(words::BUDGET_HINT))
}
