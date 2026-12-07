//! The report of one discussion (board S14, "Get opinions"): where it stands
//! and the buttons that act on it, the question, what the helpers found, the
//! owner's list checked, the rounds, and at the side who took part and the
//! limits that were set.
//!
//! What stands where the report would be (reading, could not read) and
//! whether what is drawn may be out of date are the model's
//! (`DiscussionsPage::report_body`, `report_out_of_date`). Every word from the
//! serve (the question, a digest line, the outcome) has been cleaned and cut
//! by the model; Stop and Resume are controls only while the model says the
//! discussion allows them, and each sends once.

use rune::{col, row, text, El};
use tole_desktop_model::discussions::{DiscussionStop, Report, ReportBody};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::Load;

use super::keys;
use super::parts::{caption, heading, label, status_line, words as wrapped};
use super::round::round;
use crate::approvals::parts::{button, note, pill, Look};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// The right of the page while a discussion is picked.
pub fn report<S: Host>(m: &Build) -> El {
    let page = &m.discussions.page;
    let stand = |words_of: &'static str, why: Option<&str>| {
        col()
            .w_full()
            .padding(size::PADDING)
            .child(status_line(keys::REPORT_STATUS, words_of, why))
    };
    match (page.report_body(), page.open_report()) {
        (ReportBody::Show, Some(r)) => full::<S>(m, r),
        (ReportBody::Failed, _) => {
            let why = match &page.view.report.load {
                Load::Failed(why) => Some(why.as_str()),
                _ => None,
            };
            stand(words::REPORT_FAILED, why)
        }
        _ => stand(words::REPORT_READING, None),
    }
}

fn full<S: Host>(m: &Build, r: &Report) -> El {
    let p = tokens::palette();
    let page = &m.discussions.page;
    let index = |stop| m.tab_index(&Stop::Discussion(stop));
    let mut head = row().w_full().gap(size::GUTTER).items_center().child(
        text(words::report_status(r))
            .key(keys::REPORT_STATUS)
            .role("status")
            .font(tokens::body_medium())
            .color(tokens::color(p.text_primary))
            .grow(1.0)
            .min_w(0.0)
            .wrap(),
    );
    if page.can_stop() {
        head = head.child(button::<S>(
            keys::STOP.to_owned(),
            words::STOP_BUTTON,
            Look::Plain,
            index(DiscussionStop::Stop),
            |s: &mut S| s.shell_mut().discussions_stop(),
        ));
    }
    if page.can_resume() {
        head = head.child(button::<S>(
            keys::RESUME.to_owned(),
            words::RESUME_BUTTON,
            Look::Accent,
            index(DiscussionStop::Resume),
            |s: &mut S| s.shell_mut().discussions_resume(),
        ));
    }
    let mut out = col()
        .key(keys::REPORT)
        .role("region")
        .label(words::REPORT_LABEL)
        .w_full()
        .max_w(size::PAGE_MAX_WIDTH)
        .padding(size::PADDING)
        .gap(size::PADDING)
        .child(head);
    if let Some(line) =
        words::action_note(&page.view.action, r.id.as_str(), page.report_note(&r.id))
    {
        out = out.child(
            text(line)
                .key(keys::ACTION_NOTE)
                .role("status")
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .wrap()
                .min_w(0.0),
        );
    }
    if page.report_out_of_date() {
        out = out.child(note(words::REPORT_OUT_OF_DATE).key(keys::REPORT_NOTE));
    }
    out.child(question(r))
        .children(found(r))
        .children(criteria(r))
        .child(rounds(r))
        .child(side(r))
}

fn question(r: &Report) -> El {
    col()
        .w_full()
        .gap(size::GUTTER)
        .child(label(words::QUESTION_TITLE))
        .child(
            wrapped(
                r.question.clone(),
                tokens::body(),
                tokens::palette().text_secondary,
            )
            .key(keys::QUESTION_TEXT),
        )
}

/// What the note-taker wrote when the discussion ended, or that nothing is
/// written yet (said only as far as the standing says it).
fn found(r: &Report) -> Option<El> {
    let p = tokens::palette();
    let Some(o) = &r.outcome else {
        return words::no_report_line(r).map(caption);
    };
    let mut card = col()
        .key(keys::FOUND)
        .role("region")
        .label(words::FOUND_TITLE)
        .w_full()
        .gap(size::GUTTER)
        .padding(size::PADDING)
        .radius(size::RADIUS)
        .border(size::HAIRLINE, tokens::color(p.line))
        .fill(tokens::color(p.panel))
        .child(heading(words::FOUND_TITLE, 3))
        .child(caption(words::FOUND_NOTE));
    if !o.why.is_empty() {
        card = card.child(wrapped(o.why.clone(), tokens::small(), p.text_muted));
    }
    if !o.text.is_empty() {
        card = card.child(wrapped(o.text.clone(), tokens::body(), p.text_primary));
    }
    if o.text_cut {
        card = card.child(caption(words::REPORT_CUT));
    }
    Some(card)
}

/// The owner's list, with how the latest round that checked it judged each.
fn criteria(r: &Report) -> Option<El> {
    if r.criteria.is_empty() {
        return None;
    }
    let p = tokens::palette();
    let checked = r.list_checked();
    let items = r
        .criteria_status()
        .into_iter()
        .enumerate()
        .map(|(at, (c, check))| {
            let mut item = col()
                .key(keys::criterion(at))
                .role("listitem")
                .w_full()
                .gap(size::ROW_GAP);
            let mut line = row().w_full().gap(size::GUTTER).items_start();
            if let Some(check) = check {
                let tone = if check.met {
                    Tone::Good
                } else {
                    Tone::Attention
                };
                line = line.child(pill(words::check_tag(check.met), p.tone(tone), p.raised));
            }
            item = item
                .child(line.child(wrapped(c.to_owned(), tokens::body(), p.text_primary).grow(1.0)));
            match check {
                Some(check) if !check.evidence.is_empty() => {
                    item.child(caption(check.evidence.clone()))
                }
                _ => item,
            }
        });
    Some(
        col()
            .w_full()
            .gap(size::GUTTER)
            .child(heading(
                if checked {
                    words::CHECKED_TITLE
                } else {
                    words::CRITERIA_TITLE
                },
                3,
            ))
            .child(
                col()
                    .key(keys::CHECKED)
                    .role("list")
                    .label(if checked {
                        words::CHECKED_TITLE
                    } else {
                        words::CRITERIA_TITLE
                    })
                    .w_full()
                    .gap(size::GUTTER)
                    .children(items),
            ),
    )
}

fn rounds(r: &Report) -> El {
    let mut part = col()
        .w_full()
        .gap(size::GUTTER)
        .child(heading(words::ROUNDS_TITLE, 3));
    if r.rounds.is_empty() {
        return part.child(caption(words::NO_ROUNDS));
    }
    part = part.child(
        col()
            .key(keys::ROUND_LIST)
            .role("list")
            .label(words::ROUNDS_TITLE)
            .w_full()
            .gap(size::GUTTER)
            .children(r.rounds.iter().enumerate().map(|(at, x)| round(at, x))),
    );
    part
}

/// Who took part and the limits that were set.
fn side(r: &Report) -> El {
    let p = tokens::palette();
    let helpers = r.helpers.iter().enumerate().map(|(at, name)| {
        wrapped(name.clone(), tokens::body(), p.text_secondary).key(keys::side_helper(at))
    });
    col()
        .key(keys::SIDE)
        .w_full()
        .gap(size::GUTTER)
        .child(heading(words::HELPERS_TITLE, 3))
        .child(
            col()
                .key(keys::SIDE_HELPERS)
                .role("list")
                .label(words::HELPERS_TITLE)
                .w_full()
                .gap(size::ROW_GAP)
                .children(helpers),
        )
        .child(caption(words::ALWAYS_PRESENT))
        .child(heading(words::LIMITS_TITLE, 3))
        .child(wrapped(
            words::limits_rounds(r),
            tokens::body(),
            p.text_secondary,
        ))
        .child(wrapped(
            words::limits_tokens(r),
            tokens::body(),
            p.text_secondary,
        ))
        .child(caption(words::LIMITS_NOTE))
}
