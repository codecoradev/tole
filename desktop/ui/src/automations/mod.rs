//! The Automations page (board S6, F3.6 of the Rune track, issue #1033).
//!
//! Everything that decides is in the model (`tole_desktop_model::automations`):
//! the rows and their switch, the words, what a list that was not read says,
//! when a count may be shown, and the order Tab visits the controls in. These
//! files draw it and bind each press to `ShellModel`, which records it BY ID
//! for the host to take (`ShellModel::take_automations_call`).
//!
//! - [`call`]: what the page asks of the app, as plain data.
//! - [`host`]: the presses, as methods of `ShellModel`.
//! - [`keys`]: the key of every element (by place in the list, never by id).
//! - [`page`]: the page: title and count, table or stand-in, notices, history
//!   and the scheduler note.
//! - [`table`], [`switch`], [`history`], [`notices`], [`cells`]: its parts.
//! - [`fixtures`], [`scenes`]: sample jobs and one scene per state of the GPUI
//!   page's scenes, plus a hostile one.

pub mod call;
pub mod cells;
pub mod fixtures;
pub mod history;
pub mod host;
pub mod keys;
pub mod notices;
pub mod page;
pub mod scenes;
pub mod switch;
pub mod table;

pub use call::AutomationsCall;
pub use page::page;
pub use table::row_words;
