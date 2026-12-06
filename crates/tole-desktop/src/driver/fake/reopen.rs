//! The scripting of the call that makes a past session live (`POST /sessions`
//! with a `resume`; `resumes` is the cron job's, this queue is `reopens`), and
//! the accessors of the index calls.

use std::sync::mpsc::{channel, Sender};

use tole_client::{Result, SessionOpened};

use super::{FakeApi, Scripted};

// Part of the scripting surface every driver's tests share.
#[allow(dead_code)]
impl FakeApi {
    scripted!(
        reopens,
        SessionOpened,
        reply_reopen,
        gate_reopen,
        panic_reopen
    );

    /// The session id asked for by every resume call, in order.
    pub(crate) fn reopen_ids(&self) -> Vec<String> {
        self.script().reopen_calls.clone()
    }

    /// The `cursor` of every `GET /sessions/index` call, in order.
    pub(crate) fn index_calls(&self) -> Vec<Option<String>> {
        self.script().index_calls.clone()
    }

    pub(crate) fn wait_index(&self, n: usize) {
        self.wait("GET /sessions/index calls", n, |s| s.index_calls.len());
    }

    pub(crate) fn wait_reopens(&self, n: usize) {
        self.wait("resume calls", n, |s| s.reopen_calls.len());
    }
}
