//! The moments that take the page (board S1), drawn through a real Rune
//! runtime: the page stands in the place of the section's page, says the
//! model's words, lists the setup steps with each state in words, and offers
//! the one next step the model has (a button, words, or nothing). The AI
//! service key has no form, no check button and no chooser.

mod common;

use common::{runtime, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings::moments as words;
use tole_desktop_model::{Next, StepState};
use tole_rune_ui::moment::keys;
use tole_rune_ui::{keys as shell_keys, scenes, ShellModel};

fn model(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

const PAGES: [&str; 10] = [
    "moment-page-starting",
    "moment-page-connecting",
    "moment-page-stopping",
    "moment-page-stopped",
    "moment-page-not-signed-in",
    "moment-page-failed-button",
    "moment-page-failed-no-app",
    "moment-page-unreachable",
    "moment-page-nothing-configured",
    "moment-page-hostile",
];

#[test]
fn a_moment_that_takes_the_page_stands_in_its_place_and_is_named_by_the_models_label() {
    for name in PAGES {
        let m = model(name);
        let view = m.moment_view().expect("a moment");
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let node = tree.key(keys::PAGE).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(node.role(), Role::Region, "{name}");
        assert_eq!(tree.name(node), Some(view.label()), "{name}");
        // The page of the section is not drawn: the home page's controls are
        // not in the tree, and no card is drawn for a page moment.
        assert!(tree.key(shell_keys::HOME_START).is_none(), "{name}");
        assert!(tree.key(shell_keys::HOME_INPUT).is_none(), "{name}");
        assert!(tree.key(keys::CARD).is_none(), "{name}");
    }
}

#[test]
fn the_title_and_the_first_line_are_the_label_and_are_not_read_twice() {
    let m = model("moment-page-stopped");
    let view = m.moment_view().unwrap();
    let rt = runtime(m);
    // Inside the region, which is the one place the model's words are said.
    let words = Tree::of(&rt).words_under(keys::PAGE);
    assert!(words.contains(&view.label()));
    assert!(!words.contains(&view.title), "the title is the label");
    assert!(!words.contains(&view.lines[0]), "so is the first line");
}

#[test]
fn a_page_moment_has_no_line_about_pages_that_are_not_on_screen() {
    for name in PAGES {
        let m = model(name);
        let view = m.moment_view().unwrap();
        let rt = runtime(m);
        for said in Tree::of(&rt).words() {
            assert_ne!(said, words::NOT_CURRENT_NOTE, "{name}");
        }
        assert!(
            !view.lines.contains(&words::NOT_CURRENT_NOTE.to_owned()),
            "{name}"
        );
    }
}

#[test]
fn the_checklist_names_each_step_with_its_state_in_words() {
    for name in PAGES {
        let m = model(name);
        let view = m.moment_view().unwrap();
        assert_eq!(view.steps.len(), 4, "{name}");
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let list = tree.key(keys::STEPS).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(list.role(), Role::List);
        assert_eq!(tree.name(list).as_deref(), Some(words::STEPS_LABEL));
        for (at, step) in view.steps.iter().enumerate() {
            let node = tree.key(&keys::step(at)).expect("a step");
            assert_eq!(node.role(), Role::ListItem);
            let said = tree.name(node).expect("a name");
            assert_eq!(said, step.label(), "{name} step {at}");
            assert!(said.contains(words::step_state_label(step.state)), "{said}");
            assert!(said.contains(step.name) && said.contains(&step.note));
        }
    }
}

#[test]
fn the_ai_key_step_stays_unknown_with_the_models_note_and_no_form_is_drawn() {
    for name in PAGES {
        let m = model(name);
        let view = m.moment_view().unwrap();
        let key = &view.steps[3];
        assert_eq!(key.name, words::STEP_KEY);
        assert_eq!(key.state, StepState::Unknown, "{name}");
        assert_eq!(key.note, words::NOTE_KEY_UNKNOWN);
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let said = tree.name_of(&keys::step(3)).unwrap();
        assert!(said.contains("Unknown") && said.contains(words::NOTE_KEY_UNKNOWN));
        // No field for a key, no radio list of AI services, no check button.
        for node in tree.walk() {
            let is_input = matches!(
                node.role(),
                Role::TextInput | Role::PasswordInput | Role::MultilineTextInput
            );
            if is_input {
                assert_eq!(
                    node.author_id(),
                    Some(shell_keys::SEARCH_INPUT),
                    "{name}: an input that is not the sidebar's search"
                );
            }
            assert!(
                !matches!(node.role(), Role::RadioGroup | Role::RadioButton),
                "{name}: a chooser of an AI service"
            );
        }
        for w in tree.words() {
            let lower = w.to_lowercase();
            assert!(
                !lower.contains("check my key") && !lower.contains("paste"),
                "{name}: {w}"
            );
        }
    }
}

#[test]
fn the_next_step_is_one_button_or_words_or_nothing_as_the_model_says() {
    let mut buttons = 0;
    for name in PAGES {
        let m = model(name);
        let view = m.moment_view().unwrap();
        let actionable = m.actionable;
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        let moment_buttons: Vec<_> = tree
            .with_role(Role::Button)
            .into_iter()
            .filter(|n| n.author_id().is_some_and(|k| k.starts_with("moment-")))
            .collect();
        match &view.next {
            Next::Press { label, .. } if actionable => {
                assert_eq!(moment_buttons.len(), 1, "{name}");
                assert_eq!(tree.name(moment_buttons[0]).as_deref(), Some(*label));
                assert!(tree.key(keys::WORDS).is_none(), "{name}");
                buttons += 1;
            }
            Next::Press { .. } | Next::Nothing => {
                assert!(
                    moment_buttons.is_empty(),
                    "{name}: no button without an app"
                );
                assert!(tree.key(keys::WORDS).is_none(), "{name}");
            }
            Next::Words(said) => {
                assert!(moment_buttons.is_empty(), "{name}: words have no button");
                assert_eq!(
                    tree.name(tree.key(keys::WORDS).expect("the words"))
                        .as_deref(),
                    Some(said.as_str())
                );
            }
        }
    }
    assert!(buttons >= 3, "the scenes reach the button: {buttons}");
}

#[test]
fn every_mark_is_hidden_so_no_unnamed_image_is_in_the_tree() {
    for name in PAGES {
        let rt = runtime(model(name));
        assert!(
            Tree::of(&rt).with_role(Role::Image).is_empty(),
            "{name}: a mark a reader can reach"
        );
    }
}

/// The centre of the element keyed `key`, as drawn.
fn centre(rt: &rune::Runtime<common::App>, key: &str) -> f32 {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
        .rect;
    rect[0] + rect[2] / 2.0
}

#[test]
fn the_page_is_drawn_centred_in_the_content_region() {
    let rt = runtime(model("moment-page-stopped"));
    let page = centre(&rt, keys::PAGE);
    let title = centre(&rt, keys::TITLE);
    assert!((page - title).abs() < 1.0, "page {page}, title {title}");
    let steps = centre(&rt, keys::STEPS);
    assert!((page - steps).abs() < 1.0, "page {page}, steps {steps}");
}
