//! What the approvals test files share: a scene as a running window, the card
//! the model builds for what it shows, and the answer buttons it draws. Each
//! file includes it after `mod common;`.
#![allow(dead_code)]

use rune::Runtime;
use tole_desktop_model::approvals::ApprovalCard;
use tole_rune_ui::{scenes, ShellModel};

use crate::common::{runtime, settle, App, Tree};

pub fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

pub fn open(name: &str) -> Runtime<App> {
    runtime(scene(name))
}

/// The card the model builds for the request the page shows.
pub fn card_of(rt: &Runtime<App>) -> ApprovalCard {
    let m = &rt.state.shell;
    m.approvals
        .queue
        .selected_card(m.now_ms)
        .expect("a card is picked")
}

/// The host changed the model from outside a press: the next frame draws it.
pub fn redraw(rt: &mut Runtime<App>) {
    rt.invalidate();
    settle(rt);
}

pub fn has(rt: &Runtime<App>, text: &str) -> bool {
    Tree::of(rt).words().iter().any(|w| w == text)
}

/// The names of the answer buttons drawn, in tree order.
pub fn answers(tree: &Tree) -> Vec<String> {
    tree.walk()
        .into_iter()
        .filter(|n| {
            n.author_id()
                .is_some_and(|k| k.starts_with("approvals-answer-"))
        })
        .filter_map(|n| tree.name(n))
        .collect()
}
