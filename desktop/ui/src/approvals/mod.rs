//! The Approvals page and the approval card in Rune (F3.5; boards S5 and S4).
//!
//! Approvals are Tole's safety model, so the page draws what the model says
//! and never softer: the card's words, its care level, the two answers (there
//! is no "always allow") and whether it can be answered at all come from
//! `tole_desktop_model::approvals`. The ui adds a view and nothing else:
//!
//! - [`ApprovalsPage`] (a field of `ShellModel`): the model's queue, the card
//!   whose technical details are open and the answers the host has not taken.
//! - `host`: the presses and what the host feeds, on `ShellModel`. An answer
//!   goes through `ApprovalsState::answer`, which sends once; the host takes it
//!   with `take_approval_decision` as it takes `take_start`, and tells the page
//!   when it could not send it (`approval_not_sent`). The rail's count is set
//!   from the queue after every change, so an unknown list is the unknown
//!   mark and never a zero.
//! - [`card`]: the card of one request, a reusable component (the task view
//!   draws the same one); `page`, `list`, `preview`, `parts`: the page.
//! - `keys`: the key of every element, from the model's handles.
//! - `scenes`: the states of the page and of the card, for the harness.
//!
//! Keyboard: the page's stops are the model's `page_stops` (the two tabs, the
//! rows, then the card's buttons while it can be answered, then "Show
//! technical details" and the link to the task, which come after the answers
//! on purpose), joined to the shell's order
//! by `focus::order` as `Stop::Approvals`.

mod card;
pub(crate) mod fixtures;
mod host;
mod list;
mod page;
pub(crate) mod parts;
mod preview;
mod state;

pub mod keys;
pub mod scenes;

pub use card::card;
pub use list::words as row_words;
pub use page::page;
pub(crate) use parts::{note, wrapped};
pub use state::ApprovalsPage;
