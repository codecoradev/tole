//! Words of the home page's composer (board S2): the box, the folder chip, the
//! Start button and the starter cards. Wording is a draft, as in the rest of
//! [`crate::strings`].

use crate::home_compose::Starter;

/// What a reader hears for the box where the first message is written.
pub const COMPOSER_LABEL: &str = "What would you like Tole to do?";
/// Shown in the empty box.
pub const COMPOSER_PLACEHOLDER: &str = "Describe the task in your own words";
/// The hint beside the button: Enter starts, Shift+Enter breaks the line.
pub const KEYS_HINT: &str = "Enter to start";
/// The primary button of the composer (the board's "Start").
pub const START: &str = "Start";
/// The button while the task is being made: it cannot be pressed again.
pub const STARTING: &str = "Starting";
/// The line under the composer while the task is being made.
pub const STARTING_NOTE: &str = "Starting the task. Your words go with it.";
/// The name of the folder chip when no folder is selected: the serve's own
/// workspace.
pub const FOLDER_DEFAULT: &str = "Tole's workspace";

/// What a reader hears for the folder chip in the composer.
pub fn folder_chip_label(name: &str) -> String {
    format!("The task will work in {name}")
}

/// The caption above the starter cards.
pub const STARTERS_CAPTION: &str = "Not sure where to start?";
/// What a reader hears for the group of starter cards.
pub const STARTERS_LABEL: &str = "Ideas to start from";

/// The starter cards, in the board's order. A card puts its `prompt` in the
/// box for the owner to change and start; it never starts anything itself.
pub const STARTERS: [Starter; 3] = [
    Starter {
        title: "Tidy up a folder",
        blurb: "Sort files or give them better names.",
        prompt: "Tidy up this folder: sort the files into folders or give them better names. Show me your plan first and keep the originals.",
    },
    Starter {
        title: "Summarise some files",
        blurb: "Main points from notes or reports.",
        prompt: "Summarise the notes and reports in this folder. Give me the main points of each one.",
    },
    Starter {
        title: "Write a first draft",
        blurb: "Turn your notes into a report or email.",
        prompt: "Write a first draft of a report from the notes in this folder. Ask me before you change any file.",
    },
];
