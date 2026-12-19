//! The tole desktop shell, drawn in Rune (F3 of the Rune track, epic #1378).
//!
//! A ui crate: it draws `tole-desktop-model` and decides nothing. Every rule
//! (which sections exist and in which order, when a count is shown or is the
//! unknown mark, which stops Tab visits, what a notice offers), every word
//! (`strings`) and every colour and length (`tokens`) comes from the model; a
//! view here turns a model value into Rune elements and binds a press to the
//! model's own reducer. Nothing is drawn from a copy of a model rule, and the
//! tests check the accessibility tree (roles, labels, counts) and the real Tab
//! order against the model's.
//!
//! One module per piece:
//!
//! - [`tokens`]: the model's colours, sizes and type in Rune's terms.
//! - [`model`]: [`ShellModel`], the values the shell is a function of, and
//!   [`Host`], how a host state exposes it to the views' presses.
//! - [`rail`], [`sidebar`], [`header`], [`pages`], [`frame`]: the icon rail,
//!   the task list, the header, the shell's own page bodies and the frame that
//!   holds them; [`shell`] puts them side by side. [`status`] and [`notice`]
//!   are the status line at the foot of the page and the serve's notice above
//!   it.
//! - [`fixtures`], [`scenes`]: sample task rows for a window with no serve, and
//!   one scene per capture of the model plus a few more states.
//! - [`focus`], [`keys`], [`build`]: the shell's keyboard order, the key of
//!   every element and the one-per-build map of Tab indexes the views read.
//! - [`folder`]: "Open the folder", the one request a window makes of the
//!   computer itself, taken by the host.
//! - [`icons`]: the marks of the rail.
//! - [`approvals`]: the Approvals page and the approval card (boards S5, S4).
//! - [`automations`]: the Automations page (board S6), its presses, scenes and
//!   sample jobs.
//! - [`discussions`]: the Discussions page and the report of a discussion
//!   (boards S15 and S14), with the costly start behind one confirmed press.
//! - [`settings`]: the Settings pages (boards S9, S10 and S16, and the Usage and
//!   Advanced groups), read-only.
//! - [`skills`]: the Skills and Connected tools page (boards S7 and S8).
//! - [`moment`]: the first-setup and recovery moments (boards S1, S11 and S12): a
//!   page in the place of the page, or a card above it, from the model's moment.
//! - [`home`]: the home page (board S2): the composer and the starter cards.
//! - [`task`]: the task page (board S3): the strip, the transcript window and
//!   the composer, with the model's rules and a state of its own ([`task::TaskPage`]).
//!
//! Every interactive element is named (`role` and `label`); decoration is
//! hidden from the accessibility tree.

#![forbid(unsafe_code)]

pub mod approvals;
pub mod automations;
pub mod build;
pub mod discussions;
pub mod fixtures;
pub mod focus;
pub mod folder;
pub mod frame;
pub mod header;
pub mod home;
pub mod icons;
pub mod keys;
pub mod model;
pub mod moment;
pub mod notice;
pub mod pages;
pub mod rail;
pub mod scenes;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod skills;
pub mod status;
pub mod task;
pub mod tokens;

pub use build::Build;
pub use folder::FolderRequest;
pub use model::{Host, ShellModel};
