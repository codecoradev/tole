//! The Done moment: when it is there, what it says, and what it does not
//! claim.

use super::*;
use crate::plain::is_hidden_char;
use crate::strings::done as words;
use crate::task::{TaskEvent, TaskState, UserKind, Viewport};
use crate::tokens::Tone;

const VP: Viewport = Viewport {
    scroll_top: 0.0,
    height: 4_000.0,
    overscan: 0.0,
};

fn asked() -> TaskEvent {
    TaskEvent::UserMessage {
        seq: 1,
        text: "tidy my reports".into(),
        images: 0,
        kind: UserKind::Prompt,
    }
}

fn call(seq: u64, tool: &str, target: &str, ok: bool) -> [TaskEvent; 2] {
    let id = format!("e{seq}");
    [
        TaskEvent::ToolIntent {
            seq,
            id: id.clone(),
            tool: tool.into(),
            target: Some(target.into()),
        },
        TaskEvent::ToolSettled {
            seq: seq + 1,
            intent_id: id,
            ok,
        },
    ]
}

fn answer(seq: u64) -> TaskEvent {
    TaskEvent::AnswerEntry {
        seq,
        text: "All finished.".into(),
    }
}

/// A task that ran `events`, its view and the panel that took it.
fn shown(events: Vec<TaskEvent>, look_only: bool, complete: bool) -> (TaskView, TaskPanel) {
    let mut task = TaskState::new(look_only);
    task.history_complete = complete;
    task.run.prompt_sent();
    for e in events {
        task.apply(e);
    }
    let view = TaskView::of_state(&task, VP, 1);
    let mut panel = TaskPanel::default();
    panel.adopt(&view.panel, view.loading);
    (view, panel)
}

fn writes(files: &[&str]) -> Vec<TaskEvent> {
    let mut events = vec![asked()];
    for (n, f) in files.iter().enumerate() {
        events.extend(call(10 + 2 * n as u64, "write_file", f, true));
    }
    events.push(answer(900));
    events
}

fn done(events: Vec<TaskEvent>) -> TaskDone {
    let (view, panel) = shown(events, false, true);
    TaskDone::of(&view, &panel).expect("a Done moment")
}

#[test]
fn a_file_written_is_saved_by_name_and_folder_and_nothing_else_changed() {
    let d = done(writes(&["Documents/Reports/Weekly report.txt"]));
    assert_eq!(d.assurance, Assurance::ListComplete);
    assert_eq!(d.summary, "Tole saved 1 file and changed nothing else.");
    assert_eq!(d.files.len(), 1);
    assert_eq!(d.files[0].name, "Weekly report.txt");
    assert_eq!(d.files[0].place.as_deref(), Some("Documents / Reports"));
    assert_eq!(d.files[0].line(), "Saved in Documents / Reports");
    assert_eq!(d.more, 0);
    assert!(d.notes.is_empty());
    assert_eq!(d.tone(), Tone::Good);
    // A list of what was written proves what was written, not that nothing
    // was lost: it never says "safe".
    assert_eq!(d.safe, None);
}

#[test]
fn a_task_that_changed_nothing_says_the_work_is_safe_only_when_the_whole_history_is_read() {
    let events = vec![asked(), answer(5)];
    let (view, panel) = shown(events.clone(), false, true);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!(d.assurance, Assurance::NothingChanged);
    assert_eq!(d.safe, Some(words::SAFE_NOTHING_CHANGED));
    assert!(d.files.is_empty() && d.details.len() == 1);
    // The history given up on: the same task is not vouched for.
    let (mut view, _) = shown(events, false, false);
    view.panel.gave_up = true;
    let mut panel = TaskPanel::default();
    panel.adopt(&view.panel, view.loading);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!(d.assurance, Assurance::Unsure);
    assert_eq!(d.safe, None);
    assert_eq!(d.notes, [words::NOTE_PARTLY_READ]);
    assert_eq!(d.tone(), Tone::Attention);
}

#[test]
fn a_look_only_task_says_why_it_is_safe() {
    let (view, panel) = shown(vec![asked(), answer(5)], true, true);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!(d.assurance, Assurance::LookOnly);
    assert_eq!(d.safe, Some(words::SAFE_LOOK_ONLY));
    // A look-only task that somehow lists a change claims nothing.
    let (view, panel) = shown(writes(&["a.txt"]), true, true);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!((d.assurance, d.safe), (Assurance::ListComplete, None));
}

#[test]
fn a_program_that_ran_or_a_step_that_did_not_settle_leaves_the_card_unsure_with_a_note() {
    let mut events = writes(&["a.txt"]);
    events.splice(
        events.len() - 1..events.len() - 1,
        call(40, "run_command", "make all", true),
    );
    let d = done(events);
    assert_eq!(d.assurance, Assurance::Unsure);
    assert_eq!(d.safe, None);
    assert!(
        d.summary.ends_with("It may have changed more."),
        "{}",
        d.summary
    );
    assert_eq!(d.notes.len(), 1);
    assert!(d.notes[0].starts_with("1 "), "{:?}", d.notes);

    let mut failed = vec![asked()];
    failed.extend(call(10, "write_file", "b.txt", false));
    failed.push(answer(900));
    let d = done(failed);
    assert_eq!(d.assurance, Assurance::Unsure);
    assert_eq!(d.summary, words::SUMMARY_NOTHING_LISTED);
    assert_eq!(d.notes, [words::NOTE_UNSETTLED]);
}

#[test]
fn each_kind_is_counted_and_a_deleted_file_is_still_told() {
    let mut events = vec![asked()];
    events.extend(call(10, "write_file", "new/a.txt", true));
    events.extend(call(12, "edit_file", "old/b.txt", true));
    events.extend(call(14, "delete_file", "old/c.txt", true));
    events.push(answer(900));
    let d = done(events);
    assert_eq!(
        d.summary,
        "Tole saved 1 file, edited 1 file and deleted 1 file, and changed nothing else."
    );
    // The latest change first.
    let kinds: Vec<_> = d.files.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [DoneKind::Deleted, DoneKind::Edited, DoneKind::Saved]
    );
    assert_eq!(d.files[0].line(), "Deleted from old");
}

#[test]
fn a_long_list_shows_a_few_and_counts_the_rest_and_the_details_are_bounded() {
    let names: Vec<String> = (0..30).map(|i| format!("out/f{i:02}.txt")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let d = done(writes(&refs));
    assert_eq!(d.files.len(), MAX_DONE_FILES);
    assert_eq!(d.more, 30 - MAX_DONE_FILES);
    // The steps, then the latest MAX_DONE_PATHS paths, then the count of the rest.
    assert_eq!(d.details.len(), 1 + MAX_DONE_PATHS + 1);
    assert_eq!(d.details[0].label, words::DETAIL_STEPS);
    assert_eq!(d.details[1].value, "out/f29.txt");
    let last = d.details.last().expect("a row");
    assert_eq!(last.label, words::DETAIL_NOT_SHOWN);
    assert_eq!(last.value, words::more_changes(30 - MAX_DONE_PATHS));
}

#[test]
fn the_moment_waits_for_the_end_of_the_task() {
    // Working: the turn is not over.
    let mut working = writes(&["a.txt"]);
    working.pop();
    working.push(TaskEvent::Ready { busy: true });
    let (view, panel) = shown(working, false, true);
    assert_eq!(TaskDone::of(&view, &panel), None);
    // Ended with no answer (a stopped turn): nothing to be done about.
    let mut stopped = writes(&["a.txt"]);
    stopped.pop();
    stopped.push(TaskEvent::TurnEnded);
    let (view, panel) = shown(stopped, false, true);
    assert_eq!(TaskDone::of(&view, &panel), None);
    // The history is still being read.
    let (view, panel) = shown(writes(&["a.txt"]), false, false);
    assert_eq!(TaskDone::of(&view, &panel), None);
    // Nothing started.
    let (view, panel) = shown(vec![], false, true);
    assert_eq!(TaskDone::of(&view, &panel), None);
    // A past task the serve is asked to open again.
    let (view, panel) = shown(writes(&["a.txt"]), false, true);
    let resuming = view.with_resume(Resume::Resuming);
    assert_eq!(TaskDone::of(&resuming, &panel), None);
    // A request waits for the owner.
    let mut waiting = writes(&["a.txt"]);
    waiting.push(TaskEvent::ApprovalRequested(crate::task::ApprovalInfo {
        id: "a1".into(),
        tool: "write_file".into(),
        summary: None,
    }));
    let (view, panel) = shown(waiting, false, true);
    assert_eq!(TaskDone::of(&view, &panel), None);
}

#[test]
fn nothing_hidden_or_reordering_reaches_a_name_a_folder_or_a_detail() {
    let d = done(writes(&["rep\u{202e}orts/\u{200b}inv\u{1b}[31moice.txt"]));
    let mut texts = vec![d.summary.clone()];
    for f in &d.files {
        texts.extend([f.name.clone(), f.line(), f.label()]);
    }
    texts.extend(d.details.iter().map(|x| x.value.clone()));
    for text in texts {
        assert!(!text.chars().any(is_hidden_char), "{text:?}");
    }
    assert_eq!(d.files[0].place.as_deref(), Some("reports"));
}

#[test]
fn a_name_is_cut_and_the_card_reads_as_one_phrase() {
    let long = format!("a/{}.txt", "x".repeat(300));
    let d = done(writes(&[&long]));
    assert!(d.files[0].name.chars().count() <= MAX_DONE_NAME_CHARS);
    assert!(d.files[0].name.ends_with('\u{2026}'));
    assert!(d.label().starts_with(words::REGION) && d.label().contains(&d.summary));
    assert!(d.has_details());
}

#[test]
fn a_change_the_card_cannot_name_is_never_beside_the_safe_line() {
    // A change row whose action the card does not know: listed as nothing, but
    // the task did change something, so it is neither "nothing changed" nor safe.
    let (mut view, _) = shown(vec![asked(), answer(5)], false, true);
    view.panel.changes.push(PanelChange {
        path: "a.txt".into(),
        action: "renamed".into(),
    });
    let mut panel = TaskPanel::default();
    panel.adopt(&view.panel, view.loading);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!(d.assurance, Assurance::Unsure);
    assert_eq!(d.safe, None);
    assert_ne!(d.summary, words::SUMMARY_NOTHING_CHANGED);
    // The same in a look-only task.
    let (mut view, _) = shown(vec![asked(), answer(5)], true, true);
    view.panel.changes.push(PanelChange {
        path: "a.txt".into(),
        action: "renamed".into(),
    });
    let mut panel = TaskPanel::default();
    panel.adopt(&view.panel, view.loading);
    let d = TaskDone::of(&view, &panel).expect("done");
    assert_eq!((d.assurance, d.safe), (Assurance::Unsure, None));
}
