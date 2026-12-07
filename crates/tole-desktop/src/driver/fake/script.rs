//! What the fake serve holds: the queued replies of every call and the record
//! of the calls made. Split from `fake.rs` for the file-size cap; the
//! scripting methods are there and in the sibling modules.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender};

use tole_client::{
    ApprovalList, CancelReply, CronJobState, CronJobs, CronRuns, Decision, DecisionReply,
    Discussion, DiscussionEstimate, DiscussionList, DiscussionRequest, DiscussionResumed,
    DiscussionStarted, DiscussionStopped, EntriesPage, Error, InterruptReply, PromptReply, Result,
    SessionIndex, SessionOpened, SessionStatus, SkillsState, StreamItem, ToolsState,
};

use super::super::api::EventSource;
use super::refused;

/// What a scripted stream yields next.
pub(crate) enum Frame {
    Item(StreamItem),
    Fail(Error),
    /// The source panics.
    Panic,
}

pub(super) struct FakeSource(pub(super) Receiver<Frame>);

impl EventSource for FakeSource {
    fn next_item(&mut self) -> Result<Option<StreamItem>> {
        match self.0.recv() {
            Ok(Frame::Item(item)) => Ok(Some(item)),
            Ok(Frame::Fail(e)) => Err(e),
            Ok(Frame::Panic) => panic!("a scripted panic in a stream"),
            Err(_) => Ok(None),
        }
    }
}

pub(super) enum Scripted<T> {
    Now(Result<T>),
    Gate(Receiver<Result<T>>),
    /// The call panics.
    Panic,
}

impl<T> Scripted<T> {
    pub(super) fn settle(self) -> Result<T> {
        match self {
            Scripted::Now(r) => r,
            Scripted::Gate(rx) => rx.recv().unwrap_or_else(|_| Err(refused())),
            Scripted::Panic => panic!("a scripted panic in an Api call"),
        }
    }
}

pub(super) type Queue<T> = VecDeque<Scripted<T>>;

#[derive(Default)]
pub(super) struct Script {
    pub(super) lists: Queue<ApprovalList>,
    pub(super) decisions: Queue<DecisionReply>,
    pub(super) entries: Queue<EntriesPage>,
    pub(super) statuses: Queue<SessionStatus>,
    pub(super) prompts: Queue<PromptReply>,
    pub(super) cancels: Queue<CancelReply>,
    pub(super) interrupts: Queue<InterruptReply>,
    pub(super) decides: Queue<DecisionReply>,
    pub(super) indexes: Queue<SessionIndex>,
    pub(super) index_calls: Vec<Option<String>>,
    pub(super) skills: Queue<SkillsState>,
    pub(super) tools: Queue<ToolsState>,
    pub(super) cron_jobs: Queue<CronJobs>,
    pub(super) cron_runs: Queue<CronRuns>,
    pub(super) pauses: Queue<CronJobState>,
    pub(super) resumes: Queue<CronJobState>,
    pub(super) discussion_lists: Queue<DiscussionList>,
    pub(super) discussion_reads: Queue<Discussion>,
    pub(super) discussion_estimates: Queue<DiscussionEstimate>,
    pub(super) discussion_starts: Queue<DiscussionStarted>,
    pub(super) discussion_stops: Queue<DiscussionStopped>,
    pub(super) discussion_resumes: Queue<DiscussionResumed>,
    pub(super) discussions_calls: usize,
    pub(super) discussion_calls: Vec<String>,
    pub(super) estimate_calls: Vec<DiscussionRequest>,
    pub(super) start_calls: Vec<DiscussionRequest>,
    pub(super) stop_calls: Vec<String>,
    pub(super) discussion_resume_calls: Vec<String>,
    pub(super) creates: Queue<SessionOpened>,
    pub(super) settings: super::settings::Script,
    pub(super) care: super::care::Script,
    pub(super) create_calls: Vec<Option<String>>,
    pub(super) reopens: Queue<SessionOpened>,
    pub(super) reopen_calls: Vec<String>,
    pub(super) always_status: Option<SessionStatus>,
    pub(super) streams: HashMap<String, VecDeque<Receiver<Frame>>>,
    /// Senders of streams nobody scripted: they stay silent, open.
    pub(super) parked: Vec<Sender<Frame>>,
    pub(super) list_calls: Vec<Option<String>>,
    pub(super) decision_calls: Vec<(String, Decision, Option<String>)>,
    pub(super) entries_calls: Vec<u64>,
    pub(super) status_calls: usize,
    pub(super) prompt_calls: Vec<String>,
    pub(super) cancel_calls: usize,
    pub(super) interrupt_calls: Vec<String>,
    pub(super) decide_calls: Vec<(String, Decision)>,
    pub(super) skills_calls: usize,
    pub(super) tools_calls: usize,
    pub(super) cron_jobs_calls: usize,
    pub(super) cron_runs_calls: Vec<(String, usize)>,
    pub(super) pause_calls: Vec<String>,
    pub(super) resume_calls: Vec<String>,
    pub(super) opens: HashMap<String, usize>,
    pub(super) afters: Vec<u64>,
}
