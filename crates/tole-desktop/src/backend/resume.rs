//! Making a past task live again: one call on the serve, once per press, before
//! the task's driver starts.
//!
//! A task opened from a row of the session index that is not live is a history:
//! the serve streams events and takes prompts for a live session alone, and a
//! driver that follows a session that is not live parks on the serve's 404 and
//! probes every 30 to 40 s. So the app asks the serve to make it live first
//! (`POST /sessions {"resume": id}`) and starts the driver when the serve has
//! answered. The driver then finds a live session and streams at once, or, when
//! the answer was a refusal, a history it reads and says it cannot continue.
//!
//! # Safety
//!
//! A resume takes the session's writer lock and a live-session slot on the
//! serve for as long as the serve runs, on the owner's behalf, so:
//!
//! - **Only an explicit press asks** ([`Backend::open_past_task`], called for a
//!   row the owner pressed): never a listed row, never a reconnect. The state
//!   of a task's resume is kept for as long as the task is open, so a second
//!   press on its tab, a restart of the serve or a driver that is made again
//!   asks nothing; closing the tab and pressing the row again is a new press.
//! - **Only a row the index lists as not live** asks
//!   ([`SessionIndex::wants_resume`](tole_desktop_model::SessionIndex::wants_resume)),
//!   and only for an id the serve can have given. The serve answers a session
//!   that is live already with `alreadyLive` and changes nothing (a busy turn
//!   is never disturbed), which is success here too: an index that is a little
//!   old costs a call, never a second attach.
//! - **One call per open, off every caller's thread**, at most
//!   [`MAX_OPEN_TASKS`] out at once (closing and pressing again cannot pile
//!   them up), with the client's call bounds and no retry. Every outcome is a
//!   [`Resume`] the page can word, and every one ends the hold: a failed resume
//!   leaves the history readable.
//! - **A serve that was replaced** while the call was out says nothing of the
//!   new one: that is an [`Unreachable`](ResumeProblem::Unreachable) resume.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use tole_client::{Error, SessionOpened};
use tole_desktop_model::task::{Resume, ResumeProblem};

use super::shared::{Msg, Shared};
use super::tasks::OpenRefused;
use super::Backend;
use crate::driver::guard::guarded;
use crate::driver::task::MAX_OPEN_TASKS;

/// What the serve's answer means for the task.
pub(super) fn classify(answer: Option<Result<SessionOpened, Error>>, asked: &str) -> Resume {
    match answer {
        // A serve that answers about another session did not make this one live.
        Some(Ok(opened)) if opened.session_id == asked => Resume::None,
        Some(Ok(_)) => Resume::Failed(ResumeProblem::Refused),
        Some(Err(Error::Status { status, .. })) => Resume::Failed(ResumeProblem::of_status(status)),
        // Not answered, or the call panicked: whether the serve did anything is
        // not known.
        Some(Err(_)) | None => Resume::Failed(ResumeProblem::Unreachable),
    }
}

struct Entry {
    /// Which press this is: the answer of an older call for the same id (the tab
    /// was closed and the row pressed again) is not this one's.
    ticket: u64,
    state: Resume,
}

#[derive(Default)]
struct Book {
    next: u64,
    tasks: BTreeMap<String, Entry>,
}

/// The resume of each open past task. Locked for an edit of a few short
/// strings, never across a call. Only open tasks have an entry (at most
/// [`MAX_OPEN_TASKS`]): [`Backend::close_task`] removes it.
#[derive(Default)]
pub(super) struct Resumes {
    book: Mutex<Book>,
    /// Calls on the serve that are out.
    inflight: AtomicUsize,
}

impl Resumes {
    fn lock(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Start the resume of `id`: its ticket, or `None` when the task has one
    /// already (a task is asked about once for as long as it is open).
    fn begin(&self, id: &str) -> Option<u64> {
        let mut book = self.lock();
        if book.tasks.contains_key(id) {
            return None;
        }
        book.next += 1;
        let ticket = book.next;
        book.tasks.insert(
            id.to_owned(),
            Entry {
                ticket,
                state: Resume::Resuming,
            },
        );
        Some(ticket)
    }

    /// The call of `ticket` ended with `state`; ignored when the task was closed
    /// meanwhile (or closed and opened again: that is another ticket).
    fn finish(&self, id: &str, ticket: u64, state: Resume) {
        if let Some(entry) = self.lock().tasks.get_mut(id) {
            if entry.ticket == ticket {
                entry.state = state;
            }
        }
    }

    pub(super) fn forget(&self, id: &str) {
        self.lock().tasks.remove(id);
    }

    /// Whether the serve is being asked about `id`: its driver waits.
    pub(super) fn holds(&self, id: &str) -> bool {
        self.state(id).is_resuming()
    }

    pub(super) fn state(&self, id: &str) -> Resume {
        self.lock().tasks.get(id).map_or(Resume::None, |e| e.state)
    }
}

/// A place among the calls on the serve that may be out; dropping it gives it
/// back, on any path.
struct Place(Arc<Shared>);

impl Place {
    fn take(shared: &Arc<Shared>) -> Option<Place> {
        let before = shared.resumes.inflight.fetch_add(1, Ordering::SeqCst);
        if before >= MAX_OPEN_TASKS {
            shared.resumes.inflight.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Place(Arc::clone(shared)))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.resumes.inflight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Backend {
    /// Open `session`, a row the owner pressed, as a task, and make it live on
    /// the serve first when the session index lists it as not live (see the
    /// module docs for the rules). Returns at once: the task is open now (its
    /// tab and its slot), reads [`Resume::Resuming`] ([`task_resume`]) and has no
    /// driver until the serve has answered; then it has one, whatever the
    /// answer was, and [`task_resume`] says whether the serve refused.
    ///
    /// Anything that needs no resume is [`open_task`](Self::open_task): a task
    /// that is open, a session the index lists as live or does not list.
    ///
    /// Refused ([`OpenRefused`]) as `open_task` is, and with
    /// [`NotReady`](OpenRefused::NotReady) when a resume is needed and the serve
    /// is not ready to be asked: nothing is recorded, so no press waits for a
    /// serve that comes back.
    ///
    /// [`task_resume`]: Self::task_resume
    pub fn open_past_task(&self, session: &str) -> Result<(), OpenRefused> {
        if !self.is_running() {
            return Err(OpenRefused::Stopped);
        }
        let shared = &self.shared;
        let wants = !shared.tasks.contains(session)
            && self.session_index().index.wants_resume(session)
            && shared.resumes.state(session) == Resume::None;
        if !wants {
            return self.open_task(session);
        }
        let look = self.link.look();
        let attached = shared.current(&look).ok_or(OpenRefused::NotReady)?;
        if shared.tasks.list().len() >= MAX_OPEN_TASKS {
            return Err(OpenRefused::TooMany {
                max: MAX_OPEN_TASKS,
            });
        }
        // Held before the task is open, so the worker never sees it unheld.
        let Some(ticket) = shared.resumes.begin(session) else {
            return self.open_task(session);
        };
        if !matches!(shared.tasks.open(session), Ok(true)) {
            shared.resumes.forget(session);
            return self.open_task(session);
        }
        self.changed();
        let place = Place::take(shared);
        let (id, shared, link) = (session.to_owned(), Arc::clone(shared), self.link.clone());
        let (fan, inbox) = (Arc::clone(&self.fan), self.inbox.clone());
        let end = move |state: Resume| {
            shared.resumes.finish(&id, ticket, state);
            fan.mark();
            let _ = inbox.try_send(Msg::Wake);
        };
        let Some(place) = place else {
            end(Resume::Failed(ResumeProblem::Busy));
            return Ok(());
        };
        let job = {
            let (end, id) = (end.clone(), session.to_owned());
            move || {
                let _place = place;
                let answer = guarded(|| attached.api.resume_session(&id));
                let mut state = classify(answer, &id);
                if link.look().epoch != attached.epoch {
                    state = Resume::Failed(ResumeProblem::Unreachable);
                }
                end(state);
            }
        };
        let spawned = thread::Builder::new()
            .name("backend-resume".to_owned())
            .spawn(job);
        if spawned.is_err() {
            end(Resume::Failed(ResumeProblem::Refused));
        }
        Ok(())
    }

    /// Where the making live of `session` stands: [`Resume::Resuming`] while the
    /// serve is asked, [`Resume::Failed`] when it could not, [`Resume::None`]
    /// otherwise (also for a task that is not open or never needed it).
    pub fn task_resume(&self, session: &str) -> Resume {
        self.shared.resumes.state(session)
    }
}
