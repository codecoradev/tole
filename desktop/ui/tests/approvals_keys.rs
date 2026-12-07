//! The keyboard order of the Approvals page: real Tab presses through a Rune
//! runtime, compared with the model's `page_stops`, joined to the shell's
//! order by `focus::order` (after the list and the notice, where the page
//! is). The card's answers are stops only while the card can be answered, and
//! the last stop is never an answer.

mod approvals_common;
mod common;

use approvals_common::scene;
use common::{runtime, tab, Tree};
use tole_desktop_model::approvals::{page_stops, PageStop, Tab};
use tole_desktop_model::{Action, Section};
use tole_rune_ui::approvals::keys;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::ShellModel;

/// The stops of the page in the shell's order.
fn page(m: &ShellModel) -> Vec<PageStop> {
    focus::order(m)
        .into_iter()
        .filter_map(|s| match s {
            Stop::Approvals(p) => Some(p),
            _ => None,
        })
        .collect()
}

/// Tabs through the whole shell: the keys focused after each press, and the
/// keys the order says.
fn walk(m: ShellModel) -> (Vec<String>, Vec<String>) {
    let want: Vec<String> = focus::order(&m)
        .iter()
        .filter_map(|s| focus::key(s, &m))
        .collect();
    let mut rt = runtime(m);
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    (seen, want)
}

#[test]
fn the_pages_stops_are_the_models_and_come_after_the_shells() {
    let m = scene("approvals-page-three-waiting");
    let q = &m.approvals.queue;
    let rows = q.rows(q.tab(), m.now_ms);
    let card = q.selected_card(m.now_ms);
    assert_eq!(page(&m), page_stops(&rows, card.as_ref()));
    // After the toggle, the rail and the list.
    let order = focus::order(&m);
    let first = order
        .iter()
        .position(|s| matches!(s, Stop::Approvals(_)))
        .unwrap();
    let last_list = order
        .iter()
        .rposition(|s| matches!(s, Stop::Sidebar(_)))
        .unwrap();
    assert!(last_list < first);
    assert!(order[first..]
        .iter()
        .all(|s| matches!(s, Stop::Approvals(_))));
    assert_eq!(order[first], Stop::Approvals(PageStop::TabWaiting));
}

#[test]
fn tab_walks_the_tabs_the_rows_the_answers_and_then_the_details() {
    for name in [
        "approvals-page-three-waiting",
        "approvals-card-create",
        "approvals-page-decided",
        "approvals-page-none-picked",
        "approvals-page-unknown",
        "approvals-page-empty",
        "approvals-page-hostile",
    ] {
        let (seen, want) = walk(scene(name));
        assert_eq!(seen, want, "{name}");
    }
}

#[test]
fn the_card_is_in_the_order_the_model_gives_and_no_answer_is_last() {
    let m = scene("approvals-page-three-waiting");
    let stops = page(&m);
    let n = stops.len();
    assert_eq!(
        stops[n - 4..],
        [
            PageStop::DontAllow,
            PageStop::AllowOnce,
            PageStop::Details,
            PageStop::OpenTask
        ]
    );
    assert_eq!(stops.last(), Some(&PageStop::OpenTask));
    assert_eq!(stops[..2], [PageStop::TabWaiting, PageStop::TabDecided]);
    for (i, id) in ["apr-1", "apr-4", "apr-5"].iter().enumerate() {
        assert_eq!(stops[2 + i], PageStop::Row((*id).to_owned()));
    }
}

#[test]
fn a_card_that_cannot_be_answered_has_no_answer_to_reach() {
    for name in [
        "approvals-card-time-is-up",
        "approvals-card-answering",
        "approvals-card-allowed",
        "approvals-card-expired",
    ] {
        let m = scene(name);
        let stops = page(&m);
        assert!(
            !stops
                .iter()
                .any(|s| matches!(s, PageStop::DontAllow | PageStop::AllowOnce)),
            "{name}"
        );
        let (seen, want) = walk(m);
        assert_eq!(seen, want, "{name}");
        assert!(
            !seen.iter().any(|k| k.starts_with("approvals-answer-")),
            "{name}"
        );
    }
}

#[test]
fn the_decided_tab_has_its_own_rows_and_no_answers() {
    let mut m = scene("approvals-page-three-waiting");
    m.select_approvals_tab(Tab::Decided);
    let stops = page(&m);
    assert!(!stops.iter().any(|s| matches!(s, PageStop::Row(_))));
    assert!(!stops.iter().any(|s| matches!(s, PageStop::AllowOnce)));
    let (seen, want) = walk(m);
    assert_eq!(seen, want);
}

#[test]
fn the_page_has_no_stops_on_another_section() {
    let mut m = scene("approvals-page-three-waiting");
    m.dispatch(Action::SelectSection(Section::Automations));
    assert!(page(&m).is_empty());
    m.dispatch(Action::SelectSection(Section::NewTask));
    assert!(page(&m).is_empty());
}

#[test]
fn a_new_card_starts_with_nothing_focused_on_its_answers() {
    // Picking another row makes another card: Tab still starts from the order,
    // never from a button of the card that went.
    let mut rt = runtime(scene("approvals-page-three-waiting"));
    common::focus(
        &mut rt,
        &keys::answer("apr-1", tole_desktop_model::approvals::Button::AllowOnce),
    );
    common::press(&mut rt, &keys::row("apr-4"));
    let focused = Tree::of(&rt).focused_key();
    assert_ne!(
        focused.as_deref(),
        Some(keys::answer("apr-1", tole_desktop_model::approvals::Button::AllowOnce).as_str())
    );
    // The model's order for the new card, walked from the first stop with
    // real Tab presses: its answers are reached, in the model's order, and
    // they are the new card's.
    let (seen, want) = walk(rt.state.shell.clone());
    assert_eq!(seen, want);
    let answers: Vec<&String> = want
        .iter()
        .filter(|k| k.starts_with("approvals-answer-"))
        .collect();
    assert_eq!(answers.len(), 2, "the new card can be answered: {want:?}");
    assert!(answers.iter().all(|k| k.contains("apr-4")), "{answers:?}");
}
