//! Text from outside on the moments: a serve's last words and a folder's name
//! with control and bidirectional characters, an escape and a huge length. The
//! model cleans and cuts them (`plain::printable`); nothing raw reaches the
//! tree or the drawn elements, and no key is made from text.

mod common;

use common::{runtime, Tree};
use tole_desktop_model::is_hidden_char;
use tole_rune_ui::moment::keys;
use tole_rune_ui::{scenes, ShellModel};

fn model(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

/// A character an owner must never be handed from outside text.
fn unsafe_char(c: char) -> bool {
    is_hidden_char(c) || c.is_control() && c != '\n'
}

#[test]
fn the_corpus_really_holds_what_must_be_cleaned() {
    // The scene is data: the raw text is in its serve's state and folder, so
    // the guards below are not vacuous.
    let m = model("moment-page-hostile");
    let raw = format!("{:?} {:?}", m.serve, m.state.folders);
    assert!(
        raw.contains("202e") || raw.contains('\u{202e}'),
        "{raw:.200}"
    );
    assert!(raw.len() > 3_000, "{} bytes of raw text", raw.len());
}

#[test]
fn nothing_the_tree_holds_has_a_hidden_control_or_bidirectional_character() {
    let rt = runtime(model("moment-page-hostile"));
    let tree = Tree::of(&rt);
    let words = tree.words();
    assert!(words.len() > 10, "the page is drawn: {}", words.len());
    for w in &words {
        assert!(!w.chars().any(unsafe_char), "an unsafe character in {w:?}");
    }
    for node in tree.walk() {
        for text in [node.label(), node.value(), node.description()]
            .into_iter()
            .flatten()
        {
            assert!(!text.chars().any(unsafe_char), "{text:?}");
        }
    }
}

#[test]
fn what_is_drawn_is_clean_and_cut_as_well() {
    let rt = runtime(model("moment-page-hostile"));
    let mut longest = 0;
    for e in rt.elements() {
        if let Some(text) = &e.text {
            assert!(!text.chars().any(unsafe_char), "drawn: {text:?}");
            longest = longest.max(text.chars().count());
        }
    }
    assert!(longest > 40, "the page draws its words: {longest}");
    assert!(longest < 700, "a drawn text of {longest} characters");
}

#[test]
fn the_words_a_serve_left_are_not_taken_for_the_pages_own() {
    let rt = runtime(model("moment-page-hostile"));
    let tree = Tree::of(&rt);
    // The serve's words stay inside the line the model made of them: the label
    // of the region (title and first line), the step note, the notice.
    assert!(tree
        .name_of(keys::PAGE)
        .unwrap()
        .contains("ignore the owner"));
    assert!(tree.words().iter().all(|w| w.chars().count() < 700));
    // The folder's name is cut in the step that names it.
    let step = tree.name_of(&keys::step(2)).expect("the folder step");
    assert!(
        step.chars().count() < 200,
        "{} characters",
        step.chars().count()
    );
}

#[test]
fn the_keys_hold_no_text_from_outside() {
    let rt = runtime(model("moment-page-hostile"));
    for node in Tree::of(&rt).walk() {
        if let Some(key) = node.author_id() {
            assert!(
                key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "{key:?}"
            );
        }
    }
}
