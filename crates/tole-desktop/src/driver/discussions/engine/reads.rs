//! The reads: the list, the helpers, the open discussion and the probes for
//! whether anything drives an open row. When each call starts, what its answer
//! does to the view, and what a loss of knowledge does.
//!
//! A page that shows rows keeps them when a read fails or goes stale, marked
//! failed by the model's load state: old rows are drawn under a failed marker,
//! never as the current list. A refresh that starts on a ready view leaves it
//! ready (a refresh of a few milliseconds must not flicker).

use tole_client::{Discussion, DiscussionList, Error, Profiles};
use tole_desktop_model::discussions::DiscussionId;
use tole_desktop_model::Load;

use super::{
    millis, CallId, Effect, Engine, Now, Out, ReadJob, DETAIL_OPEN, DETAIL_SHUT, PROBE_PACE,
    PROFILES_REFRESH, REPROBE_EVERY, STALE,
};
use crate::adapter::discussions as adapt;

impl Engine {
    // ---- the list ----

    pub(super) fn begin_list(&mut self, now: Now, out: &mut Out) -> bool {
        if !self.list.may_start(now.mono) {
            return false;
        }
        let Some(id) = self.calls.next() else {
            self.list.want = false;
            return false;
        };
        let mut shared = self.store.lock();
        let first = shared.view.list.load == Load::Idle;
        if first {
            shared.view.list.load = Load::Loading;
        }
        drop(shared);
        self.list.started(id, now.mono);
        out.effects.push(Effect::Read(id, ReadJob::List));
        first
    }

    pub(super) fn list_loaded(
        &mut self,
        id: CallId,
        result: Result<DiscussionList, Error>,
        now: Now,
    ) -> bool {
        if self.list.out != Some(id) {
            return false;
        }
        self.list.out = None;
        if self.list.current != Some(id) {
            return false;
        }
        // Mapping and cleaning a large answer takes time: done on a copy with
        // no lock held (only this thread changes the view).
        let mut list = self.store.lock().view.list.clone();
        match &result {
            Ok(answer) => {
                let (rows, more) = adapt::rows(answer);
                list.loaded_more(rows, more);
                self.list.succeeded(now.mono, self.refresh);
                self.fill = true;
                self.next_reprobe
                    .get_or_insert(now.mono.saturating_add(millis(REPROBE_EVERY)));
            }
            Err(error) => {
                list.failed(&error.to_string());
                self.list.failed(now.mono);
            }
        }
        self.store.lock().view.list = list;
        true
    }

    pub(super) fn lose_list(&mut self, drop_call: bool) -> bool {
        let mut shared = self.store.lock();
        let shown = shared.view.list.load == Load::Ready;
        if shown {
            shared.view.list.failed(STALE);
        }
        drop(shared);
        self.list.lost(drop_call);
        shown
    }

    // ---- the helpers ----

    pub(super) fn begin_profiles(&mut self, now: Now, out: &mut Out) -> bool {
        if !self.profiles.may_start(now.mono) {
            return false;
        }
        let Some(id) = self.calls.next() else {
            self.profiles.want = false;
            return false;
        };
        let mut shared = self.store.lock();
        let first = shared.view.helpers.load == Load::Idle;
        if first {
            shared.view.helpers.load = Load::Loading;
        }
        drop(shared);
        self.profiles.started(id, now.mono);
        out.effects.push(Effect::Read(id, ReadJob::Profiles));
        first
    }

    pub(super) fn profiles_loaded(
        &mut self,
        id: CallId,
        result: Result<Profiles, Error>,
        now: Now,
    ) -> bool {
        if self.profiles.out != Some(id) {
            return false;
        }
        self.profiles.out = None;
        if self.profiles.current != Some(id) {
            return false;
        }
        let mut helpers = self.store.lock().view.helpers.clone();
        match &result {
            Ok(answer) => {
                helpers.loaded(adapt::profiles(answer));
                self.profiles.succeeded(now.mono, PROFILES_REFRESH);
            }
            Err(error) => {
                helpers.failed(&error.to_string());
                self.profiles.failed(now.mono);
            }
        }
        self.store.lock().view.helpers = helpers;
        true
    }

    pub(super) fn lose_profiles(&mut self, drop_call: bool) -> bool {
        let mut shared = self.store.lock();
        let shown = shared.view.helpers.load == Load::Ready;
        if shown {
            shared.view.helpers.failed(STALE);
        }
        drop(shared);
        self.profiles.lost(drop_call);
        shown
    }

    // ---- the open discussion ----

    /// Follow `id`, or none. The same one again asks for a fresh read and keeps
    /// what is shown; another empties the report until its first answer.
    pub(super) fn select(&mut self, id: Option<DiscussionId>) -> bool {
        let mut shared = self.store.lock();
        if shared.view.report.id == id {
            drop(shared);
            if id.is_some() {
                self.detail.asap = true;
            }
            return false;
        }
        shared.view.select(id.clone());
        drop(shared);
        self.followed = id;
        // The call that may be out is for the old one: its answer is ignored.
        self.detail.lost(true);
        if self.followed.is_some() {
            self.detail.asap = true;
        } else {
            self.detail.want = false;
        }
        true
    }

    pub(super) fn begin_detail(&mut self, now: Now, out: &mut Out) -> bool {
        if !self.detail.may_start(now.mono) {
            return false;
        }
        let Some(did) = self.followed.clone() else {
            self.detail.want = false;
            return false;
        };
        let Some(id) = self.calls.next() else {
            self.detail.want = false;
            return false;
        };
        self.detail.started(id, now.mono);
        out.effects.push(Effect::Read(id, ReadJob::Detail(did)));
        false
    }

    pub(super) fn detail_loaded(
        &mut self,
        id: CallId,
        did: &DiscussionId,
        result: Result<Discussion, Error>,
        now: Now,
    ) -> bool {
        if self.detail.out != Some(id) {
            return false;
        }
        self.detail.out = None;
        if self.detail.current != Some(id) {
            return false;
        }
        if self.followed.as_ref() != Some(did) {
            self.detail.lost(true);
            return false;
        }
        let mut view = self.store.lock().view.clone();
        let mut open = false;
        let ok = match &result {
            Ok(answer) => {
                // Only an answer for this id that the model can use is a
                // success; the report shown before does not count.
                if view.report_loaded(adapt::discussion(answer)) {
                    open = view.shown_report().is_some_and(|r| r.standing.is_open());
                    true
                } else {
                    view.report_failed(did, "the answer could not be read");
                    false
                }
            }
            Err(error) => {
                view.report_failed(did, &error.to_string());
                false
            }
        };
        if ok {
            let every = if open { DETAIL_OPEN } else { DETAIL_SHUT };
            self.detail.succeeded(now.mono, every);
        } else {
            self.detail.failed(now.mono);
        }
        self.store.lock().view = view;
        true
    }

    pub(super) fn lose_detail(&mut self, drop_call: bool) -> bool {
        let mut shared = self.store.lock();
        let shown = shared.view.report.load == Load::Ready;
        if shown {
            if let Some(id) = shared.view.report.id.clone() {
                shared.view.report_failed(&id, STALE);
            }
        }
        drop(shared);
        self.detail.lost(drop_call);
        if self.followed.is_none() {
            self.detail.want = false;
        }
        shown
    }

    // ---- the probes ----

    /// When a round of probes is due, queue the open rows to read: the ones
    /// without a usable reading after a new list, every one on the timer (the
    /// list holds at most 200 rows, and one probe is out at a time).
    pub(super) fn plan_probes(&mut self, now: Now) {
        let timer = self.next_reprobe.is_some_and(|t| now.mono >= t);
        if !(self.fill || timer) || !self.probes.is_empty() || self.probe_out.is_some() {
            return;
        }
        let shared = self.store.lock();
        let wanted = shared
            .view
            .list
            .rows
            .iter()
            .filter(|r| r.standing.is_open() && (timer || r.live_unread()))
            .map(|r| r.id.clone())
            .collect::<Vec<_>>();
        drop(shared);
        self.probes.extend(wanted);
        self.fill = false;
        if timer {
            self.next_reprobe = Some(now.mono.saturating_add(millis(REPROBE_EVERY)));
        }
    }

    /// What the probe that is out says is not believed when it comes.
    pub(super) fn distrust_probe(&mut self) {
        if let Some((_, _, trusted)) = &mut self.probe_out {
            *trusted = false;
        }
    }

    pub(super) fn begin_probe(&mut self, now: Now, out: &mut Out) -> bool {
        if self.probe_out.is_some() || now.mono < self.next_probe {
            return false;
        }
        while let Some(did) = self.probes.pop_front() {
            let still_open = self
                .store
                .lock()
                .view
                .list
                .rows
                .iter()
                .any(|r| r.id == did && r.standing.is_open());
            if !still_open {
                continue;
            }
            let Some(id) = self.calls.next() else {
                self.probes.clear();
                return false;
            };
            self.probe_out = Some((id, did.clone(), true));
            self.next_probe = now.mono.saturating_add(millis(PROBE_PACE));
            out.effects.push(Effect::Read(id, ReadJob::Probe(did)));
            break;
        }
        false
    }

    /// A probe's answer says whether that discussion runs; a failure leaves it
    /// unread until the next round.
    pub(super) fn probe_loaded(
        &mut self,
        id: CallId,
        did: &DiscussionId,
        result: Result<Discussion, Error>,
    ) -> bool {
        match &self.probe_out {
            Some((call, asked, trusted)) if *call == id && asked == did => {
                let trusted = *trusted;
                self.probe_out = None;
                if !trusted {
                    return false;
                }
            }
            _ => return false,
        }
        let mut view = self.store.lock().view.clone();
        match result {
            Ok(answer) if view.probe_loaded(did, adapt::discussion(&answer)) => {}
            // No usable answer for that id: its old reading is not trusted.
            _ => view.list.live_forget(did),
        }
        let changed = view != self.store.lock().view;
        self.store.lock().view = view;
        changed
    }
}
