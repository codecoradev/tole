//! The bodies of the driver's I/O threads. None decides anything: they block on
//! a call and report what came back to the worker as an [`Input`].
//!
//! Each ends when the stop signal is raised, or when the worker is gone (its
//! inbox, or the channel it feeds this thread through, is closed).
//!
//! A panic never goes unnoticed. A panic inside an `Api` call is caught where
//! the call is made and becomes the failure of that call: a read is retried, an
//! action is reported as "no answer" and never repeated. A panic anywhere else
//! in a thread is caught by `run_guarded`, which tells the worker
//! (`ThreadFailed`); the worker then ends the driver, which leaves the view not
//! loaded.

use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;

use super::engine::{Act, Acted, CallId, Input, ReadJob};
use crate::adapter::discussions::{call_result, discussion_request, estimate, started};
use crate::driver::api::Api;
use crate::driver::clock::Shutdown;
use crate::driver::guard::{guarded, panicked};

/// Runs the reads the engine asks for, one at a time. The answer is sent
/// whatever it is (a full inbox waits: an answer is never dropped).
pub(super) fn reader(
    api: Arc<dyn Api>,
    jobs: Receiver<(CallId, ReadJob)>,
    inbox: SyncSender<Input>,
    stop: Shutdown,
) {
    for (id, job) in jobs {
        if stop.is_set() {
            return;
        }
        let input = match job {
            ReadJob::List => Input::List(id, run(|| api.discussions())),
            ReadJob::Profiles => Input::Profiles(id, run(|| api.profiles())),
            ReadJob::Detail(did) => {
                let result = run(|| api.discussion(did.as_str()));
                Input::Detail(id, did, result)
            }
            ReadJob::Probe(did) => {
                let result = run(|| api.discussion(did.as_str()));
                Input::Probe(id, did, result)
            }
        };
        if inbox.send(input).is_err() {
            return;
        }
    }
}

fn run<T>(call: impl FnOnce() -> Result<T, tole_client::Error>) -> Result<T, tole_client::Error> {
    guarded(call).unwrap_or_else(|| Err(panicked()))
}

/// Sends the owner's calls the engine asks for, one at a time, each once:
/// whatever comes back, a call is never repeated here.
pub(super) fn actor(
    api: Arc<dyn Api>,
    jobs: Receiver<(CallId, Act)>,
    inbox: SyncSender<Input>,
    stop: Shutdown,
) {
    for (id, act) in jobs {
        if stop.is_set() {
            return;
        }
        let acted = match act {
            Act::Estimate(r) => {
                let result = guarded(|| api.estimate_discussion(&discussion_request(&r)));
                Acted::Estimated(r, call_result(result, estimate))
            }
            Act::Start(r) => {
                let result = guarded(|| api.start_discussion(&discussion_request(&r)));
                Acted::Started(r, call_result(result, started))
            }
            Act::Stop(did) => {
                let result = guarded(|| api.stop_discussion(did.as_str()));
                Acted::Stopped(did, call_result(result, |_| ()))
            }
            Act::Resume(did) => {
                let result = guarded(|| api.resume_discussion(did.as_str()));
                Acted::Resumed(did, call_result(result, |_| ()))
            }
        };
        if inbox.send(Input::Acted(id, acted)).is_err() {
            return;
        }
    }
}
