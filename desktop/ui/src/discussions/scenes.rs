//! The scenes of the Discussions page: the states of boards S15 (the list and
//! the new discussion) and S14 (the report), drawn here inside the whole
//! window, plus the states no board draws (a list nobody read, a failed read,
//! a start that did not arrive) and a hostile one. A scene is the shell on the
//! Discussions section, connected, with the view the host's driver would give.

use tole_desktop_model::discussions::{
    CallResult, DiscussionsCall, DiscussionsView, Pane, RawStarted,
};
use tole_desktop_model::{Action, ConnectionStatus, Section, ShellState};

use super::fixtures;
use crate::model::ShellModel;
use crate::scenes::{model_of, Scene};

/// The board of the new discussion and the list.
const LIST_BOARD: &str = "s15-discussions.png";
/// The board of the report.
const REPORT_BOARD: &str = "s14-discuss.png";

/// The shell on the Discussions section, before any view is given.
fn base() -> ShellModel {
    let mut m = model_of(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m.dispatch(Action::SelectSection(Section::Discussions));
    m
}

/// The shell with `view` on the page and nothing open on the right.
pub fn shell(view: DiscussionsView) -> ShellModel {
    let mut m = base();
    m.set_discussions(view);
    m
}

/// The shell with the report of `raw` open on the right.
pub fn reporting(
    view: DiscussionsView,
    raw: tole_desktop_model::discussions::RawDiscussion,
) -> ShellModel {
    let mut m = base();
    m.discussions.page.pane = Pane::Report(fixtures::id(&raw.id));
    m.set_discussions(fixtures::with_report(view, raw));
    m
}

/// The shell with the new-discussion form open, its boxes typed in as an owner
/// would and two helpers chosen; `check` makes the cost check come back for
/// exactly this form (so Start is ready).
pub fn filling(mut view: DiscussionsView, check: bool) -> ShellModel {
    let mut m = base();
    m.discussions.page.pane = Pane::New;
    m.discussions.question.replace_text(fixtures::QUESTION);
    m.discussions_question_changed();
    m.discussions.criteria.replace_text(fixtures::CRITERIA);
    m.discussions_criteria_changed();
    m.discussions_helper("planner");
    m.discussions_helper("skeptic");
    if check {
        fixtures::estimate_for(&mut view, &m.discussions.page.form);
    }
    m.set_discussions(view);
    m
}

fn scene(name: &'static str, board: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board,
        model,
        focus: None,
    }
}

/// Every scene of the page, in the order they are listed.
pub fn scenes() -> Vec<Scene> {
    let read = fixtures::read;
    let mut stale = read();
    stale.list.failed(fixtures::NO_ANSWER);
    let mut failed = DiscussionsView::default();
    failed.list.failed(fixtures::NO_ANSWER);
    let mut empty = DiscussionsView::default();
    empty.helpers.loaded(fixtures::profiles());
    empty.list.loaded(Vec::new());
    let mut helpers_failed = read();
    helpers_failed.helpers = Default::default();
    helpers_failed.helpers.failed(fixtures::NO_PROFILES);
    let mut reading = read();
    reading.select(Some(fixtures::id(fixtures::OPEN_ID)));
    let mut unreadable = read();
    unreadable.select(Some(fixtures::id(fixtures::OPEN_ID)));
    unreadable.report_failed(&fixtures::id(fixtures::OPEN_ID), fixtures::NO_ANSWER);
    let (hostile_view, hostile_raw) = fixtures::hostile();
    vec![
        scene("discussions-new", LIST_BOARD, filling(read(), true)),
        scene(
            "discussions-new-unchecked",
            LIST_BOARD,
            filling(read(), false),
        ),
        scene("discussions-new-empty", LIST_BOARD, {
            let mut m = base();
            m.discussions.page.pane = Pane::New;
            m.set_discussions(read());
            m
        }),
        scene("discussions-new-not-sent", LIST_BOARD, {
            // Start was pressed for this very form and the answer never came.
            let mut m = filling(read(), true);
            m.discussions_start();
            if let Some(DiscussionsCall::Start(sent)) = m.take_discussions_call() {
                let mut view = m.discussions.page.view.clone();
                view.start_answered(sent, CallResult::<RawStarted>::Unreachable);
                m.set_discussions(view);
            }
            m
        }),
        scene("discussions-new-helpers-failed", LIST_BOARD, {
            let mut m = base();
            m.discussions.page.pane = Pane::New;
            m.set_discussions(helpers_failed);
            m
        }),
        scene("discussions-list", LIST_BOARD, shell(read())),
        scene(
            "discussions-unknown",
            LIST_BOARD,
            shell(DiscussionsView::default()),
        ),
        scene("discussions-empty", LIST_BOARD, shell(empty)),
        scene("discussions-failed", LIST_BOARD, shell(failed)),
        scene("discussions-stale", LIST_BOARD, shell(stale)),
        scene(
            "discussions-report",
            REPORT_BOARD,
            reporting(read(), fixtures::paused()),
        ),
        scene(
            "discussions-report-running",
            REPORT_BOARD,
            reporting(read(), fixtures::running()),
        ),
        scene(
            "discussions-report-done",
            REPORT_BOARD,
            reporting(read(), fixtures::finished()),
        ),
        scene("discussions-report-reading", REPORT_BOARD, {
            let mut m = base();
            m.discussions.page.pane = Pane::Report(fixtures::id(fixtures::OPEN_ID));
            m.set_discussions(reading);
            m
        }),
        scene("discussions-report-failed", REPORT_BOARD, {
            let mut m = base();
            m.discussions.page.pane = Pane::Report(fixtures::id(fixtures::OPEN_ID));
            m.set_discussions(unreadable);
            m
        }),
        scene(
            "discussions-hostile",
            "",
            reporting(hostile_view, hostile_raw),
        ),
    ]
}
