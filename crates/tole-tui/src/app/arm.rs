//! The approval prompt's arm delay (#1542): a key typed ahead of a prompt
//! must not answer it.
//!
//! The UI hands every key to an open prompt, so a user typing a steer draft
//! ("maybe ...", "ask ...") when a prompt appears, or a paste that arrives as
//! keys on a terminal without bracketed paste, would answer `y` or `a`. A
//! prompt therefore takes answers only after [`ARM_DELAY`] without a key:
//! a key that arrives earlier is dropped (it reaches neither the prompt nor the
//! editor) and starts the wait again, and so does any key that is not an
//! answer. `Esc` and `Ctrl+C` are never delayed: they deny at once.
//!
//! `a` (allow and always) also asks to be confirmed: the first `a` only
//! arms the confirmation, a second `a` after the delay saves the pattern.
//!
//! A held key cannot answer either (#1542 review): the OS's first auto-repeat
//! comes after about 250-660 ms, later than the quiet time, and on most
//! terminals a repeat looks like a press. Where the terminal reports repeats
//! (the kitty keyboard protocol, whose event types the guard asks for), a
//! repeat at a prompt is dropped and restarts the wait. Everywhere else the
//! same key pressed again within [`REPEAT_GUARD`] counts as held: it restarts
//! the wait instead of answering. So holding `y` after one prompt does not
//! answer the next, and holding `a` does not confirm "always".
//!
//! Time comes from an injected [`Clock`], so tests step it instead of sleeping.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{App, KeyPress};

/// Quiet time before a prompt takes an answer.
pub(crate) const ARM_DELAY: Duration = Duration::from_millis(400);

/// The same key again within this time is taken for an auto-repeat, not a
/// new press (it covers the default repeat delays of the common desktops).
pub(crate) const REPEAT_GUARD: Duration = Duration::from_secs(1);

/// Where the app reads the time (the real clock outside tests).
#[derive(Clone)]
pub(crate) struct Clock(Arc<dyn Fn() -> Instant + Send + Sync>);

impl Default for Clock {
    fn default() -> Self {
        Self(Arc::new(Instant::now))
    }
}

impl Clock {
    pub(crate) fn now(&self) -> Instant {
        (self.0)()
    }

    #[cfg(test)]
    pub(crate) fn new(f: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
}

impl App {
    /// (Re)start the wait: answers count from [`ARM_DELAY`] after now.
    pub(crate) fn arm_approval(&self) {
        self.answers_from.set(Some(self.clock.now() + ARM_DELAY));
    }

    /// A new prompt: nothing answers it until a finished frame has shown it
    /// and the wait after that frame is over.
    pub(crate) fn await_first_frame(&self) {
        self.prompt_shown.set(false);
        self.answers_from.set(None);
    }

    /// A frame has finished drawing (the loop calls this after the terminal
    /// write returned): the open prompt's wait starts with the first frame
    /// that showed it, so a stalled write cannot let a key typed during it
    /// answer a request nobody saw. A window without room for the question
    /// and its key line shows no prompt; only `Esc` and `Ctrl+C` answer (deny) there.
    pub(crate) fn frame_shown(&self) {
        let room = self.view_live_rows.get() >= 2;
        if self.approval.is_some() && room && !self.prompt_shown.get() {
            self.prompt_shown.set(true);
            self.arm_approval();
        }
    }

    /// Record a key press; whether it repeats the previous key within
    /// [`REPEAT_GUARD`] (a held key, as far as the UI can tell).
    pub(crate) fn note_key(&mut self, key: KeyPress) -> bool {
        let now = self.clock.now();
        let held = self
            .last_key
            .is_some_and(|(k, t)| k == key && now.saturating_duration_since(t) < REPEAT_GUARD);
        self.last_key = Some((key, now));
        held
    }

    /// Whether the open prompt is still waiting out its delay.
    pub(crate) fn arming(&self) -> bool {
        self.approval.is_some() && self.too_early()
    }

    /// Whether an answer now would come before the wait is over (the prompt
    /// itself is out of `self.approval` while a key is being handled).
    pub(crate) fn too_early(&self) -> bool {
        !self.prompt_shown.get()
            || self
                .answers_from
                .get()
                .is_some_and(|t| self.clock.now() < t)
    }

    /// The last frame showed a prompt that was still arming and it has armed
    /// since: the loop draws again so the answer keys appear.
    pub(crate) fn arm_redraw_due(&self) -> bool {
        self.drawn_arming.get() && !self.arming()
    }

    /// Tests: the wait is over and the last key long released, the next
    /// key counts.
    #[cfg(test)]
    pub(crate) fn skip_arming(&mut self) {
        self.answers_from.set(None);
        self.prompt_shown.set(true);
        self.last_key = None;
    }

    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }
}
