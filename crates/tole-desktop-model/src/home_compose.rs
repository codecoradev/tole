//! The home page's composer (design board S2): where the first message is
//! written, the starter cards under it, and what "Start" does with the words.
//!
//! The words in the box are the owner's own and are never cleaned there. Start
//! takes them out of the box and holds them while the app makes the task (one
//! press, one task: the button is not a control until the app has answered); a
//! start that failed gives them back ([`restore_words`]), one that worked hands
//! them to the new task's own composer (`task::FirstMessage`). Nothing here
//! knows a window: the rules are over plain text and the shell's state.

use crate::strings::home as words;
use crate::{FolderId, ShellState};

/// A starter card: a title and a line on the card, and the words it puts in
/// the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Starter {
    pub title: &'static str,
    pub blurb: &'static str,
    pub prompt: &'static str,
}

/// The starter cards, in the board's order.
pub fn starters() -> &'static [Starter] {
    &words::STARTERS
}

/// The words a start carries: `typed` without the trailing space and line
/// breaks the owner left, or `None` when there is nothing but blanks (a start
/// with no words opens an empty task, whose own box takes the first message).
pub fn first_words(typed: &str) -> Option<String> {
    let kept = typed.trim_end();
    (!kept.trim().is_empty()).then(|| kept.to_owned())
}

/// Whether the starter cards are offered: while the box is blank or holds a
/// card's own words, unchanged. A box with the owner's words in it is never
/// overwritten by a card, so the cards go away instead of doing nothing.
pub fn starters_offered(typed: &str) -> bool {
    typed.trim().is_empty() || starters().iter().any(|s| s.prompt == typed.trim_end())
}

/// The words card `at` puts in the box, or `None` when the card is not offered
/// or there is no such card.
pub fn starter_words(at: usize, typed: &str) -> Option<&'static str> {
    let card = starters().get(at)?;
    starters_offered(typed).then_some(card.prompt)
}

/// The box after a start that did not happen: the words that were held, with
/// what was typed since after them on a new line (the task composer's rule,
/// `Composer::restore`: neither is lost, neither is repeated).
pub fn restore_words(held: &str, typed: &str) -> String {
    if typed.is_empty() {
        held.to_owned()
    } else {
        format!("{held}\n{typed}")
    }
}

/// What the Start button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartButton {
    /// A control: pressing it, or Enter in the box, starts the task.
    Ready,
    /// The app is making a task already: a quiet label, not a control.
    Starting,
    /// Not connected: a quiet label, not a control, and the page says why.
    Blocked,
}

/// The button's state. A task being made wins over the connection: until the
/// app has answered, a second press must not make a second task.
pub fn start_button(can_start: bool, starting: bool) -> StartButton {
    if starting {
        StartButton::Starting
    } else if can_start {
        StartButton::Ready
    } else {
        StartButton::Blocked
    }
}

/// The name on the composer's folder chip: the selected folder, else the
/// serve's own workspace.
pub fn folder_chip_name(state: &ShellState) -> String {
    state
        .home()
        .folders
        .into_iter()
        .find(|f| f.selected)
        .map_or_else(|| words::FOLDER_DEFAULT.to_owned(), |f| f.name)
}

/// A control of the home page that takes keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HomeStop {
    /// A folder chip.
    Folder(FolderId),
    /// The box.
    Composer,
    /// The Start button, only while it is a control.
    Start,
    /// A starter card, by its place in [`starters`].
    Starter(usize),
}

/// The controls Tab visits on the home page, in the order they are drawn: the
/// folders, the box, Start, then the starter cards when they are offered.
pub fn home_stops(state: &ShellState, typed: &str, starting: bool) -> Vec<HomeStop> {
    let home = state.home();
    let mut stops: Vec<HomeStop> = home
        .folders
        .iter()
        .map(|f| HomeStop::Folder(f.id))
        .collect();
    stops.push(HomeStop::Composer);
    if start_button(home.can_start, starting) == StartButton::Ready {
        stops.push(HomeStop::Start);
    }
    if starters_offered(typed) {
        stops.extend((0..starters().len()).map(HomeStop::Starter));
    }
    stops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, ConnectionStatus, FocusTarget};

    #[test]
    fn the_words_of_a_start_lose_trailing_blanks_and_a_blank_box_has_none() {
        assert_eq!(first_words("tidy up  \n\n").as_deref(), Some("tidy up"));
        assert_eq!(
            first_words("  one\ntwo \n").as_deref(),
            Some("  one\ntwo"),
            "the owner's own leading space and line breaks stay"
        );
        assert_eq!(first_words(""), None);
        assert_eq!(first_words(" \n\t "), None);
    }

    #[test]
    fn the_cards_are_offered_to_a_blank_box_and_to_one_holding_a_cards_own_words() {
        assert!(starters_offered(""));
        assert!(starters_offered("  \n"));
        for card in starters() {
            assert!(starters_offered(card.prompt), "{}", card.title);
            assert!(starters_offered(&format!("{}\n", card.prompt)));
        }
        assert!(!starters_offered("my own words"));
        let edited = format!("{} Also the PDFs.", starters()[0].prompt);
        assert!(!starters_offered(&edited), "an edited card is the owner's");
    }

    #[test]
    fn a_card_never_overwrites_the_owners_words() {
        let cards = starters();
        assert_eq!(starter_words(1, ""), Some(cards[1].prompt));
        assert_eq!(
            starter_words(2, cards[0].prompt),
            Some(cards[2].prompt),
            "another card replaces a card's own words"
        );
        assert_eq!(starter_words(0, "keep this"), None);
        assert_eq!(starter_words(cards.len(), ""), None, "no such card");
    }

    #[test]
    fn the_cards_have_words_and_the_prompts_are_distinct() {
        let cards = starters();
        assert_eq!(cards.len(), 3);
        for card in cards {
            assert!(!card.title.is_empty() && !card.blurb.is_empty());
            assert!(!card.prompt.trim().is_empty());
            assert_eq!(first_words(card.prompt).as_deref(), Some(card.prompt));
        }
        assert_ne!(cards[0].prompt, cards[1].prompt);
        assert_ne!(cards[1].prompt, cards[2].prompt);
    }

    #[test]
    fn words_given_back_keep_what_was_typed_since_after_them_and_lose_nothing() {
        assert_eq!(restore_words("sort it", ""), "sort it");
        assert_eq!(
            restore_words("sort it", "and rename"),
            "sort it\nand rename"
        );
    }

    #[test]
    fn a_task_being_made_wins_over_the_connection_for_the_button() {
        assert_eq!(start_button(true, false), StartButton::Ready);
        assert_eq!(start_button(false, false), StartButton::Blocked);
        assert_eq!(start_button(true, true), StartButton::Starting);
        assert_eq!(start_button(false, true), StartButton::Starting);
    }

    #[test]
    fn the_chip_names_the_selected_folder_else_the_workspace() {
        let mut state = ShellState::placeholder();
        assert_eq!(folder_chip_name(&state), words::FOLDER_DEFAULT);
        let folder = state.folders[1].clone();
        state.apply(Action::SelectFolder(Some(folder.id)));
        assert_eq!(folder_chip_name(&state), folder.name);
    }

    #[test]
    fn the_stops_agree_with_the_shells_own_order_and_add_the_box_and_the_cards() {
        let mut state = ShellState::placeholder();
        state.apply(Action::SetConnectionStatus(ConnectionStatus::Connected));
        let shell: Vec<HomeStop> = state
            .tab_order()
            .into_iter()
            .filter_map(|t| match t {
                FocusTarget::HomeFolder(id) => Some(HomeStop::Folder(id)),
                FocusTarget::HomeStart => Some(HomeStop::Start),
                _ => None,
            })
            .collect();
        let ours = home_stops(&state, "", false);
        let without: Vec<HomeStop> = ours
            .iter()
            .copied()
            .filter(|s| !matches!(s, HomeStop::Composer | HomeStop::Starter(_)))
            .collect();
        assert_eq!(without, shell);
        let n = state.folders.len();
        assert_eq!(ours[n], HomeStop::Composer);
        assert_eq!(ours[n + 1], HomeStop::Start);
        assert_eq!(ours.last(), Some(&HomeStop::Starter(starters().len() - 1)));
    }

    #[test]
    fn start_is_a_stop_only_while_it_is_a_control_and_the_cards_only_while_offered() {
        let mut state = ShellState::placeholder();
        assert!(!home_stops(&state, "", false).contains(&HomeStop::Start));
        state.apply(Action::SetConnectionStatus(ConnectionStatus::Connected));
        assert!(home_stops(&state, "", false).contains(&HomeStop::Start));
        assert!(
            !home_stops(&state, "", true).contains(&HomeStop::Start),
            "not while a task is being made"
        );
        let typed = home_stops(&state, "my words", false);
        assert!(!typed.iter().any(|s| matches!(s, HomeStop::Starter(_))));
        assert!(typed.contains(&HomeStop::Composer));
    }
}
