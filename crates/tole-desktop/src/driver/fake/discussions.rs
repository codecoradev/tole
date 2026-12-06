//! The scripting of the discussions calls of the fake serve: the list, one
//! discussion, the helpers, the dry run, start, stop and resume. The trait
//! methods are in the parent.

use std::sync::mpsc::{channel, Sender};

use tole_client::{
    Discussion, DiscussionEstimate, DiscussionList, DiscussionRequest, DiscussionResumed,
    DiscussionStarted, DiscussionStopped, Profiles, Result,
};

use super::{FakeApi, Scripted};

// Part of the scripting surface every driver's tests share.
#[allow(dead_code)]
impl FakeApi {
    scripted!(
        discussion_lists,
        DiscussionList,
        reply_discussions,
        gate_discussions,
        panic_discussions
    );
    scripted!(
        discussion_reads,
        Discussion,
        reply_discussion,
        gate_discussion,
        panic_discussion
    );
    scripted!(
        profile_lists,
        Profiles,
        reply_profiles,
        gate_profiles,
        panic_profiles
    );
    scripted!(
        discussion_estimates,
        DiscussionEstimate,
        reply_estimate,
        gate_estimate,
        panic_estimate
    );
    scripted!(
        discussion_starts,
        DiscussionStarted,
        reply_start,
        gate_start,
        panic_start
    );
    scripted!(
        discussion_stops,
        DiscussionStopped,
        reply_stop,
        gate_stop,
        panic_stop
    );
    scripted!(
        discussion_resumes,
        DiscussionResumed,
        reply_discussion_resume,
        gate_discussion_resume,
        panic_discussion_resume
    );

    /// How many `GET /discussions` calls were made.
    pub(crate) fn discussions_calls(&self) -> usize {
        self.script().discussions_calls
    }

    /// The id of every `GET /discussions/{id}` call.
    pub(crate) fn discussion_calls(&self) -> Vec<String> {
        self.script().discussion_calls.clone()
    }

    pub(crate) fn profiles_calls(&self) -> usize {
        self.script().profiles_calls
    }

    /// The body of every dry run.
    pub(crate) fn estimate_calls(&self) -> Vec<DiscussionRequest> {
        self.script().estimate_calls.clone()
    }

    /// The body of every start.
    pub(crate) fn start_calls(&self) -> Vec<DiscussionRequest> {
        self.script().start_calls.clone()
    }

    /// The id of every stop.
    pub(crate) fn stop_calls(&self) -> Vec<String> {
        self.script().stop_calls.clone()
    }

    /// The id of every resume.
    pub(crate) fn discussion_resume_calls(&self) -> Vec<String> {
        self.script().discussion_resume_calls.clone()
    }

    pub(crate) fn wait_discussions(&self, n: usize) {
        self.wait("GET /discussions calls", n, |s| s.discussions_calls);
    }

    pub(crate) fn wait_discussion_reads(&self, n: usize) {
        self.wait("GET /discussions/{id} calls", n, |s| {
            s.discussion_calls.len()
        });
    }

    pub(crate) fn wait_profiles(&self, n: usize) {
        self.wait("GET /profiles calls", n, |s| s.profiles_calls);
    }

    pub(crate) fn wait_estimates(&self, n: usize) {
        self.wait("estimate calls", n, |s| s.estimate_calls.len());
    }

    pub(crate) fn wait_starts(&self, n: usize) {
        self.wait("start calls", n, |s| s.start_calls.len());
    }

    pub(crate) fn wait_stops(&self, n: usize) {
        self.wait("stop calls", n, |s| s.stop_calls.len());
    }

    pub(crate) fn wait_discussion_resumes(&self, n: usize) {
        self.wait("discussion resume calls", n, |s| {
            s.discussion_resume_calls.len()
        });
    }
}
