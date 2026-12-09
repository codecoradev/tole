//! The first-setup and recovery moments, drawn (boards S1, S11 and S12, issue
//! #1037), over the model's [`tole_desktop_model::moment`].
//!
//! What the window says when Tole is not there yet, is coming back, cannot be
//! signed in to, or was only partly read, and the one next step it offers, to a
//! person who is not technical: plain words, one clear next step, never a wall
//! of status. The words, the checklist, the tone and the one next step are the
//! model's; this draws them.
//!
//! Two ways to show a moment, decided by the model
//! ([`Placement`](tole_desktop_model::Placement)):
//!
//! - [`page`]: the whole content region, in the place of the page (Starting,
//!   Connecting, Stopping, Stopped, NotSignedIn, Failed, Unreachable,
//!   NothingConfigured). The page has nothing true to show then.
//! - [`card`]: a card above the page (Reconnecting, Stale), which keeps its
//!   last-known rows: they are real, only maybe not current.
//!
//! A preview and a ready window draw nothing new.
//!
//! What it adds to the keyboard order is at most one stop, the button of a
//! moment that has one ([`focus::Stop::Moment`](crate::focus::Stop)); the
//! notice does not draw the same button while a moment does ([`state`]), so one
//! button, one stop and one press for one action. Every mark is hidden from the
//! accessibility tree; the region is labelled by `MomentView::label` and each
//! step says its state in words.
//!
//! **What is not drawn, on purpose.** The AI service key has no form, no "Check
//! my key" button and no chooser of an AI service. The serve has no route for
//! keys (config and secrets are the owner's file, docs/faces.md) and the window
//! cannot read whether one is saved, so the checklist says "Unknown" with the
//! model's note and nothing here pretends otherwise. The four moments inside a
//! task of board S12 (a question, a problem, the end of a task, coming back
//! after a crash) wait for a question tool, a list of files and a resume
//! wording (desktop/README.md).
//!
//! Nothing from outside is drawn raw: a serve's last words reach the lines
//! through the model, cleaned and cut (`plain::printable`), and no key is made
//! from text.

pub mod card;
mod fixtures;
pub mod keys;
mod marks;
pub mod page;
mod parts;
pub mod scenes;
mod state;

pub(crate) use parts::mark;
pub use state::{press_of, views_made};
