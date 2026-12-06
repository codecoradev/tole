use super::*;
use crate::plain::is_hidden_char;
use crate::strings;
use crate::task::{Phase, MAX_TITLE_CHARS};
use crate::{Action, ShellState, TaskGroupKey};

fn row(id: &str, folder: &str, at: u64) -> RawTaskRow {
    RawTaskRow {
        id: id.into(),
        folder: folder.into(),
        last_activity_ms: Some(at),
        started: true,
        ..RawTaskRow::default()
    }
}

fn read(rows: Vec<RawTaskRow>) -> IndexRead {
    IndexRead {
        rows,
        ..IndexRead::default()
    }
}

fn shell() -> ShellState {
    let mut s = ShellState::new();
    s.apply(Action::AddFolder {
        name: "A".into(),
        path: "/a".into(),
    });
    s
}

fn ids(rows: &[RawTaskRow]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn nothing_read_is_unknown_and_unknown_is_not_an_empty_list() {
    let state = shell();
    for index in [SessionIndex::unknown(), SessionIndex::unreachable()] {
        assert!(!index.has_rows());
        assert!(index.rows().is_empty());
        assert_eq!(index.groups(&state, &[], &[]), None, "not known, not empty");
    }
    assert_eq!(SessionIndex::unknown().load(), IndexLoad::Unknown);
    assert_eq!(SessionIndex::unreachable().load(), IndexLoad::Unreachable);
    // A list that was read and is empty is a known, empty list: the folder's
    // group is there with no row.
    let empty = SessionIndex::from_read(read(Vec::new()));
    assert_eq!(empty.load(), IndexLoad::Ready);
    let groups = empty.groups(&state, &[], &[]).expect("known").groups;
    assert_eq!(groups.len(), 1);
    assert!(groups[0].rows.is_empty());
}

#[test]
fn a_list_nobody_could_read_still_shows_the_tasks_open_here() {
    let state = shell();
    let open = [row("open-1", "/a", 5)];
    for index in [SessionIndex::unknown(), SessionIndex::unreachable()] {
        let groups = index
            .groups(&state, &open, &[])
            .expect("a known task")
            .groups;
        let all: Vec<_> = groups.iter().flat_map(|g| &g.rows).collect();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "open-1");
    }
}

#[test]
fn a_whole_read_is_ready_and_anything_missing_makes_it_partial() {
    let rows = || vec![row("a", "/a", 2), row("b", "/a", 1)];
    assert_eq!(
        SessionIndex::from_read(read(rows())).load(),
        IndexLoad::Ready
    );
    let cases = [
        IndexRead {
            more: true,
            ..read(rows())
        },
        IndexRead {
            skipped: 1,
            ..read(rows())
        },
        IndexRead {
            scan_truncated: true,
            ..read(rows())
        },
    ];
    for case in cases {
        let index = SessionIndex::from_read(case);
        assert_eq!(index.load(), IndexLoad::Partial);
        assert_eq!(
            index.rows().len(),
            2,
            "the rows are real, only the list is cut"
        );
        assert!(index.has_rows());
    }
}

#[test]
fn an_id_the_serve_cannot_have_given_never_becomes_a_row() {
    let long = "x".repeat(65);
    let hostile = [
        "",
        "a b",
        "a/b",
        "../etc",
        "a\nb",
        "a\u{202E}b",
        "é",
        "a.b",
        long.as_str(),
    ];
    let mut rows: Vec<RawTaskRow> = hostile.iter().map(|id| row(id, "/a", 1)).collect();
    rows.push(row(&"y".repeat(64), "/a", 1));
    rows.push(row("good_id-1", "/a", 1));
    let index = SessionIndex::from_read(read(rows));
    assert_eq!(index.rows().len(), 2);
    assert_eq!(index.rows()[1].id, "good_id-1");
    assert_eq!(index.dropped(), hostile.len());
    assert_eq!(index.load(), IndexLoad::Partial, "a refused row is said");
}

#[test]
fn a_repeated_id_keeps_the_first_row_the_newest() {
    let index = SessionIndex::from_read(read(vec![row("a", "/a", 9), row("a", "/b", 1)]));
    assert_eq!(index.rows().len(), 1);
    assert_eq!(index.rows()[0].last_activity_ms, Some(9));
    assert_eq!(index.load(), IndexLoad::Partial);
}

#[test]
fn the_list_is_cut_at_the_cap_and_says_so() {
    let rows = (0..MAX_INDEX_ROWS + 7)
        .map(|i| row(&format!("s{i}"), "/a", 1))
        .collect();
    let index = SessionIndex::from_read(read(rows));
    assert_eq!(index.rows().len(), MAX_INDEX_ROWS);
    assert_eq!(index.rows()[0].id, "s0", "the first rows are kept");
    assert_eq!(index.dropped(), 7);
    assert_eq!(index.load(), IndexLoad::Partial);
}

#[test]
fn hostile_names_are_cleaned_cut_and_an_empty_one_is_none() {
    let mut a = row("a", "/a", 1);
    a.name = Some("fix\n\u{202E}the\u{1b}[31m invoices".into());
    let mut b = row("b", "/a", 1);
    b.name = Some("x".repeat(500));
    let mut c = row("c", "/a", 1);
    c.name = Some(" \n\u{200B} ".into());
    let mut d = row("d", "/a", 1);
    d.preview = Some("a line".into());
    d.new_replies = Some(4);
    let index = SessionIndex::from_read(read(vec![a, b, c, d]));
    let rows = index.rows();
    let name = rows[0].name.as_deref().unwrap();
    assert!(name.chars().all(|c| !is_hidden_char(c)), "{name:?}");
    assert_eq!(
        rows[1].name.as_ref().unwrap().chars().count(),
        MAX_TITLE_CHARS
    );
    assert_eq!(rows[2].name, None);
    assert_eq!((rows[3].preview.clone(), rows[3].new_replies), (None, None));
    assert_eq!(
        index.load(),
        IndexLoad::Ready,
        "cleaning a name drops no row"
    );
}

#[test]
fn a_hostile_name_reaches_the_sidebar_clean() {
    let mut a = row("a", "/a", 1);
    a.name = Some("evil\u{202E}name\n".into());
    let state = shell();
    let groups = SessionIndex::from_read(read(vec![a]))
        .groups(&state, &[], &[])
        .unwrap()
        .groups;
    let title = groups[0].rows[0].title.clone().unwrap();
    assert_eq!(title, "evilname");
}

#[test]
fn a_folder_that_is_too_long_to_be_a_path_makes_a_quick_chat_and_a_partial_list() {
    let state = shell();
    let index = SessionIndex::from_read(read(vec![row("a", &"/".repeat(5_000), 1)]));
    assert_eq!(index.load(), IndexLoad::Partial);
    assert_eq!(index.rows()[0].folder, "");
    let groups = index.groups(&state, &[], &[]).unwrap().groups;
    assert_eq!(groups.last().unwrap().key, TaskGroupKey::QuickChats);
}

#[test]
fn the_index_groups_by_folder_newest_first_and_unknown_folders_are_quick_chats() {
    let state = shell();
    let index = SessionIndex::from_read(read(vec![
        row("old", "/a", 1),
        row("new", "/a/", 9),
        row("q", "/elsewhere", 5),
    ]));
    let groups = index.groups(&state, &[], &[]).unwrap().groups;
    assert_eq!(groups.len(), 2);
    let first: Vec<_> = groups[0].rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(first, ["new", "old"]);
    assert_eq!(groups[1].key, TaskGroupKey::QuickChats);
    assert_eq!(groups[1].rows[0].id, "q");
}

#[test]
fn an_open_task_the_index_lists_takes_the_windows_state_and_keeps_the_indexs_time() {
    let mut listed = row("a", "/a", 7);
    listed.name = Some("From the index".into());
    let index = SessionIndex::from_read(read(vec![listed, row("b", "/a", 3)]));
    let open = RawTaskRow {
        id: "a".into(),
        name: Some("Window title".into()),
        folder: "/w".into(),
        live: true,
        busy: true,
        started: true,
        ..RawTaskRow::default()
    };
    let merged = index.merged(std::slice::from_ref(&open));
    assert_eq!(ids(&merged), ["a", "b"], "no duplicate");
    let a = &merged[0];
    assert!(a.live && a.busy);
    assert_eq!(a.folder, "/a", "the index's folder wins");
    assert_eq!(a.last_activity_ms, Some(7));
    assert_eq!(a.name.as_deref(), Some("From the index"));
    // The index has no name: the window's fills in.
    let nameless = SessionIndex::from_read(read(vec![row("a", "/a", 7)]));
    assert_eq!(
        nameless.merged(&[open])[0].name.as_deref(),
        Some("Window title")
    );
}

#[test]
fn an_open_task_the_index_does_not_list_yet_is_a_row_of_its_own_and_waiting_shows() {
    let state = shell();
    let index = SessionIndex::from_read(read(vec![row("a", "/a", 7)]));
    let fresh = RawTaskRow {
        id: "fresh".into(),
        folder: "/a".into(),
        live: true,
        started: true,
        ..RawTaskRow::default()
    };
    let groups = index
        .groups(&state, &[fresh], &["fresh".to_owned()])
        .unwrap()
        .groups;
    let rows: Vec<_> = groups.iter().flat_map(|g| &g.rows).collect();
    assert_eq!(rows.len(), 2);
    let fresh = rows.iter().find(|r| r.id == "fresh").unwrap();
    assert_eq!(fresh.phase(), Phase::WaitingApproval);
    assert_eq!(fresh.last_activity_ms, None, "no time is made up");
}

#[test]
fn an_open_task_with_a_bad_id_is_not_overlaid() {
    let index = SessionIndex::from_read(read(vec![row("a", "/a", 7)]));
    let bad = RawTaskRow {
        id: "a b".into(),
        ..RawTaskRow::default()
    };
    assert_eq!(ids(&index.merged(&[bad])), ["a"]);
}

#[test]
fn only_a_listed_row_that_is_not_live_wants_a_resume() {
    let mut live = row("live-1", "/w/a", 5);
    live.live = true;
    let index = SessionIndex::from_read(read(vec![row("past-1", "/w/a", 9), live]));
    assert!(index.wants_resume("past-1"));
    assert!(
        !index.wants_resume("live-1"),
        "a live session is not asked again"
    );
    assert!(
        !index.wants_resume("nowhere"),
        "an id nobody listed is not asked about"
    );
    // A list nobody read or could not read has no rows to say a session is past.
    assert!(!SessionIndex::unknown().wants_resume("past-1"));
    assert!(!SessionIndex::unreachable().wants_resume("past-1"));
}

fn two_folders() -> ShellState {
    let mut s = shell();
    s.apply(Action::AddFolder {
        name: "B".into(),
        path: "/b".into(),
    });
    s
}

#[test]
fn a_list_read_whole_comes_with_no_note_and_a_partial_one_always_with_its_note() {
    let state = shell();
    let whole = SessionIndex::from_read(read(vec![row("a", "/a", 2)]));
    assert_eq!(whole.groups(&state, &[], &[]).unwrap().note, None);
    let cut = SessionIndex::from_read(IndexRead {
        more: true,
        ..read(vec![row("a", "/a", 2)])
    });
    let got = cut.groups(&state, &[], &[]).unwrap();
    assert_eq!(got.note, Some(ListNote::Partial));
    assert_eq!(got.groups.iter().map(|g| g.count()).sum::<usize>(), 1);
    // A refusal on this side says it too, and an open task changes nothing.
    let refused = SessionIndex::from_read(read(vec![row("a b", "/a", 2), row("ok", "/a", 1)]));
    let open = [row("ok", "/a", 1)];
    assert_eq!(
        refused.groups(&state, &open, &[]).unwrap().note,
        Some(ListNote::Partial)
    );
}

#[test]
fn a_list_nobody_read_with_a_task_open_lists_that_task_alone_and_says_so() {
    let state = two_folders();
    let open = [row("open-1", "/b", 5)];
    for index in [SessionIndex::unknown(), SessionIndex::unreachable()] {
        let got = index.groups(&state, &open, &[]).expect("a task is open");
        assert_eq!(got.note, Some(ListNote::OnlyOpen));
        // No header for a folder that has no task: it would read "no tasks".
        assert_eq!(got.groups.len(), 1, "{:?}", got.groups);
        assert_eq!(got.groups[0].key, TaskGroupKey::Folder(state.folders[1].id));
        assert_eq!(got.groups[0].rows[0].id, "open-1");
    }
}

#[test]
fn open_tasks_that_cannot_be_rows_leave_a_list_nobody_read_unknown() {
    let bad = RawTaskRow {
        id: "a b".into(),
        ..RawTaskRow::default()
    };
    let got = SessionIndex::unreachable().groups(&shell(), &[bad], &[]);
    assert_eq!(got, None, "not an empty list, not a group with no row");
}

#[test]
fn the_words_of_a_note_are_the_string_tables() {
    assert_eq!(
        strings::list_note(ListNote::OnlyOpen),
        strings::SIDEBAR_NOTE_ONLY_OPEN
    );
    assert_eq!(
        strings::list_note(ListNote::Partial),
        strings::SIDEBAR_NOTE_PARTIAL
    );
    assert_ne!(
        strings::SIDEBAR_NOTE_ONLY_OPEN,
        strings::SIDEBAR_NOTE_PARTIAL
    );
}
