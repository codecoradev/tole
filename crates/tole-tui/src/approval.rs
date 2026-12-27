//! Approval requests: what a UI shows and decides on, and where the verdict
//! goes. [`ApprovalRequest`] is the question, [`Pending`] a request waiting
//! for its answer (dropping it unanswered denies), [`Prompter`] the handle an
//! approval source uses to put requests in front of the UI.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use tole_core::action_summary::ActionSummary;
use tole_core::approval::Verdict;
use tole_core::tool::Risk;

use crate::one_line;

/// What a UI shows and decides on for one approval, whoever asked (#526): an
/// in-process turn ([`Prompter::ask`]) or a remote source such as a server's
/// `/approvals` queue ([`Prompter::post`]). It carries the risk tier, so the
/// rule that a `Destructive` call is never "allowed always" lives in one place
/// instead of in each UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    text: String,
    risk: Risk,
    summary: Option<ActionSummary>,
    always: Option<String>,
    /// Where an "always" answer saves the pattern, when the source names it.
    saved_to: Option<String>,
    /// See [`ApprovalRequest::with_note`]; empty for none.
    note: String,
}

/// What the human chose: this call only, this call and every later one the
/// offered pattern covers (#1490), or no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Once,
    Always,
    Deny,
}

impl From<Verdict> for Answer {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Allow => Self::Once,
            Verdict::Deny => Self::Deny,
        }
    }
}

impl ApprovalRequest {
    /// `text` is reduced to one safe line (control characters removed).
    pub fn new(text: impl AsRef<str>, risk: Risk) -> Self {
        Self {
            text: one_line(text.as_ref()),
            risk,
            summary: None,
            always: None,
            saved_to: None,
            note: String::new(),
        }
    }

    /// Offer the "always" answer, worded as `label` (the pattern and where it
    /// is saved). Ignored for a `Destructive` request.
    pub fn with_always(mut self, label: impl AsRef<str>) -> Self {
        self.always = (!self.is_destructive()).then(|| one_line(label.as_ref()));
        self
    }

    /// Name where an "always" answer saves the pattern (#1544): the prompt
    /// shows it with the pattern, before `a` can answer.
    pub fn saved_to(mut self, target: impl AsRef<str>) -> Self {
        self.saved_to = Some(one_line(target.as_ref()));
        self
    }

    /// A sentence the HOST adds about this call (#1517). It is shown on rows of
    /// its own in the prompt, where nothing in the text (a command, a path) can
    /// pass for it, and before the text in the transcript, whose wrapped rows
    /// are not marked. Empty: no note.
    pub fn with_note(mut self, note: impl AsRef<str>) -> Self {
        self.note = one_line(note.as_ref().trim());
        self
    }

    /// The note of [`Self::with_note`], if there is one.
    pub fn note(&self) -> Option<&str> {
        (!self.note.is_empty()).then_some(self.note.as_str())
    }

    /// The label of the offered "always" answer, if there is one.
    pub fn always(&self) -> Option<&str> {
        self.always.as_deref()
    }

    /// What a prompt shows for the offered "always" answer: the label and,
    /// when the source named it, where it is saved.
    pub fn always_shown(&self) -> Option<String> {
        let a = self.always.as_deref()?;
        Some(match &self.saved_to {
            Some(t) => format!("{a} — saved to {t}"),
            None => a.to_string(),
        })
    }

    /// A request worded by the shared summary (#1041): the plain-language line
    /// first (what it does, its effect), then `detail` exactly as the prompt
    /// showed it before (`<tool>: <the tool's whole text> → <target>`), never
    /// cut. The structured fields are those every other face shows.
    pub fn from_summary(summary: ActionSummary, detail: &str, risk: Risk) -> Self {
        Self {
            text: one_line(&format!("{} :: {detail}", summary.sentence())),
            risk,
            summary: Some(summary),
            always: None,
            saved_to: None,
            note: String::new(),
        }
    }

    /// The structured summary, when the source had one.
    pub fn summary(&self) -> Option<&ActionSummary> {
        self.summary.as_ref()
    }

    /// What is being asked, as one line.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn risk(&self) -> Risk {
        self.risk
    }

    pub fn is_destructive(&self) -> bool {
        self.risk == Risk::Destructive
    }

    /// Whether a UI may offer to allow this kind of call from now on. Never for
    /// `Destructive`: it is asked every time (the approver never allowlists it).
    pub fn can_allow_always(&self) -> bool {
        !self.is_destructive()
    }
}

/// An approval waiting for an answer: the request plus where the verdict goes.
/// The verdict is delivered exactly once, and **dropping the `Pending`
/// unanswered denies** (fail closed), so a cancelled turn, a vanished UI or a
/// dropped connection can never leave a call allowed.
pub struct Pending {
    pub(crate) request: ApprovalRequest,
    reply: Option<Box<dyn FnOnce(Answer) + Send>>,
    /// A line for the transcript instead of a question (see [`Prompter::note`]).
    pub(crate) notice: Option<String>,
}

impl Pending {
    pub fn new(request: ApprovalRequest, reply: impl FnOnce(Verdict) + Send + 'static) -> Self {
        Self::with_answer(request, move |a| {
            reply(if a == Answer::Once {
                Verdict::Allow
            } else {
                Verdict::Deny
            })
        })
    }

    /// Like [`new`](Self::new), for a source that offers "always".
    pub fn with_answer(
        request: ApprovalRequest,
        reply: impl FnOnce(Answer) + Send + 'static,
    ) -> Self {
        Self {
            request,
            reply: Some(Box::new(reply)),
            notice: None,
        }
    }

    /// A transcript line that travels the approval channel: it asks nothing.
    fn notice(text: &str) -> Self {
        let mut p = Self::with_answer(ApprovalRequest::new(text, Risk::ReadOnly), |_| {});
        p.notice = Some(one_line(text));
        p
    }

    pub fn request(&self) -> &ApprovalRequest {
        &self.request
    }

    /// Answer and consume.
    pub(crate) fn resolve(self, verdict: Verdict) {
        self.resolve_answer(verdict.into());
    }

    pub(crate) fn resolve_answer(mut self, answer: Answer) {
        if let Some(reply) = self.reply.take() {
            // "Always" only when it was offered: anything else is a denial.
            let ok = answer != Answer::Always || self.request.always.is_some();
            reply(if ok { answer } else { Answer::Deny });
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(reply) = self.reply.take() {
            reply(Answer::Deny);
        }
    }
}

/// Handed to an approval source; puts requests in front of the UI.
#[derive(Clone)]
pub struct Prompter(Arc<Mutex<Sender<Pending>>>);

impl Prompter {
    /// Hand a request to the UI without waiting; `reply` gets the verdict once.
    /// Returns `false` when the UI is gone, in which case `reply` has already
    /// been called with `Deny`.
    pub fn post(
        &self,
        request: ApprovalRequest,
        reply: impl FnOnce(Verdict) + Send + 'static,
    ) -> bool {
        let pending = Pending::new(request, reply);
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(pending)
            .is_ok()
    }

    /// Put one line in the transcript, e.g. what an "always" answer saved (or
    /// failed to save) AFTER the save ran. Asks nothing; dropped when the UI is gone.
    pub fn note(&self, text: &str) {
        let _ = self
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(Pending::notice(text));
    }

    /// Ask and block until the UI answers (the in-process turn thread).
    pub fn ask(&self, request: ApprovalRequest) -> Verdict {
        match self.ask_answer(request) {
            Answer::Once => Verdict::Allow,
            _ => Verdict::Deny,
        }
    }

    /// [`ask`](Self::ask) for a request that may offer "always".
    pub fn ask_answer(&self, request: ApprovalRequest) -> Answer {
        let (tx, rx) = mpsc::channel();
        let pending = Pending::with_answer(request, move |a| {
            let _ = tx.send(a);
        });
        // A gone UI drops the `Pending` unanswered, which denies.
        let _ = self
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(pending);
        rx.recv().unwrap_or(Answer::Deny)
    }
}

pub fn approval_channel() -> (Prompter, Receiver<Pending>) {
    let (tx, rx) = mpsc::channel();
    (Prompter(Arc::new(Mutex::new(tx))), rx)
}
