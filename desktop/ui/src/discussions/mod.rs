//! The Discussions page and the report of a discussion (boards S15 and S14,
//! F3 of the Rune track, issue #1036).
//!
//! Everything that decides is in the model (`tole_desktop_model::discussions`):
//! the groups of the list, when a count is known, the form and what stands in
//! the way of "Start discussion", the cost check that must belong to the form,
//! the one-send rules, the words (`strings::discussions`) and the order Tab
//! visits the controls in. These files draw it and bind each press to
//! `ShellModel`, which records the call for the host to take once
//! (`ShellModel::take_discussions_call`). Starting a discussion spends tokens:
//! it is one press of a button that exists only while the model says the cost
//! was checked for exactly this form, and it sends once.
//!
//! - [`keys`]: the key of every element (by place, never by id or name).
//! - [`host`]: the presses, as methods of `ShellModel`, and [`DiscussionsUi`].
//! - [`page`]: the two columns; [`list`]: the list; [`form`], [`estimate`]:
//!   the new-discussion form and its cost check; [`report`], [`round`]: the
//!   report of one discussion.
//! - [`fixtures`], [`scenes`]: sample data and one scene per state.

mod estimate;
pub mod fixtures;
mod form;
pub mod host;
pub mod keys;
mod list;
pub mod page;
mod parts;
mod report;
mod round;
pub mod scenes;

pub use host::DiscussionsUi;
pub use page::page;
