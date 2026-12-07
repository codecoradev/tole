//! The states of the home page the harness captures, all compared with board
//! S2: the composer as the board draws it, with words in the box, with a card
//! picked, while a task is being made, after a start that was refused, and with
//! hostile text (a folder name and the owner's own words).

use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::{Action, ConnectionStatus, ShellState};

use super::fixtures::{BOARD_WORDS, HOSTILE_WORDS};
use crate::model::ShellModel;
use crate::scenes::{groups_for, model_of, Scene};

const BOARD: &str = "s2-home.png";

fn connected() -> ShellModel {
    let mut m = model_of(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    let folder = m.state.folders[0].id;
    m.dispatch(Action::SelectFolder(Some(folder)));
    m
}

fn scene(name: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board: BOARD,
        model,
        focus: None,
    }
}

/// A shell whose Start was pressed with `words`, and taken by the host.
fn pressed(words: &str) -> ShellModel {
    let mut m = connected();
    m.home.words.replace_text(words);
    m.request_start();
    m.take_start();
    m
}

pub fn scenes() -> Vec<Scene> {
    let empty = connected();

    let mut typed = connected();
    typed.home.words.replace_text(BOARD_WORDS);

    let mut picked = connected();
    picked.pick_starter(0);

    let starting = pressed(BOARD_WORDS);

    let mut refused = pressed(BOARD_WORDS);
    refused.start_failed(StartProblem::TooMany { max: 3 });

    let mut hostile = connected();
    hostile.dispatch(Action::AddFolder {
        name: "in\u{202e}voices\u{1b}[31m\nX\u{200b}".repeat(8),
        path: "/w/hostile".into(),
    });
    // The sample folders went with the first real one: the list is made again.
    hostile.groups = groups_for(&hostile.state);
    hostile.home.words.replace_text(HOSTILE_WORDS);

    vec![
        scene("home-composer", empty),
        scene("home-typed", typed),
        scene("home-card-picked", picked),
        scene("home-starting", starting),
        scene("home-start-refused", refused),
        scene("home-hostile", hostile),
    ]
}
