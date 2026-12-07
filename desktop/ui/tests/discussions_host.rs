//! How a press on the Discussions page changes the shell model: one call per
//! press, taken once; the one-send rules; a full queue; a started discussion
//! followed once.

mod common;

use tole_desktop_model::discussions::{DiscussionsCall, DiscussionsView, HelperMode};
use tole_desktop_model::discussions::{Pane, StartSlot};
use tole_desktop_model::{Badge, Section};
use tole_rune_ui::discussions::host::MAX_PENDING_CALLS;
use tole_rune_ui::discussions::{fixtures, scenes};
use tole_rune_ui::ShellModel;

fn taken(m: &mut ShellModel) -> Vec<DiscussionsCall> {
    std::iter::from_fn(|| m.take_discussions_call()).collect()
}

#[test]
fn the_rail_count_follows_the_view_and_an_unread_list_is_the_unknown_mark() {
    let mut m = scenes::shell(DiscussionsView::default());
    assert!(m.state.badge_unknown(Section::Discussions));
    m.set_discussions(fixtures::read());
    assert_eq!(m.state.badge(Section::Discussions), Some(1), "paused one");
    assert_eq!(m.discussions.page.badge(), Badge::Count(1));
}

#[test]
fn a_press_is_one_call_taken_once() {
    let mut m = scenes::shell(fixtures::read());
    m.discussions_refresh();
    m.discussions_row(&fixtures::id(fixtures::OPEN_ID));
    m.discussions_new();
    assert_eq!(m.pending_discussions_calls(), 3);
    assert_eq!(
        taken(&mut m),
        vec![
            DiscussionsCall::Refresh,
            DiscussionsCall::Select(Some(fixtures::id(fixtures::OPEN_ID))),
            DiscussionsCall::Select(None),
        ],
        "oldest first, none replaced"
    );
    assert!(m.take_discussions_call().is_none(), "taken once");
}

#[test]
fn a_row_that_is_not_in_the_list_asks_for_nothing() {
    let mut m = scenes::shell(fixtures::read());
    m.discussions_row(&fixtures::id("not-there"));
    assert_eq!(m.pending_discussions_calls(), 0);
    assert_eq!(m.discussions.page.pane, Pane::Empty);
}

#[test]
fn the_fields_hand_the_form_what_was_typed() {
    let mut m = scenes::filling(fixtures::read(), false);
    m.discussions.question.replace_text("A new question");
    m.discussions_question_changed();
    m.discussions.criteria.replace_text("one\ntwo");
    m.discussions_criteria_changed();
    let form = &m.discussions.page.form;
    assert_eq!(form.question, "A new question");
    assert_eq!(form.criteria_list(), ["one", "two"]);
}

#[test]
fn start_sends_once_and_only_for_a_checked_form() {
    let mut m = scenes::filling(fixtures::read(), false);
    m.discussions_start();
    assert_eq!(m.pending_discussions_calls(), 0, "no cost check, no start");
    m.discussions_estimate();
    assert!(matches!(
        m.take_discussions_call(),
        Some(DiscussionsCall::Estimate(_))
    ));
    let mut m = scenes::filling(fixtures::read(), true);
    m.discussions_start();
    m.discussions_start();
    m.discussions_start();
    let calls = taken(&mut m);
    assert_eq!(calls.len(), 1, "one press, one send: {calls:?}");
    let DiscussionsCall::Start(request) = &calls[0] else {
        panic!("a start, got {:?}", calls[0]);
    };
    assert!(request.id.is_some(), "a start names its own id");
}

#[test]
fn a_full_queue_refuses_the_new_call_and_unlocks_what_the_press_locked() {
    let mut m = scenes::filling(fixtures::read(), true);
    for _ in 0..MAX_PENDING_CALLS {
        m.discussions_refresh();
    }
    m.discussions_start();
    assert_eq!(m.pending_discussions_calls(), MAX_PENDING_CALLS);
    assert!(
        !m.discussions.page.is_sending(),
        "nothing was sent, so nothing stays locked"
    );
    assert_eq!(
        m.discussions.page.note,
        Some(tole_desktop_model::discussions::Note::NotSent)
    );
    while let Some(call) = m.take_discussions_call() {
        assert_eq!(call, DiscussionsCall::Refresh, "the start was never queued");
    }
    m.discussions_start();
    assert_eq!(m.pending_discussions_calls(), 1, "pressing again works");
}

#[test]
fn a_refused_call_goes_back_to_the_page() {
    let mut m = scenes::filling(fixtures::read(), true);
    m.discussions_start();
    let call = m.take_discussions_call().expect("a start");
    assert!(m.discussions.page.is_sending());
    m.discussions_call_refused(&call);
    assert!(!m.discussions.page.is_sending());
}

#[test]
fn a_started_discussion_opens_on_its_report_once_and_the_boxes_are_fresh() {
    let mut m = scenes::filling(fixtures::read(), true);
    m.discussions_start();
    let sent = taken(&mut m);
    let [DiscussionsCall::Start(request)] = sent.as_slice() else {
        panic!("one start, got {sent:?}");
    };
    // The serve echoes the id the start named; only that one opens the report.
    let named = fixtures::id(request.id.as_deref().expect("a start names its id"));
    let opened = Pane::Report(named.clone());
    let mut view = m.discussions.page.view.clone();
    view.start = StartSlot::Started(named.clone());
    m.set_discussions(view.clone());
    m.set_discussions(view);
    let calls = taken(&mut m);
    assert_eq!(
        calls,
        vec![DiscussionsCall::Select(Some(named))],
        "followed once, however often the view is given"
    );
    assert_eq!(m.discussions.page.pane, opened);
    assert!(m.discussions.question.text.is_empty());
    assert!(m.discussions.criteria.text.is_empty());
}

#[test]
fn stop_and_resume_are_one_call_each_and_only_where_the_report_allows() {
    let mut m = scenes::reporting(fixtures::read(), fixtures::paused());
    m.discussions_stop();
    m.discussions_stop();
    assert_eq!(
        taken(&mut m),
        vec![DiscussionsCall::Stop(fixtures::id(fixtures::OPEN_ID))]
    );
    let mut m = scenes::reporting(fixtures::read(), fixtures::paused());
    m.discussions_resume();
    m.discussions_resume();
    assert_eq!(
        taken(&mut m),
        vec![DiscussionsCall::Resume(fixtures::id(fixtures::OPEN_ID))]
    );
    let mut m = scenes::reporting(fixtures::read(), fixtures::finished());
    m.discussions_stop();
    m.discussions_resume();
    assert_eq!(m.pending_discussions_calls(), 0, "a closed one has neither");
}

#[test]
fn let_tole_choose_is_not_taken_without_a_proposal() {
    let mut m = scenes::filling(fixtures::read(), false);
    m.discussions_mode(HelperMode::Tole);
    assert_eq!(m.discussions.page.form.mode, HelperMode::Owner);
}
