//! Tests of what a driver tells the panel: the prompts and the file changes
//! read from a transcript, their bounds, and how the panel takes a feed.

use super::*;
use crate::is_hidden_char;
use crate::strings::panel as words;

fn said(seq: u64, text: &str) -> TaskEvent {
    TaskEvent::UserMessage {
        seq,
        text: text.into(),
        images: 0,
        kind: UserKind::Prompt,
    }
}

/// A call of `tool` on `target` that settled (`ok`), with entries `seq` and
/// `seq + 1`.
fn call(seq: u64, tool: &str, target: Option<&str>, ok: bool) -> [TaskEvent; 2] {
    let id = format!("e{seq}");
    [
        TaskEvent::ToolIntent {
            seq,
            id: id.clone(),
            tool: tool.into(),
            target: target.map(str::to_owned),
        },
        TaskEvent::ToolSettled {
            seq: seq + 1,
            intent_id: id,
            ok,
        },
    ]
}

fn state(events: impl IntoIterator<Item = TaskEvent>) -> TaskState {
    let mut t = TaskState::new(false);
    t.history_complete = true;
    for e in events {
        t.apply(e);
    }
    t
}

fn feed_of(t: &TaskState) -> PanelFeed {
    PanelFeed::of_transcript(&t.transcript, t.history_complete)
}

#[test]
fn prompts_come_oldest_first_by_row_and_a_note_to_a_running_turn_is_not_one() {
    let t = state([
        said(1, "first"),
        TaskEvent::UserMessage {
            seq: 2,
            text: "a note".into(),
            images: 0,
            kind: UserKind::Steer,
        },
        said(3, "second"),
    ]);
    let feed = feed_of(&t);
    let got: Vec<_> = feed
        .history
        .iter()
        .map(|h| (h.seq, h.text.as_str()))
        .collect();
    assert_eq!(got, [(0, "first"), (2, "second")], "rows of the transcript");
    assert!(feed.complete && !feed.history_cut);
    assert_eq!(feed.files, None, "a transcript knows no file listing");
    assert_eq!(feed.usage, None, "and no usage");
}

#[test]
fn a_file_the_session_changed_is_listed_once_with_its_latest_action_newest_first() {
    let mut events = vec![said(1, "go")];
    events.extend(call(2, "write_file", Some("a.md"), true));
    events.extend(call(4, "edit_file", Some("b.md"), true));
    events.extend(call(6, "edit_file", Some("a.md"), true));
    events.extend(call(8, "delete_file", Some("c.md"), true));
    let feed = feed_of(&state(events));
    let got: Vec<_> = feed
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.action.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("c.md", words::ACTION_DELETED),
            ("a.md", words::ACTION_EDITED),
            ("b.md", words::ACTION_EDITED),
        ]
    );
    assert_eq!(feed.changes_other, 0);
}

#[test]
fn only_a_change_that_went_through_is_a_changed_file_and_the_rest_is_counted_not_listed() {
    let mut events = vec![said(1, "go")];
    events.extend(call(2, "write_file", Some("failed.md"), false));
    events.extend(call(4, "read_file", Some("read.md"), true));
    events.extend(call(6, "run_command", Some("rm -rf x"), true));
    events.extend(call(8, "mcp_thing", Some("https://x.test/p"), true));
    // A write that never settled: not known to have happened.
    events.push(TaskEvent::ToolIntent {
        seq: 10,
        id: "e10".into(),
        tool: "write_file".into(),
        target: Some("running.md".into()),
    });
    let feed = feed_of(&state(events));
    assert!(feed.changes.is_empty(), "{:?}", feed.changes);
    assert_eq!(feed.changes_other, 2, "the program and the tool, no more");
}

#[test]
fn the_lists_are_bounded_to_the_latest_rows_and_say_they_were_cut() {
    let mut events = Vec::new();
    for n in 0..(MAX_HISTORY_ROWS as u64 * 3) {
        events.push(said(n * 10 + 1, &format!("prompt {n}")));
        events.extend(call(
            n * 10 + 2,
            "write_file",
            Some(&format!("f{n}.md")),
            true,
        ));
    }
    let feed = feed_of(&state(events));
    assert_eq!(feed.history.len(), MAX_HISTORY_ROWS);
    assert!(feed.history_cut);
    assert_eq!(
        feed.history.last().map(|h| h.text.as_str()),
        Some("prompt 599"),
        "the latest are kept"
    );
    assert_eq!(feed.history[0].text, "prompt 400");
    assert_eq!(feed.changes.len(), MAX_CHANGE_ROWS);
    assert!(feed.changes_cut);
    assert_eq!(
        feed.changes[0].path, "f599.md",
        "the latest change is first"
    );
    let mut panel = TaskPanel::default();
    panel.adopt(&feed, false);
    assert_eq!(
        panel.partial(PanelTab::History),
        Some(Partial::Cut(MAX_HISTORY_ROWS))
    );
    assert_eq!(
        words::partial_text(Partial::Cut(MAX_HISTORY_ROWS)),
        "Partial: showing the latest 200"
    );
}

#[test]
fn a_prompt_the_size_of_a_book_is_read_only_as_far_as_the_panel_draws() {
    let book = "word ".repeat(200_000);
    let feed = feed_of(&state([said(1, &book)]));
    assert!(feed.history[0].text.chars().count() < MAX_HISTORY_CHARS * 5);
    let mut panel = TaskPanel::default();
    panel.adopt(&feed, false);
    assert_eq!(panel.history()[0].text.chars().count(), MAX_HISTORY_CHARS);
    assert!(panel.history()[0].text.ends_with('\u{2026}'));
}

#[test]
fn hostile_prompts_and_paths_are_clean_when_the_panel_holds_them() {
    let hostile = "a\u{202E}b\u{200B}c\nd\te\u{1b}[31mf\u{2028}g\u{FEFF}h\u{E0041}";
    let mut events = vec![said(1, hostile)];
    events.extend(call(2, "write_file", Some(hostile), true));
    let feed = feed_of(&state(events));
    let mut panel = TaskPanel::default();
    panel.adopt(&feed, false);
    let texts = panel
        .history()
        .iter()
        .map(|h| h.text.as_str())
        .chain(panel.changes().iter().map(|c| c.path.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(texts.len(), 2);
    for text in texts {
        assert!(!text.is_empty());
        assert!(!text.chars().any(is_hidden_char), "{text:?}");
    }
    // A feed built by hand (a driver of another make) is cleaned the same way.
    let by_hand = PanelFeed {
        history: vec![PanelHistoryEntry {
            seq: 0,
            text: hostile.into(),
        }],
        changes: vec![PanelChange {
            path: hostile.into(),
            action: hostile.into(),
        }],
        complete: true,
        ..PanelFeed::default()
    };
    let mut other = TaskPanel::default();
    other.adopt(&by_hand, false);
    assert!(!other.history()[0].text.chars().any(is_hidden_char));
    assert!(!other.changes()[0].path.chars().any(is_hidden_char));
    assert!(!other.changes()[0].action.chars().any(is_hidden_char));
}

#[test]
fn a_task_still_being_read_says_so_instead_of_claiming_nothing_happened() {
    let mut panel = TaskPanel::default();
    // Nothing known of the task yet.
    panel.adopt(&PanelFeed::default(), false);
    for tab in [PanelTab::History, PanelTab::Changes] {
        assert_eq!(panel.body(tab, false), PanelBody::NotRead, "{tab:?}");
    }
    // Its history is on its way, nothing in yet.
    panel.adopt(&PanelFeed::default(), true);
    for tab in [PanelTab::History, PanelTab::Changes] {
        assert_eq!(panel.body(tab, false), PanelBody::Reading, "{tab:?}");
    }
    // The first pages are in: rows, with the note that more may come.
    let first = feed_of(&{
        let mut t = state([said(1, "go")]);
        t.history_complete = false;
        t
    });
    panel.adopt(&first, true);
    assert_eq!(panel.body(PanelTab::History, false), PanelBody::Rows);
    assert_eq!(panel.partial(PanelTab::History), Some(Partial::Reading));
    // Read to the end with no change: now it is empty, and says so as empty.
    let done = feed_of(&state([said(1, "go")]));
    panel.adopt(&done, false);
    assert_eq!(panel.body(PanelTab::Changes, false), PanelBody::Empty);
    assert_eq!(panel.partial(PanelTab::Changes), None);
    assert_eq!(panel.body(PanelTab::History, false), PanelBody::Rows);
}

#[test]
fn a_history_read_that_gave_up_says_stopped_not_still_reading() {
    let incomplete = |events: Vec<TaskEvent>| {
        let mut t = state(events);
        t.history_complete = false;
        PanelFeed {
            gave_up: true,
            ..feed_of(&t)
        }
    };
    let mut panel = TaskPanel::default();
    // Rows read before it gave up: they are all there will be.
    panel.adopt(&incomplete(vec![said(1, "go")]), false);
    for tab in [PanelTab::History, PanelTab::Changes] {
        assert_eq!(panel.partial(tab), Some(Partial::Stopped), "{tab:?}");
    }
    assert_eq!(panel.body(PanelTab::History, false), PanelBody::Rows);
    assert_eq!(
        words::partial_text(Partial::Stopped),
        words::PARTIAL_STOPPED,
        "its own words, not the reading ones"
    );
    assert_ne!(words::PARTIAL_STOPPED, words::PARTIAL_READING);
    // Nothing read at all: not 'not read yet', not 'nothing here'.
    let mut none = TaskPanel::default();
    none.adopt(&incomplete(vec![]), false);
    assert_eq!(
        none.body(PanelTab::History, false),
        PanelBody::Failed(words::STOPPED.to_owned())
    );
    assert_eq!(
        none.body(PanelTab::Changes, false),
        PanelBody::Failed(words::STOPPED.to_owned())
    );
    // A task that is only being read is still "reading".
    let mut reading = TaskPanel::default();
    reading.adopt(
        &PanelFeed {
            gave_up: false,
            ..incomplete(vec![said(1, "go")])
        },
        true,
    );
    assert_eq!(reading.partial(PanelTab::History), Some(Partial::Reading));
}

#[test]
fn files_the_serve_cannot_list_are_unavailable_never_an_empty_folder() {
    let mut panel = TaskPanel::default();
    panel.adopt(&feed_of(&state([said(1, "go")])), false);
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Unavailable);
    assert_eq!(
        panel.body(PanelTab::Files, true),
        PanelBody::Unavailable,
        "a call out does not turn it into a read"
    );
    assert!(!panel.files_controls(), "nothing to search or sort");
    // A listing, when a serve gives one, replaces it and brings the controls.
    let listed = PanelFeed {
        files: Some(vec![
            PanelFile {
                path: "b.md".into(),
                bytes: Some(1),
                time_ms: Some(2),
            },
            PanelFile {
                path: "a.md".into(),
                bytes: None,
                time_ms: None,
            },
        ]),
        complete: true,
        ..PanelFeed::default()
    };
    panel.adopt(&listed, false);
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Rows);
    assert!(panel.files_controls());
    // Its owner's search survives the next, identical feed and a new one.
    panel.set_files_search("a.");
    panel.adopt(&listed, false);
    assert_eq!(panel.files().len(), 1);
    let mut changed = listed.clone();
    changed.complete = false;
    panel.adopt(&changed, false);
    assert_eq!(panel.files_search(), "a.");
}

#[test]
fn usage_is_not_read_until_the_driver_has_it_and_a_loss_of_it_goes_back_to_not_read() {
    let mut panel = TaskPanel::default();
    let mut feed = feed_of(&state([said(1, "go")]));
    panel.adopt(&feed, false);
    assert_eq!(panel.body(PanelTab::Usage, false), PanelBody::NotRead);
    assert_eq!(panel.usage(), None);
    feed.usage = Some(PanelUsage {
        prompt_tokens: Some(1_250),
        context_permille: Some(480),
        ..PanelUsage::default()
    });
    panel.adopt(&feed, false);
    assert_eq!(panel.body(PanelTab::Usage, false), PanelBody::Rows);
    assert_eq!(panel.usage().and_then(|u| u.prompt_tokens), Some(1_250));
    feed.usage = None; // a new driver that has not read it
    panel.adopt(&feed, false);
    assert_eq!(panel.body(PanelTab::Usage, false), PanelBody::NotRead);
}

#[test]
fn the_owners_choices_survive_every_feed() {
    let mut panel = TaskPanel::default();
    panel.select(PanelTab::History);
    panel.toggle_open();
    panel.set_files_sort(FilesSort::Path);
    let mut events = vec![said(1, "go")];
    panel.adopt(&feed_of(&state(events.clone())), false);
    events.push(said(3, "more"));
    panel.adopt(&feed_of(&state(events)), false);
    assert_eq!(panel.selected(), PanelTab::History);
    assert!(!panel.is_open());
    assert_eq!(panel.files_sort(), FilesSort::Path);
    assert_eq!(panel.history().len(), 2);
    assert_eq!(panel.history_summary(), "2 prompts");
}

#[test]
fn words_for_tokens_cost_and_the_other_changes() {
    assert_eq!(words::tokens_text(0), "0 tokens");
    assert_eq!(words::tokens_text(999), "999 tokens");
    assert_eq!(words::tokens_text(1_250), "1,250 tokens");
    assert_eq!(words::tokens_text(1_234_567), "1,234,567 tokens");
    assert_eq!(words::cost_text(12_345), "$0.0123");
    assert_eq!(words::cost_text(0), "$0.0000");
    assert_eq!(words::cost_text(1_500_000), "$1.5000");
    assert_eq!(words::cost_text(u64::MAX).chars().next(), Some('$'));
    assert!(words::changes_other_text(1).starts_with("1 other change was"));
    assert!(words::changes_other_text(3).starts_with("3 other changes were"));
    assert_eq!(words::history_summary(1), "1 prompt");
}

#[test]
fn the_usage_lines_say_not_reported_for_what_is_unknown_never_zero() {
    let none = words::usage_lines(&PanelUsage::default());
    assert!(
        none.iter().all(|(_, v)| v == words::NOT_REPORTED),
        "{none:?}"
    );
    let some = words::usage_lines(&PanelUsage {
        prompt_tokens: Some(1_250),
        completion_tokens: Some(0),
        context_permille: Some(481),
        cost_micros: Some(12_345),
    });
    let got: Vec<_> = some.iter().map(|(_, v)| v.as_str()).collect();
    assert_eq!(got, ["1,250 tokens", "0 tokens", "48%", "$0.0123"]);
    let labels: Vec<_> = some.iter().map(|(l, _)| *l).collect();
    assert_eq!(labels.len(), 4);
    assert!(labels.iter().all(|l| !l.is_empty()));
}

#[test]
fn sizes_read_in_the_unit_that_fits() {
    assert_eq!(words::bytes_text(0), "0 B");
    assert_eq!(words::bytes_text(999), "999 B");
    assert_eq!(words::bytes_text(1_000), "1.0 kB");
    assert_eq!(words::bytes_text(1_950), "2.0 kB");
    assert_eq!(words::bytes_text(1_500_000), "1.5 MB");
    assert!(words::bytes_text(u64::MAX).ends_with("GB"));
}

#[test]
fn a_feed_larger_than_the_bounds_is_cut_by_the_panel_itself_and_says_so() {
    let many = 5_000;
    let feed = PanelFeed {
        history: (0..many as u64)
            .map(|seq| PanelHistoryEntry {
                seq,
                text: format!("prompt {seq}"),
            })
            .collect(),
        changes: (0..many)
            .map(|i| PanelChange {
                path: format!("f{i}.txt"),
                action: "edited".into(),
            })
            .collect(),
        files: Some(
            (0..many)
                .map(|i| PanelFile {
                    path: format!("f{i}"),
                    bytes: None,
                    time_ms: None,
                })
                .collect(),
        ),
        complete: true,
        ..PanelFeed::default()
    };
    let mut panel = TaskPanel::default();
    panel.adopt(&feed, false);
    assert_eq!(panel.history().len(), MAX_HISTORY_ROWS);
    assert_eq!(
        panel.history().last().map(|h| h.seq),
        Some(many as u64 - 1),
        "the latest prompts are kept"
    );
    assert_eq!(panel.changes().len(), MAX_CHANGE_ROWS);
    assert_eq!(panel.changes()[0].path, "f0.txt", "latest change first");
    assert_eq!(panel.files().len(), MAX_FILE_ROWS);
    assert_eq!(
        panel.partial(PanelTab::Files),
        Some(Partial::Cut(MAX_FILE_ROWS))
    );
    assert_eq!(
        panel.partial(PanelTab::History),
        Some(Partial::Cut(MAX_HISTORY_ROWS))
    );
    assert_eq!(
        panel.partial(PanelTab::Changes),
        Some(Partial::Cut(MAX_CHANGE_ROWS))
    );
}

#[test]
fn a_task_that_only_ran_programs_has_something_to_say_not_an_empty_tab() {
    let mut events = vec![said(1, "go")];
    events.extend(call(2, "run_command", Some("rm -rf x"), true));
    let mut panel = TaskPanel::default();
    panel.adopt(&feed_of(&state(events)), false);
    assert!(panel.changes().is_empty());
    assert_eq!(panel.changes_other(), 1);
    assert_eq!(
        panel.body(PanelTab::Changes, false),
        PanelBody::Rows,
        "the count is the tab; it is not 'nothing here yet'"
    );
    // A task that changed nothing is empty, and a failed read stays failed.
    let mut quiet = TaskPanel::default();
    quiet.adopt(&feed_of(&state([said(1, "go")])), false);
    assert_eq!(quiet.body(PanelTab::Changes, false), PanelBody::Empty);
}

#[test]
fn a_name_or_prompt_that_cleans_to_nothing_is_a_word_never_a_blank_row() {
    let marks = "\u{2800}\u{3164}\u{200b}";
    let mut panel = TaskPanel::default();
    let mut feed = feed_of(&state(vec![said(1, marks)]));
    feed.changes = vec![PanelChange {
        path: marks.into(),
        action: "edited".into(),
    }];
    feed.files = Some(vec![PanelFile {
        path: marks.into(),
        bytes: None,
        time_ms: None,
    }]);
    panel.adopt(&feed, false);
    assert_eq!(panel.changes()[0].path, words::UNNAMED_FILE);
    assert_eq!(panel.history()[0].text, words::UNNAMED_PROMPT);
    assert_eq!(panel.files()[0].path, words::UNNAMED_FILE);
}
