//! The Discussions page connected to the app, through the real hook and the
//! real pump against a double: the driver's view in, each press out exactly
//! once and in order, a refused call going back to the model, a started
//! discussion followed once, the driver told to stop following a discussion
//! nobody looks at, hostile text, and one whole round of asking, checking the
//! cost and starting.

mod common;

use common::{assert_clean, paged};
use tole_desktop_model::discussions::{
    DiscussionsCall, DiscussionsRefused, DiscussionsView, Note, Pane, StartSlot,
};
use tole_desktop_model::{Action, Badge, Section};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::discussions::fixtures;
use tole_rune_ui::Host;

fn open_page(host: &mut LiveHost) {
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::Discussions));
}

/// A window on the Discussions page with the sample discussions, read once.
fn on_page() -> (LiveHost, common::Handle) {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.disc.view = fixtures::read();
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    (host, app)
}

fn calls(app: &common::Handle) -> Vec<DiscussionsCall> {
    app.borrow().disc.calls.clone()
}

/// The id the last start sent named: the serve echoes it, and only it opens
/// the report.
fn started_id(app: &common::Handle) -> tole_desktop_model::discussions::DiscussionId {
    let sent = calls(app);
    let Some(DiscussionsCall::Start(request)) = sent
        .iter()
        .rev()
        .find(|c| matches!(c, DiscussionsCall::Start(_)))
    else {
        panic!("no start was sent: {sent:?}");
    };
    fixtures::id(request.id.as_deref().expect("a start names its id"))
}

/// The form filled in as an owner would, with the cost checked by the driver.
fn checked_form(host: &mut LiveHost, app: &common::Handle) {
    let shell = host.shell_mut();
    shell.discussions_new();
    shell.discussions.question.replace_text(fixtures::QUESTION);
    shell.discussions_question_changed();
    shell.discussions.criteria.replace_text(fixtures::CRITERIA);
    shell.discussions_criteria_changed();
    shell.discussions_helper("planner");
    let mut view = app.borrow().disc.view.clone();
    fixtures::estimate_for(&mut view, &shell.discussions.page.form);
    let mut a = app.borrow_mut();
    a.disc.view = view;
    a.changed = true;
}

#[test]
fn the_drivers_view_is_read_when_the_page_is_opened_and_not_while_another_is_shown() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.disc.view = fixtures::read();
        a.changed = true;
    }
    host.pump();
    assert!(
        host.shell().discussions.page.view.list.rows.is_empty(),
        "home is shown"
    );
    open_page(&mut host);
    let pump = host.pump();
    assert!(pump.dirty, "read before it is drawn, with no change");
    let list = &host.shell().discussions.page.view.list;
    assert_eq!(list.rows.len(), 4);
    assert!(host.shell().discussions.page.view.helpers.has("planner"));
}

#[test]
fn the_rail_count_follows_the_list_and_an_unread_list_is_never_a_zero() {
    let (mut host, app, _) = paged();
    open_page(&mut host);
    host.pump();
    assert_eq!(host.shell().state.discussions_need_you, Badge::Unknown);
    {
        let mut a = app.borrow_mut();
        a.disc.view = fixtures::read();
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().state.discussions_need_you, Badge::Count(1));
    {
        let mut a = app.borrow_mut();
        a.disc.view.list.failed("down");
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().state.discussions_need_you, Badge::Unknown);
}

#[test]
fn a_press_goes_out_once_and_two_presses_in_order() {
    let (mut host, app) = on_page();
    host.shell_mut().discussions_refresh();
    host.shell_mut().discussions_row(&fixtures::id("pick-tool"));
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(
        calls(&app),
        [
            DiscussionsCall::Refresh,
            DiscussionsCall::Select(Some(fixtures::id("pick-tool")))
        ]
    );
}

#[test]
fn start_goes_out_once_however_many_times_it_is_pressed_or_the_page_is_pumped() {
    let (mut host, app) = on_page();
    checked_form(&mut host, &app);
    host.pump();
    for _ in 0..4 {
        host.shell_mut().discussions_start();
        host.pump();
    }
    host.pump();
    let sent: Vec<_> = calls(&app)
        .into_iter()
        .filter(|c| matches!(c, DiscussionsCall::Start(_)))
        .collect();
    assert_eq!(sent.len(), 1, "one press, one send: {sent:?}");
    let DiscussionsCall::Start(request) = &sent[0] else {
        unreachable!()
    };
    assert!(request.id.is_some());
    assert!(host.shell().discussions.page.is_sending());
}

#[test]
fn a_call_the_app_cannot_take_goes_back_to_the_model_and_is_never_retried() {
    let (mut host, app) = on_page();
    checked_form(&mut host, &app);
    host.pump();
    app.borrow_mut().disc.refuse = Some(DiscussionsRefused::NoServe);
    host.shell_mut().discussions_start();
    let pump = host.pump();
    assert!(pump.dirty, "the refusal is drawn");
    let page = &host.shell().discussions.page;
    assert!(!page.is_sending(), "nothing was sent, so nothing is locked");
    assert_eq!(page.note, Some(Note::NotSent));
    host.pump();
    host.pump();
    let starts = calls(&app)
        .iter()
        .filter(|c| matches!(c, DiscussionsCall::Start(_)))
        .count();
    assert_eq!(starts, 1, "handed over once, never again by the hook");
    // The owner may press again, and then it goes out.
    app.borrow_mut().disc.refuse = None;
    host.shell_mut().discussions_start();
    host.pump();
    let starts = calls(&app)
        .iter()
        .filter(|c| matches!(c, DiscussionsCall::Start(_)))
        .count();
    assert_eq!(starts, 2);
}

#[test]
fn a_started_discussion_opens_on_its_report_and_is_followed_once() {
    let (mut host, app) = on_page();
    checked_form(&mut host, &app);
    host.pump();
    host.shell_mut().discussions_start();
    host.pump();
    let before = calls(&app).len();
    let named = started_id(&app);
    {
        let mut a = app.borrow_mut();
        a.disc.view.start = StartSlot::Started(named.clone());
        a.changed = true;
    }
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(
        host.shell().discussions.page.pane,
        Pane::Report(named.clone())
    );
    let after = calls(&app);
    assert_eq!(
        after[before..],
        [DiscussionsCall::Select(Some(named))],
        "followed once"
    );
    assert!(host.shell().discussions.question.text.is_empty());
}

#[test]
fn leaving_the_page_stops_the_driver_following_and_coming_back_follows_the_report_again() {
    let (mut host, app) = on_page();
    host.shell_mut().discussions_row(&fixtures::id("pick-tool"));
    host.pump();
    let before = calls(&app).len();
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::Approvals));
    host.pump();
    assert_eq!(calls(&app)[before..], [DiscussionsCall::Select(None)]);
    host.pump();
    assert_eq!(calls(&app).len(), before + 1, "told once");
    open_page(&mut host);
    host.pump();
    assert_eq!(
        calls(&app)[before + 1..],
        [DiscussionsCall::Select(Some(fixtures::id("pick-tool")))],
        "the report that was open is asked for again"
    );
}

#[test]
fn hostile_text_in_the_drivers_view_reaches_the_window_cleaned() {
    let (mut host, app, _) = paged();
    let (view, raw) = fixtures::hostile();
    {
        let mut a = app.borrow_mut();
        a.disc.view = fixtures::with_report(view, raw);
        a.changed = true;
    }
    open_page(&mut host);
    host.shell_mut().discussions_row(&fixtures::id("hostile"));
    host.pump();
    let view: &DiscussionsView = &host.shell().discussions.page.view;
    for row in &view.list.rows {
        assert_clean("a row", row.question.as_deref().unwrap_or_default());
    }
    let report = view.shown_report().expect("the report");
    assert_clean("the question", &report.question);
    for c in &report.criteria {
        assert_clean("a criterion", c);
    }
    for helper in &view.helpers.helpers {
        assert_clean("a helper", helper.role.as_deref().unwrap_or_default());
    }
}

#[test]
fn one_whole_round_of_asking_checking_the_cost_and_starting() {
    let (mut host, app) = on_page();
    // The owner opens the form and fills it in; nothing is sent by typing.
    let shell = host.shell_mut();
    shell.discussions_new();
    shell.discussions.question.replace_text(fixtures::QUESTION);
    shell.discussions_question_changed();
    shell.discussions.criteria.replace_text(fixtures::CRITERIA);
    shell.discussions_criteria_changed();
    shell.discussions_helper("planner");
    host.pump();
    assert!(calls(&app).is_empty(), "choosing and typing send nothing");
    // The cost check goes out as a dry run; the driver answers for this form.
    host.shell_mut().discussions_estimate();
    host.pump();
    assert!(matches!(
        calls(&app).as_slice(),
        [DiscussionsCall::Estimate(_)]
    ));
    let mut view = app.borrow().disc.view.clone();
    fixtures::estimate_for(&mut view, &host.shell().discussions.page.form);
    {
        let mut a = app.borrow_mut();
        a.disc.view = view;
        a.changed = true;
    }
    host.pump();
    // Now, and only now, the one press that spends.
    host.shell_mut().discussions_start();
    host.pump();
    assert!(matches!(
        calls(&app).last(),
        Some(DiscussionsCall::Start(_))
    ));
    // The driver says it started; the page opens on the report, which the
    // driver then reads.
    let named = started_id(&app);
    {
        let mut a = app.borrow_mut();
        a.disc.view.start = StartSlot::Started(named.clone());
        a.changed = true;
    }
    host.pump();
    host.pump();
    assert_eq!(
        calls(&app).last(),
        Some(&DiscussionsCall::Select(Some(named.clone())))
    );
    {
        let mut raw = fixtures::paused();
        raw.id = named.as_str().to_owned();
        let mut a = app.borrow_mut();
        a.disc.view = fixtures::with_report(a.disc.view.clone(), raw);
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().discussions.page;
    assert_eq!(
        page.report_body(),
        tole_desktop_model::discussions::ReportBody::Show
    );
    assert_eq!(
        calls(&app)
            .iter()
            .filter(|c| matches!(c, DiscussionsCall::Start(_)))
            .count(),
        1,
        "one discussion, one start"
    );
}
