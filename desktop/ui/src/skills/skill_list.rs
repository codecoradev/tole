//! The Skills tab: what waits for review, what is approved, what is not used
//! and what the tidy-up archived, each card from the model's fields.
//!
//! A draft that the session wrote after reading outside text, or that the
//! checks warned about, says so on its card and has the amber border
//! (`ReviewItem::needs_care`). Nothing here approves anything: the footnote
//! tells where that is done.

use rune::{col, El};
use tole_desktop_model::strings::skills as words;
use tole_desktop_model::tokens::{size, Tone};
use tole_desktop_model::ReviewItem;
use tole_desktop_model::{
    ApprovedSkill, ArchivedSkill, BlockedSkill, CopyOffer, CopyPlace, SkillsPageState,
};

use super::keys::{self, Group};
use super::parts::{
    caption, card, copy_for, heading, line, list, mono, plain, small, tag, title_row,
};
use crate::build::Build;
use crate::model::Host;

fn review_card<S: Host>(m: &Build, offers: &[CopyOffer], at: usize, item: &ReviewItem) -> El {
    let tag_words = words::review_tag(item.reason);
    let mut rows = vec![
        title_row(&item.name, tag(tag_words, Tone::Attention)),
        line(words::review_line(item)),
    ];
    // What the draft says about itself is the model's text, from a session
    // that may have read outside text: labelled and quoted, never as the
    // card's own sentence.
    if let Some(own) = item.description.as_ref().filter(|d| !d.is_empty()) {
        rows.push(caption(words::DRAFT_WORDS_LABEL));
        rows.push(mono(words::quoted(own)));
    }
    if item.tainted {
        rows.push(small(words::TAINTED_WARNING, Tone::Attention));
    }
    rows.extend(
        item.warnings
            .iter()
            .map(|w| small(w.clone(), Tone::Attention)),
    );
    if let Some(nearest) = &item.nearest {
        rows.push(caption(words::nearest_line(nearest)));
    }
    if let Some(at) = &item.created_at {
        rows.push(caption(words::suggested_line(at)));
    }
    if let Some(id) = &item.draft_id {
        rows.push(mono(words::draft_id_line(id)));
    }
    if let Some(hash) = &item.hash {
        rows.push(mono(words::hash_line(hash)));
    }
    rows.extend(copy_for::<S>(m, offers, CopyPlace::Review(at)));
    card(
        keys::card(Group::Review, at),
        item.needs_care(),
        &item.name,
        tag_words,
        rows,
    )
}

fn approved_card<S: Host>(m: &Build, offers: &[CopyOffer], at: usize, skill: &ApprovedSkill) -> El {
    let mut rows = vec![
        title_row(&skill.name, tag(words::TAG_APPROVED, Tone::Good)),
        line(words::approved_line(skill)),
    ];
    if skill.unrecorded {
        rows.push(small(words::UNRECORDED_NOTE, Tone::Attention));
    }
    rows.extend(copy_for::<S>(m, offers, CopyPlace::Approved(at)));
    // An approval missing from the history is a loaded skill that needs the
    // owner once more: it gets the border of a card that asks.
    card(
        keys::card(Group::Approved, at),
        skill.unrecorded,
        &skill.name,
        words::TAG_APPROVED,
        rows,
    )
}

fn blocked_card(at: usize, skill: &BlockedSkill) -> El {
    card(
        keys::card(Group::Blocked, at),
        false,
        &skill.name,
        words::TAG_BLOCKED,
        vec![
            title_row(&skill.name, tag(words::TAG_BLOCKED, Tone::Bad)),
            line(words::blocked_reason(&skill.reason)),
            mono(skill.status.clone()),
        ],
    )
}

fn archived_card(at: usize, skill: &ArchivedSkill) -> El {
    card(
        keys::card(Group::Archived, at),
        false,
        &skill.name,
        words::TAG_ARCHIVED,
        vec![
            title_row(&skill.name, tag(words::TAG_ARCHIVED, Tone::Neutral)),
            line(words::archived_line(skill)),
        ],
    )
}

/// One group: its heading with the count, then its cards.
fn group<T>(
    group: Group,
    label: &str,
    tone: Tone,
    items: &[T],
    card: impl Fn(usize, &T) -> El,
) -> Vec<El> {
    let title = words::group_caption(label, items.len());
    vec![
        heading(keys::group_heading(group), &title, tone),
        list(
            keys::group_list(group),
            &title,
            items
                .iter()
                .enumerate()
                .map(|(at, i)| card(at, i))
                .collect(),
        ),
    ]
}

/// The four groups of the Skills tab, in the order the owner acts on them.
/// "Nothing is waiting" is said only when the model says the answer was
/// complete and empty: a partial read says nothing of the kind.
pub fn groups<S: Host>(m: &Build, page: &SkillsPageState) -> El {
    let skills = &page.skills;
    let offers = m.skills.pane.copy_offers();
    let mut out: Vec<El> = Vec::new();
    if !skills.review.is_empty() {
        out.extend(group(
            Group::Review,
            words::GROUP_REVIEW,
            Tone::Attention,
            &skills.review,
            |at, i| review_card::<S>(m, &offers, at, i),
        ));
    } else if page.skills_inbox_is_empty() {
        out.push(plain(words::NOTHING_TO_REVIEW));
    }
    if !skills.approved.is_empty() {
        out.extend(group(
            Group::Approved,
            words::GROUP_APPROVED,
            Tone::Neutral,
            &skills.approved,
            |at, i| approved_card::<S>(m, &offers, at, i),
        ));
    }
    if !skills.blocked.is_empty() {
        out.extend(group(
            Group::Blocked,
            words::GROUP_BLOCKED,
            Tone::Bad,
            &skills.blocked,
            blocked_card,
        ));
    }
    if !skills.archived.is_empty() {
        out.extend(group(
            Group::Archived,
            words::GROUP_ARCHIVED,
            Tone::Neutral,
            &skills.archived,
            archived_card,
        ));
        out.push(caption(words::TIDY_UP_NOTE));
    }
    col().w_full().gap(size::GUTTER).children(out)
}
