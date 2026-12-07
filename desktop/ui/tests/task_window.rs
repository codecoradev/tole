//! The transcript list of a task: only the rows near the screen are built, the
//! measured heights go back to the driver, a running task stays at its end
//! until the owner scrolls up ("Jump to latest" then appears), and the text
//! being read stays where it is while rows above it change height.

mod common;
mod task_support;

use common::{press, settle};
use task_support::*;
use tole_desktop_model::task::{TaskCall, TaskEvent, UserKind};
use tole_rune_ui::task::fixtures::{long, Script};
use tole_rune_ui::task::keys;

/// More words for a running task: `n` prompts, numbered from `from`.
fn more(from: u64, n: u64) -> Vec<TaskEvent> {
    (from..from + n)
        .map(|seq| TaskEvent::UserMessage {
            seq,
            text: format!("A later question number {seq}"),
            images: 0,
            kind: UserKind::Prompt,
        })
        .collect()
}

/// The list shows its end. A list that was moved while its rows were still
/// being measured may be a few pixels past it: the toolkit takes it back to the
/// end it knows at its next scroll step.
fn at_end(rt: &rune::Runtime<common::App>) -> bool {
    offset(rt, ID) >= max_offset(rt, ID) - 2.0
}

fn grow(rt: &mut rune::Runtime<common::App>, events: Vec<TaskEvent>) {
    let task = &mut rt.state.shell.task;
    task.sim_mut(ID).expect("a simulated task").feed(events);
    task.refresh(ID);
    rt.invalidate();
    settle(rt);
}

#[test]
fn a_two_thousand_row_task_builds_only_the_rows_near_the_screen() {
    let rt = open(shell_one(long(1_000).sim(false)));
    let v = view(&rt, ID);
    assert_eq!(v.total_rows, 2_000);
    let built = keyed(&rt, "task-row-").len();
    assert_eq!(built, v.rows.len(), "one element per row of the window");
    assert!(
        (1..60).contains(&built),
        "{built} rows built for a screen of rows"
    );
    assert_eq!(v.window.end, 2_000, "a list opens at its end");
    assert!(v.window.before > 10_000.0, "padding stands in for the rest");
    let content = rect(&rt, &keys::content(ID));
    assert!(
        content[3] > 20_000.0,
        "the content is as tall as all the rows: {}",
        content[3]
    );
}

#[test]
fn the_viewport_and_the_measured_heights_go_back_to_the_driver() {
    let mut sim = long(300).sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    let calls = drive(&mut rt, ID, &mut sim);
    let viewport = calls
        .iter()
        .filter_map(|c| match c {
            TaskCall::Viewport { height, .. } => Some(*height),
            _ => None,
        })
        .next_back()
        .expect("the viewport was given");
    assert!((viewport - rect(&rt, &keys::transcript(ID))[3]).abs() < 0.01);
    let heights: Vec<(usize, f32)> = calls
        .iter()
        .flat_map(|c| match c {
            TaskCall::Heights(h) => h.clone(),
            _ => Vec::new(),
        })
        .collect();
    assert!(!heights.is_empty(), "the measured heights were given");
    assert!(heights.iter().all(|(_, h)| *h > 0.0 && h.is_finite()));
    // A row that is still built: the height given for it is the one drawn.
    let (row, given) = heights
        .iter()
        .rev()
        .find(|(r, _)| element(&rt, &keys::row(*r)).is_some())
        .copied()
        .expect("a built row has a height given");
    let drawn = rect(&rt, &keys::row(row))[3];
    assert!((drawn - given).abs() < 1.0, "{drawn} drawn, {given} given");
    // The driver now builds the window for that viewport.
    let v = sim.view();
    assert!(v.window.end - v.window.start < 40, "{:?}", v.window);
    // The same frame says nothing again.
    assert!(drive(&mut rt, ID, &mut sim).is_empty());
}

#[test]
fn a_running_task_stays_at_its_end_until_the_owner_scrolls_up_and_jump_returns() {
    let mut rt = open(shell_one(long(30).busy(true).sim(false)));
    assert!(page(&rt).following(ID) && !page(&rt).away(ID));
    assert!(at_end(&rt));
    grow(&mut rt, more(10_000, 3));
    assert!(
        at_end(&rt),
        "the list follows the end as it grows: {} of {}",
        offset(&rt, ID),
        max_offset(&rt, ID)
    );
    let tree = common::Tree::of(&rt);
    assert!(tree.key(keys::JUMP).is_none(), "nothing to jump to yet");

    // The owner scrolls up: the list stays, and offers the way back.
    rt.wheel(800.0, 350.0, 400.0);
    settle(&mut rt);
    let stayed = offset(&rt, ID);
    assert!(stayed < max_offset(&rt, ID) - 100.0);
    assert!(!page(&rt).following(ID) && page(&rt).away(ID));
    assert!(common::Tree::of(&rt).key(keys::JUMP).is_some());
    grow(&mut rt, more(20_000, 3));
    assert!(
        (offset(&rt, ID) - stayed).abs() < 2.0,
        "new words do not pull the list away from what is being read"
    );
    assert!(common::Tree::of(&rt).key(keys::JUMP).is_some());

    // "Jump to latest" goes back to the end and follows again.
    press(&mut rt, keys::JUMP);
    assert!(page(&rt).following(ID) && !page(&rt).away(ID));
    assert!(at_end(&rt));
    assert!(common::Tree::of(&rt).key(keys::JUMP).is_none());
}

#[test]
fn the_text_being_read_stays_when_a_row_above_it_changes_height() {
    let mut script = Script::new().said(&"a long first prompt\n".repeat(12));
    for n in 0..3 {
        script = script.tool("read_file", &format!("inbox/{n}.txt"), Some(true));
    }
    for n in 0..14 {
        script = script
            .said(&format!("question {n}"))
            .answer(&format!("answer {n}\n\nwith a second paragraph"));
    }
    let mut rt = open(shell_one(script.busy(false).sim(false)));
    let top = max_offset(&rt, ID);
    assert!(top > 800.0, "a task taller than its screen: {top}");
    // To the top of the task, then down until the group at row 1 is just
    // above the screen, the rows below it in view.
    rt.wheel(800.0, 350.0, 20_000.0);
    settle(&mut rt);
    let (group, screen) = (rect(&rt, &keys::row(1)), rect(&rt, &keys::transcript(ID)));
    rt.wheel(800.0, 350.0, -(group[1] + group[3] - screen[1] + 30.0));
    settle(&mut rt);
    let viewport = rect(&rt, &keys::transcript(ID));
    let first = keyed(&rt, "task-row-")
        .into_iter()
        .map(|k| (k.clone(), rect(&rt, &k)))
        .find(|(_, r)| r[1] > viewport[1] + 4.0)
        .expect("a row in view");
    let before = first.1[1];
    // The group at row 1 is above the screen: opening it adds height there.
    let above = rect(&rt, &keys::row(1));
    assert!(
        above[1] + above[3] < viewport[1],
        "row 1 is above the screen"
    );
    let content_before = rect(&rt, &keys::content(ID))[3];
    rt.state.shell.task.toggle_group(ID, 1);
    rt.invalidate();
    // The group opens over a moment: the rows below it move while it does.
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rect(&rt, &keys::content(ID))[3] > content_before + 40.0,
        "the group opened"
    );
    let after = rect(&rt, &first.0)[1];
    assert!(
        (after - before).abs() < 2.0,
        "the row in view moved from {before} to {after}"
    );
}

#[test]
fn a_streaming_two_thousand_row_task_keeps_its_end_and_builds_few_rows() {
    // The R3 case of the gate harness (`task_r3`), without the clock: a row a
    // frame onto a task of 2,000 rows.
    let mut rt = open(shell_one(long(1_000).busy(true).sim(false)));
    for i in 0..90u64 {
        let task = &mut rt.state.shell.task;
        task.sim_mut(ID)
            .expect("a simulated task")
            .feed(more(1_000_000 + i, 1));
        task.refresh(ID);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(view(&rt, ID).total_rows, 2_090);
    assert!(page(&rt).following(ID));
    assert!(
        at_end(&rt),
        "{} of {}",
        offset(&rt, ID),
        max_offset(&rt, ID)
    );
    assert!(keyed(&rt, "task-row-").len() < 60);
}
