//! The tole desktop on Rune over a live local serve (WP-LIVE of the Rune track,
//! epic #1378).
//!
//! The shell of `tole-rune-ui` draws a [`ShellModel`](tole_rune_ui::ShellModel);
//! the headless app of `tole-desktop` (supervisor, drivers, backend) keeps a
//! local `tole serve` and what the drivers know of it. This crate is the host
//! that joins them, and nothing else:
//!
//! - [`live`]: the app as the host sees it ([`Live`](live::Live): the window's
//!   own `Source` trait, a wake-up and an ordered end), and the
//!   [`Slot`](live::Slot) that holds it.
//! - [`host`]: [`LiveHost`](host::LiveHost), the window's state, and its
//!   [`pump`](host::LiveHost::pump): presses out, state in, hooks, clock.
//! - [`hooks`]: [`PageHooks`](hooks::PageHooks), one method per page, so a page
//!   plugs in without touching the host.
//! - [`pages`]: [`Pages`](pages::Pages), the hooks of the six pages
//!   (approvals, automations, discussions, skills and tools, settings, the task page) connected to the
//!   app.
//! - [`opener`]: "Open the folder", the one request that goes to the computer
//!   and not to the serve, behind a small trait with a fake for tests.
//! - [`rows`]: the sidebar's task list from the tasks open now.
//! - [`start`]: a start from the home page, from the press to the task open.
//! - [`run`]: the Rune window itself (the only part that needs a display).
//! - [`text`]: `--help` and `--version`.
//!
//! The crate decides no rule and draws nothing: every rule, word and colour
//! comes from the model, and every element from `tole-rune-ui`. It is a bin
//! crate of the desktop workspace (it may depend on `tole-desktop`, the
//! headless core of the main workspace, and never on the session host
//! directly: `scripts/arch-check.sh desktop`).
//!
//! macOS and Linux only, like the app it hosts.

#![forbid(unsafe_code)]

#[cfg(unix)]
pub mod hooks;
#[cfg(unix)]
pub mod host;
#[cfg(unix)]
mod host_open;
#[cfg(unix)]
mod host_prefs;
#[cfg(unix)]
pub mod live;
pub mod opener;
#[cfg(unix)]
pub mod pages;
#[cfg(unix)]
pub mod prefs_store;
#[cfg(unix)]
pub mod rows;
#[cfg(unix)]
pub mod run;
#[cfg(unix)]
pub mod start;
pub mod text;
