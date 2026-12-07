//! Reading the session's usage for the side panel: `GET /status`, once after
//! the history is in and once after every turn that ends, and passively from
//! every other status answer.
//!
//! The serve answers the usage report as `null` while a turn holds the session
//! (the snapshot it has then is the last one, marked stale), so a read that
//! finds no report is asked again after a short wait, a few times, and then
//! left: the next turn's end asks again. A read that fails is asked again with
//! a growing wait up to the same bound. The read shares the status lane with
//! the watchers' polls and always waits for it (single flight); a read counts
//! only if it started after the last reason to read (`token`).
//!
//! The figures are the adapter's (`panel_usage`): unknown stays unknown. They
//! go to `Facts::usage`, which the view hands the panel; a driver that has not
//! read yet gives the panel nothing, and the tab says "not read yet".

use std::time::Duration;

use tole_client::{Error, SessionStatus};
use tole_desktop_model::task::PanelUsage;

use super::{millis, Effect, Engine, Now, Out};
use crate::adapter::task::panel_usage;
use crate::driver::task::calls::{Call, Lane};

/// How long after a reason to read the read is made: the turn that ended is
/// let go of by the serve.
const SETTLE: Duration = Duration::from_millis(300);
/// The first wait after a read that found nothing, doubled each time.
const RETRY: Duration = Duration::from_secs(2);
/// Reads that find nothing in a row before the driver leaves it to the next
/// reason.
pub(in crate::driver::task) const MAX_TRIES: u32 = 5;

#[derive(Default)]
pub(super) struct Usage {
    want: bool,
    not_before: u64,
    tries: u32,
    /// Bumped by every reason to read: only the read of this token counts.
    token: u64,
    /// The model was busy at the last look: its end is a reason to read.
    was_busy: bool,
}

impl Usage {
    /// A reason to read the usage, soon.
    pub(super) fn want(&mut self, now: Now) {
        self.want = true;
        self.tries = 0;
        self.not_before = now.mono.saturating_add(millis(SETTLE));
        self.token = self.token.wrapping_add(1);
    }
}

impl Engine {
    /// A turn that ended is a reason to read the usage.
    pub(super) fn usage_sync(&mut self, now: Now) {
        let busy = self.store.lock().task.run.busy;
        let ended = self.usage.was_busy && !busy;
        self.usage.was_busy = busy;
        if ended {
            self.usage.want(now);
        }
    }

    pub(super) fn usage_next(&mut self, now: Now, out: &mut Out) {
        let u = &self.usage;
        if !(u.want && now.mono >= u.not_before) || self.hist.reading() {
            return;
        }
        if self.store.lock().task.run.closed {
            self.usage.want = false;
            return;
        }
        if self.take_lane(Lane::Status) {
            let token = self.usage.token;
            // Not again until the answer is in.
            self.usage.not_before = u64::MAX;
            out.effects
                .push(Effect::Call(Lane::Status, Call::Usage { token }));
        }
    }

    pub(super) fn usage_reply(
        &mut self,
        token: u64,
        reply: Result<SessionStatus, Error>,
        now: Now,
    ) -> bool {
        self.free_lane(Lane::Status);
        if token != self.usage.token {
            return false; // stale: the read for the newer reason follows
        }
        if let Ok(status) = &reply {
            if let Some(usage) = panel_usage(status) {
                self.usage.want = false;
                return self.keep_usage(usage);
            }
        }
        // Nothing to keep: the serve gave no report (a turn holds the session)
        // or did not answer.
        self.usage.tries = self.usage.tries.saturating_add(1);
        if self.usage.tries >= MAX_TRIES {
            self.usage.want = false;
        } else {
            let wait = RETRY.saturating_mul(1 << (self.usage.tries - 1).min(4));
            self.usage.not_before = now.mono.saturating_add(millis(wait));
        }
        false
    }

    /// Every status answer says what the session used, whoever asked.
    pub(super) fn note_usage(&mut self, status: &SessionStatus) -> bool {
        match panel_usage(status) {
            Some(usage) => self.keep_usage(usage),
            None => false,
        }
    }

    /// Every status answer also states the task's care (`None` when it states
    /// none or a word this window does not know).
    pub(super) fn note_care(&mut self, status: &SessionStatus) {
        let stated = tole_desktop_model::task::TaskCare::stated(status.care.as_deref());
        self.store.lock().facts.care = stated;
    }

    /// Put `usage` in the facts the view reads; whether it changed.
    fn keep_usage(&mut self, usage: PanelUsage) -> bool {
        let mut shared = self.store.lock();
        let changed = shared.facts.usage != Some(usage);
        shared.facts.usage = Some(usage);
        changed
    }
}
