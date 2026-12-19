//! The task page of the Rune shell (board S3, WP-S3 of the Rune track).
//!
//! A ui module: it draws what `tole_desktop_model::task` decides and decides
//! nothing. The window is [`TaskPage`], what a window keeps of its open tasks;
//! the host gives it the open tasks and a `TaskView` of each, and takes from it,
//! as plain data like the shell's `take_*` presses, the calls for the drivers
//! ([`TaskPage::take_calls`]: the viewport and measured heights, a fold, a
//! prompt, a note, Stop) and the tabs the owner closed.
//!
//! One module per piece:
//!
//! - [`page`]: the state and its presses; [`settle`]: what the toolkit laid
//!   out and what a frame of it makes the page do (the model's `Pane`).
//! - [`view`]: the page. [`strip`] (tabs, status row, Stop), [`list`] (the
//!   window of rows, the foot mark, "Jump to latest"), [`rows`], [`work`] and
//!   [`prose`] (the rows), [`compose`] (the composer), [`attach`] (its care
//!   statement, the disabled image button and the tray of chosen images).
//! - [`done`]: the Done moment (board S12), the card between the list and the
//!   composer; its "Open the folder" button is shared with the Files tab, and
//!   the press goes to the host as a `FolderRequest` ([`crate::folder`]).
//! - [`sim`], [`fixtures`]: a task with no serve behind it, and the sample
//!   scripts it reads, for scenes and tests.
//! - [`keys`]: the key of every element.
//! - [`scenes`]: the states the harness captures.
//!
//! Every word is from `strings::task`, every colour and length from `tokens`,
//! and the owner's and the model's text is cleaned by the model before it is
//! drawn (`owner_words`, `printable_text`). An answer is drawn from the model's
//! own Markdown subset: a link is plain text and nothing makes an element that
//! opens an address or fetches an image.

pub mod approval;
mod approval_scenes;
pub mod attach;
pub mod compose;
mod compose_scenes;
pub mod done;
mod done_scenes;
pub mod fixtures;
pub mod keys;
pub mod list;
pub mod page;
pub mod panel;
pub mod panel_scenes;
pub mod prose;
pub mod rows;
pub mod scenes;
pub mod settle;
pub mod sim;
pub mod strip;
pub mod view;
pub mod work;

pub use page::{OpenTask, Settle, TaskPage};
pub use sim::TaskSim;
