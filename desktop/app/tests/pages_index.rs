//! The sidebar's list of tasks through the real `Pages` hook and the real pump,
//! against a double: the session index (unknown, ready, partial, unreachable),
//! the open tasks laid over it, hostile rows, the selection across a refresh,
//! and a press on a past task going through the existing open path.

mod common;

use common::{listed, paged, past, running, task_view, Handle, NOW};
use tole_desktop::driver::task::LinkState;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::Phase;
use tole_desktop_model::{
    is_hidden_char, strings, Action, IndexRead, ListNote, RawTaskRow, SessionIndex, TaskGroupKey,
    TaskRow,
};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

fn rows(host: &LiveHost) -> Vec<TaskRow> {
    let groups = host.shell().groups.clone().expect("a known list");
    groups.into_iter().flat_map(|g| g.rows).collect()
}

fn ids(host: &LiveHost) -> Vec<String> {
    rows(host).into_iter().map(|r| r.id).collect()
}

fn say(app: &Handle, index: SessionIndex) {
    let mut a = app.borrow_mut();
    a.index = index;
    a.changed = true;
}

#[test]
fn an_index_nobody_read_is_not_an_empty_list() {
    let (mut host, app, _) = paged();
    host.pump();
    assert!(host.shell().groups.is_none(), "unknown, not 'no tasks'");
    assert_eq!(host.shell().list_note, None, "nothing to say about no list");
    // The same when the serve is not ready, whatever the index says.
    {
        let mut a = app.borrow_mut();
        a.serve = tole_desktop_model::ServeState::Starting;
        a.index = listed(vec![past("a", 1)]);
        a.changed = true;
    }
    host.pump();
    assert!(host.shell().groups.is_none());
}

#[test]
fn a_list_that_was_read_and_is_empty_is_a_known_empty_list() {
    let (mut host, app, _) = paged();
    say(&app, listed(Vec::new()));
    host.pump();
    let groups = host.shell().groups.clone().expect("known");
    assert!(groups.iter().all(|g| g.rows.is_empty()));
    assert!(host.shell().sidebar_view().is_empty_result());
    assert_eq!(host.shell().list_note, None, "a whole list has no note");
}

#[test]
fn the_past_tasks_are_the_rows_grouped_by_folder_newest_first() {
    let (mut host, app, _) = paged();
    let mut elsewhere = past("quick", 5_000);
    elsewhere.folder = "/somewhere/else".into();
    let mut named = past("named", 9_000);
    named.name = Some("Sort the invoices".into());
    say(
        &app,
        listed(vec![
            named,
            past("old", 1_000),
            elsewhere,
            past("mid", 3_000),
        ]),
    );
    host.pump();
    let groups = host.shell().groups.clone().expect("a known list");
    assert_eq!(groups.len(), 2);
    let TaskGroupKey::Folder(workspace) = groups[0].key else {
        panic!("the workspace's group comes first");
    };
    assert_eq!(workspace, host.shell().state.folders[0].id);
    let first: Vec<_> = groups[0].rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(first, ["named", "mid", "old"]);
    assert_eq!(
        groups[0].rows[0].title.as_deref(),
        Some("Sort the invoices")
    );
    assert_eq!(groups[1].key, TaskGroupKey::QuickChats);
    assert_eq!(groups[1].rows[0].id, "quick");
    // The index's own time shows; a past task is Done, not running.
    assert_eq!(groups[0].rows[0].last_activity_ms, Some(9_000));
    assert!(groups[0].rows.iter().all(|r| r.phase() == Phase::Idle));
    assert!(groups[0].rows[0].time_text(NOW).is_some());
}

#[test]
fn hostile_titles_are_clean_and_ids_outside_the_charset_never_become_rows() {
    let (mut host, app, _) = paged();
    let mut evil = past("evil", 9);
    evil.name = Some("pay\u{202E}me\n\u{1b}[31m now".into());
    let bad = ["a b", "../etc", "", "a\nb", "a\u{202E}b"];
    let mut rows_in = vec![evil, past(&"x".repeat(65), 8)];
    rows_in.extend(bad.iter().map(|id| past(id, 7)));
    rows_in.push(past("fine_1-2", 6));
    say(&app, listed(rows_in));
    host.pump();
    assert_eq!(ids(&host), ["evil", "fine_1-2"]);
    let title = rows(&host)[0].title.clone().expect("a title");
    assert!(title.chars().all(|c| !is_hidden_char(c)), "{title:?}");
    assert_eq!(
        host.shell().list_note,
        Some(ListNote::Partial),
        "the refusals are said under the list"
    );
}

#[test]
fn a_partial_list_shows_its_rows_and_an_unreachable_one_takes_them_back() {
    let (mut host, app, _) = paged();
    let part = IndexRead {
        rows: vec![past("a", 2), past("b", 1)],
        more: true,
        ..IndexRead::default()
    };
    say(&app, SessionIndex::from_read(part));
    host.pump();
    assert_eq!(ids(&host), ["a", "b"], "the rows are real");
    assert_eq!(host.shell().list_note, Some(ListNote::Partial));
    say(&app, listed(vec![past("a", 2), past("b", 1)]));
    host.pump();
    assert_eq!(host.shell().list_note, None, "a whole list says nothing");
    say(&app, SessionIndex::unreachable());
    host.pump();
    assert!(host.shell().groups.is_none(), "the old rows do not stay");
    assert_eq!(host.shell().list_note, None, "no list, no note");
    say(&app, SessionIndex::unknown());
    host.pump();
    assert!(host.shell().groups.is_none());
}

#[test]
fn an_index_that_cannot_be_read_still_shows_the_tasks_open_here() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = SessionIndex::unreachable();
        a.tasks = vec![(
            "open-1".into(),
            Some(task_view(Phase::Working, Some("Fix"), LinkState::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host), ["open-1"]);
    assert_eq!(rows(&host)[0].phase(), Phase::Working);
    assert_eq!(
        host.shell().list_note,
        Some(ListNote::OnlyOpen),
        "the list was not read: the sidebar says what it shows"
    );
}

#[test]
fn an_unread_list_draws_no_empty_group_for_the_other_folders() {
    let (mut host, app, _) = paged();
    host.shell_mut().dispatch(Action::AddFolder {
        name: "Other".into(),
        path: "/w/Other".into(),
    });
    {
        let mut a = app.borrow_mut();
        a.index = SessionIndex::unreachable();
        a.tasks = vec![(
            "open-1".into(),
            Some(task_view(Phase::Idle, None, LinkState::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    assert!(
        host.shell().state.folders.len() >= 2,
        "the other folder is there"
    );
    let groups = host.shell().groups.clone().expect("a task is open");
    assert!(
        groups.iter().all(|g| !g.rows.is_empty()),
        "a folder with no row would read as 'no tasks': {groups:?}"
    );
    // The same list once it was read says so for every folder.
    say(&app, listed(vec![past("a", 1)]));
    host.pump();
    let groups = host.shell().groups.clone().expect("known");
    assert!(
        groups.iter().any(|g| g.rows.is_empty()),
        "a read list shows its folders"
    );
    assert_eq!(host.shell().list_note, None);
}

#[test]
fn an_open_task_the_index_lists_takes_the_windows_state_and_keeps_the_indexs_time() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![past("t1", 7_000), past("t2", 3_000)]);
        a.tasks = vec![
            (
                "t1".into(),
                Some(task_view(
                    Phase::WaitingApproval,
                    Some("Mine"),
                    LinkState::Live,
                )),
            ),
            (
                "fresh".into(),
                Some(task_view(Phase::Working, None, LinkState::Live)),
            ),
        ];
        a.changed = true;
    }
    host.pump();
    let all = rows(&host);
    assert_eq!(all.len(), 3, "no duplicate of t1");
    let by = |id: &str| all.iter().find(|r| r.id == id).unwrap();
    assert!(by("t1").needs_you(), "an OK waits on it");
    assert_eq!(by("t1").last_activity_ms, Some(7_000));
    assert_eq!(
        by("t1").title.as_deref(),
        Some("Mine"),
        "the window's name fills in"
    );
    assert_eq!(by("t2").phase(), Phase::Idle);
    assert_eq!(by("fresh").phase(), Phase::Working);
    assert_eq!(by("fresh").last_activity_ms, None, "no time is made up");
}

#[test]
fn a_refreshed_list_keeps_the_selection_and_the_open_tab() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![past("t1", 7_000), past("t2", 3_000)]);
        a.tasks = vec![(
            "t1".into(),
            Some(task_view(Phase::Idle, None, LinkState::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("t1"));
    // The index is read again: a new session is on top, t2 is gone.
    say(&app, listed(vec![past("new", 9_000), past("t1", 8_000)]));
    host.pump();
    assert_eq!(ids(&host), ["new", "t1"]);
    assert_eq!(
        host.shell().task.shown(),
        Some("t1"),
        "the task in the area is still the one"
    );
    assert_eq!(host.shell().task.open().len(), 1);
    // The refresh failed: the list is the open task alone, and still selected.
    say(&app, SessionIndex::unreachable());
    host.pump();
    assert_eq!(ids(&host), ["t1"]);
    assert_eq!(host.shell().task.shown(), Some("t1"));
}

#[test]
fn a_press_on_a_past_task_opens_it_once_through_the_open_path() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![past("p1", 2_000), past("p2", 1_000)]);
        a.open_adds = true;
        a.changed = true;
    }
    host.pump();
    host.shell_mut().request_open("p2");
    host.pump();
    assert_eq!(app.borrow().opens, ["p2"], "once");
    assert_eq!(host.shell().start_problem, None);
    // The app lists it now; the page has it open and in the area, and the
    // list shows it once, with its index time.
    host.pump();
    assert_eq!(host.shell().task.shown(), Some("p2"));
    let all = rows(&host);
    assert_eq!(all.iter().filter(|r| r.id == "p2").count(), 1);
    assert_eq!(
        all.iter().find(|r| r.id == "p2").unwrap().last_activity_ms,
        Some(1_000)
    );
    host.pump();
    assert_eq!(app.borrow().opens, ["p2"], "not pressed again");
}

#[test]
fn the_fourth_open_task_is_refused_with_the_too_many_problem_and_says_so() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![
            past("p1", 4),
            past("p2", 3),
            past("p3", 2),
            past("p4", 1),
        ]);
        a.open_adds = true;
        a.changed = true;
    }
    host.pump();
    for id in ["p1", "p2", "p3"] {
        host.shell_mut().request_open(id);
        host.pump();
    }
    host.pump();
    assert_eq!(host.shell().task.open().len(), 3);
    host.shell_mut().request_open("p4");
    host.pump();
    assert_eq!(
        host.shell().start_problem,
        Some(StartProblem::TooMany { max: 3 }),
        "the existing problem, in the model's words"
    );
    assert_eq!(host.shell().task.open().len(), 3, "nothing was opened");
    assert!(!app.borrow().tasks.iter().any(|t| t.0 == "p4"));
}

#[test]
fn a_row_that_is_not_in_the_index_but_is_open_is_not_lost_when_the_list_shrinks() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.index = listed(vec![past("t1", 5)]);
        a.tasks = vec![(
            "t9".into(),
            Some(task_view(Phase::Idle, None, LinkState::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    let mut got = ids(&host);
    got.sort();
    assert_eq!(got, ["t1", "t9"]);
}

#[test]
fn the_default_hook_lists_the_open_tasks_only_and_says_so() {
    // No pages connected: the default of the hook, which ignores the index.
    let (mut host, app, _) = common::host();
    {
        let mut a = app.borrow_mut();
        a.serve = running();
        a.index = listed(vec![past("only-in-index", 1)]);
        a.tasks = vec![(
            "open-1".into(),
            Some(task_view(Phase::Idle, None, LinkState::Live)),
        )];
        a.changed = true;
    }
    host.pump();
    assert_eq!(ids(&host), ["open-1"]);
    assert_eq!(host.shell().list_note, Some(ListNote::OnlyOpen));
}

#[test]
fn a_row_the_model_refuses_never_reaches_the_sidebar_and_the_list_says_it_is_partial() {
    let (mut host, app, _) = paged();
    let hostile = RawTaskRow {
        id: "a b".into(),
        folder: "/w/Invoices".into(),
        ..RawTaskRow::default()
    };
    say(&app, listed(vec![hostile]));
    host.pump();
    assert!(rows(&host).is_empty());
    assert_eq!(host.shell().list_note, Some(ListNote::Partial));
    assert_eq!(
        strings::list_note(host.shell().list_note.unwrap()),
        strings::SIDEBAR_NOTE_PARTIAL
    );
}
