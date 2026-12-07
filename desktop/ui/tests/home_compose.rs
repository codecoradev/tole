//! The home page's composer (board S2) through the accessibility tree and real
//! key events: the box, the folder chip, Start, the starter cards, and what the
//! host is handed when Start is pressed.

mod common;
mod task_support;

use common::{focus, press, runtime, Tree};
use task_support::{enter, type_text};
use tole_desktop_model::strings::{self, home as words, StartProblem};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{is_hidden_char, starters, Action, ConnectionStatus, ShellState};
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::home::Start;
use tole_rune_ui::{keys, ShellModel};

fn connected() -> ShellModel {
    let mut m = sampled(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m
}

fn the_box(rt: &rune::Runtime<common::App>) -> String {
    rt.state.shell.home.words.text.clone()
}

#[test]
fn the_card_names_the_box_the_folder_it_works_in_and_start() {
    let mut m = connected();
    let folder = m.state.folders[1].clone();
    m.dispatch(Action::SelectFolder(Some(folder.id)));
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HOME_INPUT).as_deref(),
        Some(words::COMPOSER_LABEL)
    );
    assert_eq!(
        tree.name_of(keys::HOME_CHIP).as_deref(),
        Some(words::folder_chip_label(&folder.name).as_str())
    );
    assert_eq!(
        tree.name_of(keys::HOME_START).as_deref(),
        Some(words::START)
    );
    assert!(!tree.key(keys::HOME_START).unwrap().is_disabled());
    assert!(
        task_support::element(&rt, keys::HOME_KEYS).is_some(),
        "the hint is drawn"
    );
    assert!(
        tree.key(keys::HOME_KEYS).is_none(),
        "and hidden from a reader"
    );
    assert!(
        !tree.words().contains(&words::KEYS_HINT.to_owned()),
        "its words are not in the reader's tree"
    );
}

#[test]
fn with_no_folder_selected_the_chip_names_the_workspace() {
    let rt = runtime(connected());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HOME_CHIP).as_deref(),
        Some(words::folder_chip_label(words::FOLDER_DEFAULT).as_str())
    );
}

#[test]
fn the_starter_cards_are_named_in_the_boards_words() {
    let rt = runtime(connected());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HOME_STARTERS).as_deref(),
        Some(words::STARTERS_LABEL)
    );
    assert!(tree.words().contains(&words::STARTERS_CAPTION.to_owned()));
    for (at, card) in starters().iter().enumerate() {
        let name = format!("{}. {}", card.title, card.blurb);
        assert_eq!(
            tree.name_of(&keys::home_starter(at)).as_deref(),
            Some(name.as_str())
        );
    }
}

#[test]
fn enter_starts_once_with_the_words_and_the_button_says_it_is_starting() {
    let mut rt = runtime(connected());
    focus(&mut rt, keys::HOME_INPUT);
    type_text(&mut rt, "Sort the invoices");
    assert_eq!(the_box(&rt), "Sort the invoices");
    enter(&mut rt, false);
    assert_eq!(
        rt.state.shell.take_start(),
        Some(Start {
            folder: None,
            words: Some("Sort the invoices".to_owned())
        })
    );
    assert_eq!(the_box(&rt), "", "the words left the box with the press");
    assert!(rt.state.shell.starting());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HOME_START).as_deref(),
        Some(words::STARTING)
    );
    assert!(tree.key(keys::HOME_START).unwrap().is_disabled());
    assert_eq!(
        tree.name_of(keys::HOME_STARTING).as_deref(),
        Some(words::STARTING_NOTE)
    );

    // Neither Enter nor a click makes a second start while the first is out.
    type_text(&mut rt, "More words");
    enter(&mut rt, false);
    rt.accessibility_action(keys::HOME_START, rune::accesskit::Action::Click, None);
    common::settle(&mut rt);
    assert_eq!(rt.state.shell.take_start(), None);
    assert_eq!(the_box(&rt), "More words", "typed meanwhile, still there");
}

#[test]
fn shift_enter_breaks_the_line_and_a_blank_enter_asks_for_nothing() {
    let mut rt = runtime(connected());
    focus(&mut rt, keys::HOME_INPUT);
    enter(&mut rt, false);
    type_text(&mut rt, "   ");
    enter(&mut rt, false);
    assert_eq!(rt.state.shell.take_start(), None);
    type_text(&mut rt, "one");
    enter(&mut rt, true);
    type_text(&mut rt, "two");
    assert_eq!(rt.state.shell.take_start(), None);
    assert_eq!(the_box(&rt), "   one\ntwo");
    enter(&mut rt, false);
    let start = rt.state.shell.take_start().expect("started");
    assert_eq!(start.words.as_deref(), Some("   one\ntwo"));
}

#[test]
fn the_button_with_a_blank_box_opens_an_empty_task() {
    let mut rt = runtime(connected());
    press(&mut rt, keys::HOME_START);
    assert_eq!(
        rt.state.shell.take_start(),
        Some(Start {
            folder: None,
            words: None
        })
    );
}

#[test]
fn a_blocked_home_starts_nothing_from_the_box_either() {
    let mut m = sampled(ShellState::placeholder());
    m.home.words.replace_text("Hello");
    let mut rt = runtime(m);
    focus(&mut rt, keys::HOME_INPUT);
    enter(&mut rt, false);
    assert_eq!(rt.state.shell.take_start(), None);
    assert_eq!(the_box(&rt), "Hello", "nothing was taken");
    assert!(Tree::of(&rt).key(keys::HOME_START).unwrap().is_disabled());
}

#[test]
fn the_note_under_the_button_follows_the_buttons_state() {
    let blocked = words_of(&runtime(sampled(ShellState::placeholder())));
    assert!(blocked.contains(&strings::HOME_START_BLOCKED.to_owned()));
    assert!(!blocked.contains(&words::STARTING_NOTE.to_owned()));

    let ready = runtime(connected());
    assert!(!words_of(&ready).contains(&strings::HOME_START_BLOCKED.to_owned()));
    assert!(Tree::of(&ready).key(keys::HOME_STARTING).is_none());

    // A task being made wins over the connection, in the button and the note:
    // the connection drops after the press, and only "starting" is said.
    let mut rt = runtime(connected());
    rt.state.shell.home.words.replace_text("Go");
    rt.state.shell.request_start();
    rt.state
        .shell
        .dispatch(Action::SetConnectionStatus(ConnectionStatus::Unreachable));
    rt.invalidate();
    common::settle(&mut rt);
    assert!(Tree::of(&rt).key(keys::HOME_STARTING).is_some());
    assert!(!words_of(&rt).contains(&strings::HOME_START_BLOCKED.to_owned()));
}

fn words_of(rt: &rune::Runtime<common::App>) -> Vec<String> {
    Tree::of(rt).words()
}

#[test]
fn a_card_fills_the_box_and_another_replaces_it_and_typing_takes_the_cards_away() {
    let mut rt = runtime(connected());
    let cards = starters();
    press(&mut rt, &keys::home_starter(0));
    assert_eq!(the_box(&rt), cards[0].prompt);
    assert_eq!(rt.state.shell.take_start(), None, "a card starts nothing");
    assert!(Tree::of(&rt).key(&keys::home_starter(1)).is_some());
    press(&mut rt, &keys::home_starter(2));
    assert_eq!(the_box(&rt), cards[2].prompt);

    // The owner changes the words: they are theirs, and the cards go.
    focus(&mut rt, keys::HOME_INPUT);
    type_text(&mut rt, " Thanks.");
    assert!(the_box(&rt).contains("Thanks."));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::HOME_STARTERS).is_none());
    assert!(tree.key(&keys::home_starter(0)).is_none());
    assert!(!tree.words().contains(&words::STARTERS_CAPTION.to_owned()));
    // And a card that is not drawn cannot overwrite them.
    rt.state.shell.pick_starter(0);
    assert!(the_box(&rt).contains("Thanks."));
}

#[test]
fn a_start_that_failed_puts_the_words_back_on_screen_and_says_why() {
    let mut rt = runtime(connected());
    focus(&mut rt, keys::HOME_INPUT);
    type_text(&mut rt, "Tidy it");
    enter(&mut rt, false);
    rt.state.shell.take_start();
    rt.state
        .shell
        .start_failed(StartProblem::TooMany { max: 3 });
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(the_box(&rt), "Tidy it");
    let tree = Tree::of(&rt);
    let said = strings::start_problem_text(StartProblem::TooMany { max: 3 });
    assert_eq!(
        tree.name_of(keys::HOME_PROBLEM).as_deref(),
        Some(said.as_str())
    );
    assert_eq!(
        tree.name_of(keys::HOME_START).as_deref(),
        Some(words::START),
        "Start is a control again"
    );
    assert!(!tree.key(keys::HOME_START).unwrap().is_disabled());
    assert!(tree.key(keys::HOME_STARTING).is_none());
}

#[test]
fn a_retry_shows_the_starting_note_and_not_the_old_problem() {
    let mut rt = runtime(connected());
    focus(&mut rt, keys::HOME_INPUT);
    type_text(&mut rt, "Tidy it");
    rt.state.shell.request_start();
    rt.state.shell.take_start();
    rt.state.shell.start_failed(StartProblem::Busy);
    rt.invalidate();
    common::settle(&mut rt);
    assert!(Tree::of(&rt).key(keys::HOME_PROBLEM).is_some());
    // The press again, with no host in between to clear the problem.
    rt.state.shell.request_start();
    rt.invalidate();
    common::settle(&mut rt);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::HOME_STARTING).is_some());
    assert!(tree.key(keys::HOME_PROBLEM).is_none(), "not both");
}

#[test]
fn a_hostile_folder_name_is_cleaned_everywhere_it_is_drawn() {
    let mut m = connected();
    m.dispatch(Action::AddFolder {
        name: "in\u{202e}voices\u{1b}[31m\nX\u{200b}".into(),
        path: "/w/secret\u{202e}path".into(),
    });
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let label = tree.name_of(keys::HOME_CHIP).expect("the chip");
    assert!(!label.chars().any(is_hidden_char), "{label:?}");
    for word in tree.words() {
        assert!(!word.chars().any(is_hidden_char), "{word:?}");
        assert!(!word.contains("secret"), "{word:?}");
    }
}

#[test]
fn a_name_that_cleans_to_nothing_shows_the_last_part_of_the_path_and_never_the_path() {
    let mut m = connected();
    m.dispatch(Action::AddFolder {
        name: "\u{202e}\u{200b}\u{1b}".into(),
        path: "/w/secret/ledger\u{202e}x".into(),
    });
    let folder = m.state.folders.last().unwrap().clone();
    m.dispatch(Action::SelectFolder(Some(folder.id)));
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    // The composer's chip and the folder row's button both say it.
    let chip = tree.name_of(keys::HOME_CHIP).expect("the chip");
    assert_eq!(chip, words::folder_chip_label("ledgerx"));
    let button = tree
        .name_of(&keys::home_folder(folder.id))
        .expect("the row");
    assert_eq!(button, "ledgerx");
    for word in tree.words() {
        assert!(!word.chars().any(is_hidden_char), "{word:?}");
        assert!(
            !word.contains("secret") && !word.contains("/w/"),
            "{word:?}"
        );
    }
}

#[test]
fn a_very_long_folder_name_does_not_widen_the_card() {
    let page = |name: String| {
        let mut m = connected();
        m.dispatch(Action::AddFolder {
            name,
            path: "/w/long".into(),
        });
        let folder = m.state.folders.last().unwrap().id;
        m.dispatch(Action::SelectFolder(Some(folder)));
        let rt = runtime(m);
        let card = task_support::rect(&rt, keys::HOME_COMPOSER);
        let chip = task_support::rect(&rt, keys::HOME_CHIP);
        let button = task_support::rect(&rt, &keys::home_folder(folder));
        (card, chip, button)
    };
    let (short_card, _, _) = page("x".to_owned());
    let (card, chip, button) = page("x".repeat(400));
    assert!(
        (card[2] - short_card[2]).abs() < 0.5,
        "the card does not grow with the name: {card:?} against {short_card:?}"
    );
    assert!(
        chip[0] + chip[2] <= card[0] + card[2] + 0.5,
        "the chip ends inside the card: {chip:?} {card:?}"
    );
    // The name is cut at the chip's own cap, here and on the folder's button.
    for (what, rect) in [("chip", chip), ("button", button)] {
        assert!(
            rect[2] <= size::CHIP_MAX_WIDTH + 0.5,
            "the {what} is cut at the cap: {rect:?}"
        );
    }
}

#[test]
fn the_three_cards_share_the_row_and_the_composer_is_as_wide_as_the_page() {
    let rt = runtime(connected());
    let widths: Vec<f32> = (0..starters().len())
        .map(|at| task_support::rect(&rt, &keys::home_starter(at))[2])
        .collect();
    for w in &widths {
        assert!((w - widths[0]).abs() < 1.0, "{widths:?}");
    }
    let row = task_support::rect(&rt, keys::HOME_STARTERS);
    let card = task_support::rect(&rt, keys::HOME_COMPOSER);
    assert!((row[2] - card[2]).abs() < 1.0, "{row:?} {card:?}");
}

fn scene(name: &str) -> ShellModel {
    tole_rune_ui::scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

#[test]
fn the_home_scenes_are_the_states_they_are_named_for() {
    let words = |name: &str| {
        let rt = runtime(scene(name));
        (Tree::of(&rt), the_box(&rt), rt.state.shell.starting())
    };
    let (tree, text, starting) = words("home-composer");
    assert!(text.is_empty() && !starting);
    assert!(tree.key(keys::HOME_STARTERS).is_some());

    let (tree, text, _) = words("home-typed");
    assert!(!text.is_empty());
    assert!(tree.key(keys::HOME_STARTERS).is_none(), "typed: no cards");

    let (_, text, _) = words("home-card-picked");
    assert_eq!(text, starters()[0].prompt);

    let (tree, text, starting) = words("home-starting");
    assert!(starting && text.is_empty());
    assert_eq!(
        tree.name_of(keys::HOME_START).as_deref(),
        Some(words::STARTING)
    );

    let (tree, text, starting) = words("home-start-refused");
    assert!(!starting && !text.is_empty());
    assert!(tree.key(keys::HOME_PROBLEM).is_some());

    let (tree, _, _) = words("home-hostile");
    let label = tree.name_of(keys::HOME_CHIP).unwrap();
    assert!(!label.chars().any(is_hidden_char), "{label:?}");
}
