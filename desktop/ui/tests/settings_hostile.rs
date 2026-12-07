//! Hostile text and credentials on the Settings pages. What the serve says
//! (a version, a scope, helper names, personas, room names, allow patterns)
//! is cleaned and cut by the model; a credential-looking value is not drawn
//! at all; nothing from the serve is part of an element key.

mod common;

use common::{runtime, Tree};
use tole_desktop_model::settings::sample::{self, serve};
use tole_desktop_model::settings::{Group, RawHelper, RawModels, RawServe, Read, SettingsFeed};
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

#[test]
fn the_corpus_is_in_the_scene_and_the_model_has_cleaned_it() {
    let m = scene("settings-helpers-hostile");
    let list = m.settings.page.helper_list();
    assert_eq!(list.len(), 3);
    // The raw corpus held hidden characters (see the scene); none is left.
    assert!(is_hidden('\u{202e}') && is_hidden('\u{0}') && is_hidden('\u{1b}'));
    let rendered = format!("{list:?}");
    assert!(!rendered.chars().any(|c| c == '\u{202e}' || c == '\u{1b}'));
}

#[test]
fn no_word_of_the_hostile_scenes_holds_a_hidden_character() {
    for name in [
        "settings-helpers-hostile",
        "settings-helpers-hostile-broken",
        "settings-general-hostile",
        "settings-advanced-hostile",
    ] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        let words = tree.words();
        assert!(words.len() > 10, "{name}");
        for w in &words {
            assert!(!w.chars().any(is_hidden), "{name}: {w:?}");
        }
    }
}

/// Each field the pages draw from the serve, once with a harmless marker
/// (proving the field is drawn) and once with a credential in it (proving it
/// is not): the persona line, memory room, allow pattern, tier label, model
/// name, a helper's error, the default model, the version and a feature.
#[test]
fn a_credential_in_each_drawn_field_is_never_drawn() {
    type Set = fn(&mut RawHelper, &mut SettingsFeed, &str);
    let fields: [(&str, Group, usize, Set); 9] = [
        ("persona", Group::Helpers, 0, |h, _, v| {
            h.persona = Some(v.to_owned())
        }),
        ("memory room", Group::Helpers, 0, |h, _, v| {
            h.memory_room = Some(v.to_owned())
        }),
        ("allow pattern", Group::Helpers, 0, |h, _, v| {
            h.session_allow = vec![v.to_owned()]
        }),
        ("tier label", Group::Helpers, 0, |h, _, v| {
            h.models = vec![(v.to_owned(), "gpt-4o".to_owned())]
        }),
        ("model name", Group::Helpers, 0, |h, _, v| {
            h.models = vec![
                ("standard".to_owned(), v.to_owned()),
                ("default".to_owned(), "standard".to_owned()),
            ]
        }),
        ("error", Group::Helpers, 0, |h, _, v| {
            h.error = Some(format!("cannot read {v} from the file"))
        }),
        ("default model", Group::General, 0, |_, f, v| {
            f.models = Read::Ready(RawModels {
                models: vec!["m".to_owned()],
                default: Some(v.to_owned()),
            })
        }),
        ("version", Group::Advanced, 0, |_, f, v| {
            f.serve = Read::Ready(RawServe {
                version: v.to_owned(),
                ..serve(Some("full"))
            })
        }),
        ("feature", Group::Advanced, 0, |_, f, v| {
            f.serve = Read::Ready(RawServe {
                features: vec![v.to_owned()],
                ..serve(Some("full"))
            })
        }),
    ];
    let secrets = [
        "`sk-abcdefghijklmnop`",
        "<ghp_0123456789abcdef0123>",
        "{{AKIAIOSFODNN7EXAMPLE}}",
        "key/sk-live-0123456789abcdef",
        "api_key = abcdef123456",
        "\"token\" : \"abcdef123456\"",
        "https://user:pw@example.com/x",
    ];
    for (field, group, pick, set) in fields {
        let words_of = |value: &str| {
            let mut helper = sample::helper("reviewer", "A persona line");
            let mut feed = SettingsFeed {
                serve: Read::Ready(serve(Some("full"))),
                models: Read::Ready(sample::models()),
                helpers: Read::Unread,
                helpers_left_out: 0,
                reading: false,
            };
            set(&mut helper, &mut feed, value);
            feed.helpers = Read::Ready(vec![helper]);
            let mut m = scene("settings-general");
            m.settings.page.open(Some(group));
            m.settings.page.adopt(&feed);
            m.settings.page.pick_helper(pick);
            Tree::of(&runtime(m)).words().join("\n")
        };
        let marker = words_of("harmlessmarker");
        assert!(
            marker.contains("harmlessmarker"),
            "{field}: the page must draw this field"
        );
        for secret in secrets {
            let drawn = words_of(secret);
            for part in [
                "abcdefghijklmnop",
                "0123456789abcdef",
                "AKIAIOSFODNN7EXAMPLE",
                "abcdef123456",
                "user:pw",
            ] {
                assert!(!drawn.contains(part), "{field}: {secret} drawn as {part}");
            }
        }
    }
}

#[test]
fn the_secrets_of_the_hostile_scenes_are_all_in_drawn_fields_and_none_is_drawn() {
    let secrets = [
        "sk-persona0123456789abcdef",
        "ghp_room0123456789abcdef0123",
        "sk-live-0123456789abcdef0123456789abcdef",
        "sk-label0123456789abcdef",
        "modelsecret123",
        "AKIAIOSFODNN7EXAMPLE",
        "sk-version0123456789abcd",
        "ghp_feature0123456789abcdef0123",
        "sk-default0123456789abcdef",
    ];
    let mut shown = String::new();
    for name in [
        "settings-helpers-hostile",
        "settings-helpers-hostile-broken",
        "settings-general-hostile",
        "settings-advanced-hostile",
    ] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        for n in tree.walk() {
            for part in [n.label(), n.description(), n.value(), n.author_id()]
                .into_iter()
                .flatten()
            {
                shown.push_str(part);
                shown.push('\n');
            }
        }
    }
    for secret in secrets {
        assert!(!shown.contains(secret), "{secret} is drawn");
    }
    // The page said instead that values are set and hidden.
    assert!(shown.contains(tole_desktop_model::strings::settings::SECRET_SET));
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
    for name in [
        "settings-helpers-hostile",
        "settings-helpers-hostile-broken",
        "settings-general-hostile",
        "settings-advanced-hostile",
    ] {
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
