//! The app behind the window, as the host sees it, and the slot that holds it.
//!
//! [`Live`] is the whole contract between this host and the headless app of
//! `tole-desktop`: the window's own trait, `tole_desktop::ui::Source` (what the
//! GPUI window reads and calls), plus the two things only a host that owns the
//! event loop needs: a wake-up for the loop, and ending the app in order.
//! [`App`] is the one real implementation; the tests have a double.
//!
//! The [`Slot`] holds the live app for as long as it runs. Two handles to it
//! exist: the window's state (which reads and calls through it every frame) and
//! the end of `main` (which ends the app when the window is gone), so neither
//! has to win a race to own the app. Ending takes the app out of the slot, so it
//! happens once however many paths ask for it.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use tole_desktop::app::{App, Limits};
use tole_desktop::ui::Source;

/// What the event loop gives the app to wake it: cheap, never blocks, any thread.
pub type Wake = Box<dyn Fn() + Send + Sync>;

/// The app behind the window.
pub trait Live: Source {
    /// Call `wake` whenever the app has something new to show (it runs on the
    /// app's own threads, so it may only ask the loop to look). `false` when the
    /// app already has a wake-up.
    fn set_wake(&self, wake: Wake) -> bool;

    /// End the app in order and say how it went, in one line for stderr.
    fn quit(self: Box<Self>) -> String;
}

impl Live for App {
    fn set_wake(&self, wake: Wake) -> bool {
        self.signal().set_wake(wake)
    }

    /// The backend is shut down, the link closed, the serve let go of (it keeps
    /// running), each within the bound of [`Limits::default`]; what did not
    /// finish in time is in the report and ends with the process.
    fn quit(self: Box<Self>) -> String {
        format!("{:?}", App::quit(*self, Limits::default()))
    }
}

/// Where the live app is kept while the window runs. Not `Send`: the window's
/// thread owns it.
#[derive(Default)]
pub struct Slot {
    live: RefCell<Option<Box<dyn Live>>>,
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot")
            .field("live", &self.is_live())
            .finish()
    }
}

impl Slot {
    /// An empty slot, shared by the window's state and by `main`.
    pub fn new() -> Rc<Slot> {
        Rc::default()
    }

    /// Put the app in the slot. An app that is there is ended first (the
    /// report is dropped: this is for a host that starts one app per run).
    pub fn install(&self, live: Box<dyn Live>) {
        let before = self.live.borrow_mut().replace(live);
        if let Some(old) = before {
            let _ = old.quit();
        }
    }

    /// Whether an app is running in the slot.
    pub fn is_live(&self) -> bool {
        self.live.borrow().is_some()
    }

    /// Call `f` with the app; `None` when there is none (it could not start, or
    /// it was ended).
    pub fn with<R>(&self, f: impl FnOnce(&dyn Live) -> R) -> Option<R> {
        self.live.borrow().as_deref().map(f)
    }

    /// End the app, once: the report of the first call, `None` after it and
    /// when there never was an app. Takes the app out before ending it, so a
    /// press that arrives meanwhile finds nothing to call.
    pub fn quit(&self) -> Option<String> {
        let live = self.live.borrow_mut().take()?;
        Some(live.quit())
    }
}
