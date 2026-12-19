//! A view build makes the Tab order once, however many tasks there are.
//!
//! The index of a control is its place in `focus::order`, and the order holds
//! one stop per row. If each row asked for the order itself, a window of N
//! tasks would make it N times and cost N times N. These tests count the
//! orders a build makes (`focus::orders_made`) and compare the indexes the
//! views drew with the model's order, so they do not depend on the clock.

mod common;

use common::{runtime, Tree};
use tole_desktop_model::{Action, ConnectionStatus, RawTaskRow, ShellState};
use tole_rune_ui::fixtures::SAMPLE_NOW_MS;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::{shell, Build, ShellModel};

const ROWS: usize = 2_000;

/// A connected shell on the sample folders with `rows` tasks in them.
fn crowded(rows: usize) -> ShellModel {
    let mut m = ShellModel::new(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m.now_ms = SAMPLE_NOW_MS;
    let folders = m.state.folders.clone();
    let rows: Vec<RawTaskRow> = (0..rows)
        .map(|n| RawTaskRow {
            id: format!("crowd-{n}"),
            name: Some(format!("Task {n}")),
            folder: folders[n % folders.len()].path.clone(),
            last_activity_ms: Some(SAMPLE_NOW_MS - n as u64 * 1_000),
            started: true,
            ..RawTaskRow::default()
        })
        .collect();
    m.groups = Some(m.state.task_groups(&rows, &[]));
    m
}

#[test]
fn building_a_window_of_two_thousand_rows_makes_the_order_once() {
    let m = crowded(ROWS);
    let rows: usize = m.sidebar_view().groups.iter().map(|g| g.rows.len()).sum();
    assert_eq!(rows, ROWS);
    let before = focus::orders_made();
    let _ = shell::shell::<common::App>(&m);
    assert_eq!(
        focus::orders_made() - before,
        1,
        "one order for the whole build, not one per control"
    );
    // The same holds for the shell with a body of the host's own.
    let before = focus::orders_made();
    let _ = shell::with_body::<common::App>(&m, rune::el());
    assert_eq!(focus::orders_made() - before, 1);
}

#[test]
fn every_stop_gets_its_place_in_the_models_order() {
    let m = crowded(ROWS);
    let order = focus::order(&m);
    assert!(order.len() > ROWS, "a stop per row at least");
    let before = focus::orders_made();
    let build = Build::new(&m);
    assert_eq!(focus::orders_made() - before, 1);
    for (at, stop) in order.iter().enumerate() {
        assert_eq!(build.tab_index(stop), at as i32 + 1, "{stop:?}");
    }
    // Asking again does not make the order again.
    let before = focus::orders_made();
    for stop in &order {
        let _ = build.tab_index(stop);
    }
    assert_eq!(focus::orders_made(), before);
    assert_eq!(build.tab_index(&Stop::Notice), 0, "not in the order: 0");
}

#[test]
fn tab_walks_the_first_stops_of_a_crowded_window_in_the_models_order() {
    // Fewer rows: each Tab press lays the window out again.
    let m = crowded(60);
    let want: Vec<String> = focus::order(&m)
        .iter()
        .filter_map(|s| focus::key(s, &m))
        .take(16)
        .collect();
    let mut rt = runtime(m);
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        common::tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want);
    assert!(want.iter().any(|k| k.starts_with("sidebar-row-")));
}

/// A failed serve that takes the page, with a button, on a crowded window.
fn failed(rows: usize) -> ShellModel {
    let mut m = crowded(rows);
    m.moments = Some(tole_desktop_model::Reads::none());
    m.serve = Some(tole_desktop_model::ServeState::Failed(
        tole_desktop_model::ServeFailure::NotTole,
    ));
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Unreachable));
    m
}

#[test]
fn a_build_makes_the_moment_once_whoever_asks_for_it() {
    let m = failed(ROWS);
    assert!(m.moment_view().is_some(), "the serve failed: a page");
    let before = tole_rune_ui::moment::views_made();
    let _ = shell::shell::<common::App>(&m);
    assert_eq!(
        tole_rune_ui::moment::views_made() - before,
        1,
        "the order, the notice, the body and the card share one moment"
    );
}
