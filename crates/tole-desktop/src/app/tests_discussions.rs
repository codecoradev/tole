//! The window's source of the Discussions page: what the page reads before
//! and after there is a serve, and that a press with no serve is refused, so a
//! press that spends is never sent into nothing. Real threads; every wait is on
//! a condition.

use std::sync::Arc;

use tole_desktop_model::discussions::{
    DiscussionId, DiscussionsCall, DiscussionsRefused, StartRequest,
};
use tole_desktop_model::{Badge, Load, ServeState, ShellState};

use super::fake::{launcher_of, running, wait_until, Counts, FakeServe};
use super::App;
use crate::driver::SystemClock;
use crate::ui::Source;

fn start(serve: &Arc<FakeServe>) -> App {
    App::start_with(launcher_of(serve.clone(), None), Arc::new(SystemClock)).expect("threads")
}

fn calls() -> [DiscussionsCall; 6] {
    let a = DiscussionId::new("a").expect("an id");
    let request = |id: Option<&str>| StartRequest {
        question: "which?".into(),
        criteria: vec!["cost".into()],
        participants: vec!["x".into(), "y".into()],
        budget_tokens: 1_000,
        max_rounds: 2,
        id: id.map(str::to_string),
    };
    [
        DiscussionsCall::Refresh,
        DiscussionsCall::Select(Some(a.clone())),
        DiscussionsCall::Estimate(request(None)),
        DiscussionsCall::Start(request(Some("a"))),
        DiscussionsCall::Stop(a.clone()),
        DiscussionsCall::Resume(a),
    ]
}

#[test]
fn without_a_serve_the_page_is_not_read_and_a_press_is_refused() {
    let serve = FakeServe::new(ServeState::Starting, None);
    let app = start(&serve);
    let view = Source::discussions(&app);
    assert_eq!(view.list.load, Load::Idle, "never read, never empty");
    assert!(view.list.rows.is_empty());
    assert_eq!(view.list.needs_you(), Badge::Unknown);
    for call in calls() {
        assert_eq!(app.discussions_call(call), Err(DiscussionsRefused::NoServe));
    }
    let _ = app.quit(Default::default());
}

#[test]
fn with_a_serve_a_list_that_cannot_be_read_says_so_and_a_press_is_taken() {
    // The scripted serve refuses the discussions routes: the page must say it
    // could not read the list, not show an empty one, and not a zero.
    let counts = Counts {
        approvals: 0,
        drafts: 0,
        untrusted_tools: 0,
    };
    let serve = FakeServe::new(running(), Some(counts));
    let app = start(&serve);
    wait_until("the list is reported as not readable", || {
        matches!(Source::discussions(&app).list.load, Load::Failed(_))
    });
    assert!(Source::discussions(&app).list.rows.is_empty());
    // A count the shell held before is replaced by "unknown", not kept.
    let mut shell = ShellState::placeholder();
    shell.discussions_need_you = Badge::Count(2);
    let _ = Source::refresh(&app, &mut shell);
    assert_eq!(shell.discussions_need_you, Badge::Unknown);
    for call in calls() {
        assert_eq!(app.discussions_call(call), Ok(()), "a driver takes it");
    }
    let _ = app.quit(Default::default());
}
