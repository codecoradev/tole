//! The scripting of `POST /sessions/{id}/care` of the fake serve. The trait
//! method is in the parent.

use tole_client::{CareReply, Result};

use super::{FakeApi, Queue, Scripted};

/// What the route was told to answer, and what it was asked.
#[derive(Default)]
pub(super) struct Script {
    pub(super) replies: Queue<CareReply>,
    /// The session and the word of each request, in order.
    pub(super) calls: Vec<(String, String)>,
}

// Part of the scripting surface every driver's tests share.
#[allow(dead_code)]
impl FakeApi {
    pub(crate) fn reply_care(&self, r: Result<CareReply>) {
        self.script().care.replies.push_back(Scripted::Now(r));
    }

    /// The `(session, level word)` of every care request made.
    pub(crate) fn care_calls(&self) -> Vec<(String, String)> {
        self.script().care.calls.clone()
    }
}
