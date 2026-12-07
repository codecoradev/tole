//! tole-desktop: the native desktop client (#1028, part of #527).
//!
//! Two crates, so the logic is testable without a window and the compiler
//! keeps the toolkit out of it:
//!
//! - `tole-desktop-model`: view state, reducers, tokens and strings. No
//!   dependencies at all.
//! - this crate: [`ui`] renders the model. The only code that knows a GUI
//!   toolkit, and inside it only `ui/adapter.rs` names GPUI types (one place
//!   to touch on an upgrade). The toolkit is behind the `gpui` feature.
//!
//! The desktop is a client of `tole serve`. It never embeds the session host
//! and holds no agent logic (docs/desktop-design.md section 0, D2). Its one tole
//! dependency is the typed client `tole-client`.
//!
//! - [`supervisor`] (macOS and Linux): attaches to or starts the local serve.
//! - [`ai_key`] (macOS and Linux): the owner's AI service key: the OS keychain,
//!   the serve started with the key in its environment, and the state the
//!   window shows (no toolkit).
//! - [`adapter`]: pure functions from the typed client's values to the model's
//!   mirror types (no I/O, no toolkit).
//! - [`driver`] (macOS and Linux): the threads that call the client, feed the
//!   adapter and the model, and give the UI a plain-data view; the approvals
//!   driver is the first.
//! - [`backend`] (macOS and Linux): keeps the drivers true to the supervisor's
//!   serve (starts them when it is ready, stops them when it is not) and gives
//!   the UI one plain-data view to read.
//! - [`app`] (macOS and Linux): the boot. Starts the serve for the folder the
//!   app was started in, off the window's thread, keeps the backend following
//!   it, and gives the window the view, a change signal and the few commands
//!   it may call (no toolkit).
//! - [`cli`]: `--help` and `--version` of the binary. `main.rs` boots the
//!   [`app`], opens the window on it ([`ui::run`]) and ends the app in order
//!   when the window closes; where there is no [`app`] (not macOS or Linux) it
//!   opens the sample-data preview.

pub mod adapter;
#[cfg(unix)]
pub mod ai_key;
#[cfg(unix)]
pub mod app;
#[cfg(unix)]
pub mod backend;
pub mod cli;
#[cfg(unix)]
pub mod driver;
#[cfg(unix)]
pub mod supervisor;
pub mod ui;
