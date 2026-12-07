//! The moments that sit above a page as a card (board S12): Reconnecting and
//! Stale. The page keeps its last-known rows, the card says in the model's
//! words that they may be old, and a recovery removes it.

mod common;

use common::{runtime, settle, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings::moments as words;
use tole_desktop_model::{ConnectionStatus, Reads, ServeState};
use tole_rune_ui::moment::keys;
use tole_rune_ui::{scenes, ShellModel};

fn model(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn top(rt: &rune::Runtime<common::App>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
        .rect[1]
}

#[test]
fn a_reconnecting_card_sits_above_a_page_that_keeps_its_rows() {
    let m = model("moment-card-reconnecting");
    let view = m.moment_view().unwrap();
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let card = tree.key(keys::CARD).expect("the card");
    assert_eq!(card.role(), Role::Status);
    assert_eq!(tree.name(card), Some(view.label()));
    assert!(tree.key(keys::PAGE).is_none(), "a card is not the page");
    // The page below is the Approvals page with the rows it last had.
    assert!(tree.key("approvals-page").is_some(), "the page is drawn");
    assert!(tree
        .key(&tole_rune_ui::approvals::keys::row("apr-5"))
        .is_some());
    assert!(
        top(&rt, keys::CARD) < top(&rt, "approvals-page"),
        "above it"
    );
    // The card says the rows may be old, in the model's words.
    assert!(tree.words().iter().any(|w| w == words::NOT_CURRENT_NOTE));
}

#[test]
fn a_stale_card_names_the_lists_in_the_models_words() {
    let m = model("moment-card-stale");
    let view = m.moment_view().unwrap();
    assert_eq!(view.lines.len(), 3, "failed, partial and the note");
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::CARD),
        Some(view.label()),
        "the title and the first line are the label"
    );
    let said = tree.words();
    // The failed lists are the first line, so they are in the label; the
    // partial one and the note are read as lines.
    let failed = format!("{}Approvals, Skills and tools", words::STALE_FAILED_PREFIX);
    assert_eq!(view.lines[0], failed);
    assert!(view.label().ends_with(&failed), "{}", view.label());
    assert!(said.contains(&format!("{}Tasks", words::STALE_PARTIAL_PREFIX)));
    assert!(said.iter().any(|w| w == words::STALE_NOTE));
    // The checklist is for setup: a card has none.
    assert!(tree.key(keys::STEPS).is_none());
}

#[test]
fn a_recovery_to_ready_removes_the_card_and_the_page() {
    let mut rt = runtime(model("moment-card-reconnecting"));
    assert!(Tree::of(&rt).key(keys::CARD).is_some());
    rt.state.shell.serve = Some(ServeState::Running {
        version: "1.2".into(),
    });
    rt.state
        .shell
        .state
        .apply(tole_desktop_model::Action::SetConnectionStatus(
            ConnectionStatus::Connected,
        ));
    rt.invalidate();
    settle(&mut rt);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::CARD).is_none() && tree.key(keys::PAGE).is_none());
    assert!(tree.key("approvals-page").is_some(), "the page stays");

    // The same for a page moment: the page of the section comes back.
    let mut rt = runtime(model("moment-page-stopped"));
    assert!(Tree::of(&rt).key(keys::PAGE).is_some());
    rt.state.shell.serve = Some(ServeState::Running {
        version: "1.2".into(),
    });
    rt.state
        .shell
        .state
        .apply(tole_desktop_model::Action::SetConnectionStatus(
            ConnectionStatus::Connected,
        ));
    rt.invalidate();
    settle(&mut rt);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::PAGE).is_none());
    assert!(tree.key(tole_rune_ui::keys::HOME_START).is_some());
}

#[test]
fn a_stale_card_goes_when_the_reads_are_current_again() {
    let mut rt = runtime(model("moment-card-stale"));
    assert!(Tree::of(&rt).key(keys::CARD).is_some());
    rt.state.shell.moments = Some(Reads::none());
    rt.invalidate();
    settle(&mut rt);
    assert!(Tree::of(&rt).key(keys::CARD).is_none());
}
