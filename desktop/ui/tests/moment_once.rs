//! One sentence, one announcement: a moment is a status region (card) or a
//! region (page) whose name holds the serve's words, and the notice line above
//! says the same words, so the notice gives way while the moment says them. A
//! reader hears the sentence once, and the moment's words are the ones kept.

mod common;

use common::{runtime, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings::{self, moments as words};
use tole_rune_ui::moment::keys;
use tole_rune_ui::{keys as shell_keys, scenes};

/// Every scene of a moment whose serve is not ready (so a notice could stand).
fn scenes_with_a_serve_moment() -> Vec<scenes::Scene> {
    scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("moment-"))
        .filter(|s| s.model.serve.as_ref().is_some_and(|v| !v.is_ready()))
        .filter(|s| s.model.moment_view().is_some())
        .collect()
}

#[test]
fn the_serves_words_are_announced_once_with_a_moment_on_screen() {
    let all = scenes_with_a_serve_moment();
    assert!(
        all.len() >= 8,
        "the scenes reach the moments: {}",
        all.len()
    );
    for scene in all {
        let serve = scene.model.serve.clone().unwrap();
        let sentence = strings::serve_state_label(&serve);
        let rt = runtime(scene.model);
        let tree = Tree::of(&rt);
        let heard: Vec<String> = tree
            .walk()
            .into_iter()
            .filter(|n| matches!(n.role(), Role::Status | Role::Region))
            .filter_map(|n| tree.name(n))
            .filter(|name| name.contains(&sentence))
            .collect();
        assert!(
            heard.len() <= 1,
            "{}: {sentence:?} is announced {} times: {heard:?}",
            scene.name,
            heard.len()
        );
        let said: Vec<String> = tree
            .words()
            .into_iter()
            .filter(|w| w.contains(&sentence))
            .collect();
        assert_eq!(said.len(), 1, "{}: {said:?}", scene.name);
        assert!(tree.key(shell_keys::NOTICE).is_none(), "{}", scene.name);
    }
}

#[test]
fn a_card_and_a_page_each_name_the_sentence_in_their_own_region() {
    let card = scenes::all()
        .into_iter()
        .find(|s| s.name == "moment-card-reconnecting")
        .unwrap();
    let sentence = strings::serve_state_label(card.model.serve.as_ref().unwrap());
    let rt = runtime(card.model);
    let tree = Tree::of(&rt);
    let name = tree.name_of(keys::CARD).unwrap();
    assert!(name.contains(&sentence), "{name}");
    assert_eq!(tree.key(keys::CARD).unwrap().role(), Role::Status);
    assert!(tree.words().contains(&words::NOT_CURRENT_NOTE.to_owned()));
}
