//! Hostile text and credentials on the Settings pages. What the serve says
//! (a version, a scope, helper names, personas, room names, allow patterns)
//! is cleaned and cut by the model; a credential-looking value is not drawn
//! at all; nothing from the serve is part of an element key.

mod common;

use common::{runtime, Tree};
use tole_rune_ui::{scenes, ShellModel};

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn is_hidden(c: char) -> bool {
    tole_desktop_model::is_hidden_char(c)
}

const SECRETS: [&str; 2] = ["sk-live-0123456789abcdef0123456789abcdef", "abcdef123456"];

#[test]
fn the_corpus_is_in_the_scene_and_the_model_has_cleaned_it() {
    let m = scene("settings-helpers-hostile");
    let list = m.settings.page.helper_list();
    assert_eq!(list.len(), 2);
    // The raw corpus held hidden characters (see the scene); none is left.
    assert!(is_hidden('\u{202e}') && is_hidden('\u{0}') && is_hidden('\u{1b}'));
    let rendered = format!("{list:?}");
    assert!(!rendered.chars().any(|c| c == '\u{202e}' || c == '\u{1b}'));
}

#[test]
fn no_word_of_the_hostile_scenes_holds_a_hidden_character() {
    for name in ["settings-helpers-hostile", "settings-general-hostile"] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        let words = tree.words();
        assert!(words.len() > 10, "{name}");
        for w in &words {
            assert!(!w.chars().any(is_hidden), "{name}: {w:?}");
        }
    }
}

#[test]
fn a_credential_the_serve_sent_is_never_drawn() {
    for name in ["settings-helpers-hostile", "settings-general-hostile"] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        for w in tree.words() {
            for secret in SECRETS {
                assert!(!w.contains(secret), "{name}: {secret} in {w:?}");
            }
        }
        for n in tree.walk() {
            for part in [n.label(), n.description(), n.value(), n.author_id()]
                .into_iter()
                .flatten()
            {
                for secret in SECRETS {
                    assert!(!part.contains(secret), "{name}: {secret} in {part:?}");
                }
            }
        }
    }
}

#[test]
fn a_hidden_credential_is_said_to_be_hidden() {
    let rt = runtime(scene("settings-helpers-hostile"));
    let words = Tree::of(&rt).words();
    assert!(
        words
            .iter()
            .any(|w| w.contains(tole_desktop_model::strings::settings::SECRET_SET)),
        "the page says a value is set and hidden: {words:?}"
    );
}

#[test]
fn no_element_key_holds_text_from_the_serve() {
    for name in ["settings-helpers-hostile", "settings-general-hostile"] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        for n in tree.walk() {
            if let Some(k) = n.author_id() {
                assert!(
                    k.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                    "{name}: key {k:?}"
                );
                assert!(!k.contains("evil") && !k.contains("9.9.9"), "{k}");
            }
        }
    }
}

#[test]
fn a_long_helper_list_is_cut_and_says_how_many_more() {
    let m = scene("settings-helpers-many");
    let page = &m.settings.page;
    assert!(page.helpers_cut() > 0);
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let words = tree.words();
    assert!(
        words.iter().any(|w| w.contains("more")),
        "the cut is said: {words:?}"
    );
}
