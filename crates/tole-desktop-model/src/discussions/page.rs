//! The Discussions page as the window holds it: the view the driver gives,
//! what is open on the right (the new-discussion form or one report), the
//! form, and the rules of its presses.
//!
//! Every press that reaches the serve returns a [`DiscussionsCall`] and does
//! nothing else; the answer comes back through [`DiscussionsPage::adopt`].
//! Starting is the costly one: it needs an estimate made for exactly the
//! form's request, it can be pressed once (it is locked until the serve
//! answered for that very attempt or [`SEND_TIMEOUT_MS`] passed), and it names
//! its own id, so asking again after a lost answer cannot start a second
//! discussion.

use super::call::DiscussionsCall;
use super::flow::{ActionKind, ActionSlot, EstimateSlot, StartSlot};
use super::form::{FormProblem, HelperMode, NewForm, StartRequest};
use super::held::Held;
use super::id::DiscussionId;
use super::list::Group;
use super::view::DiscussionsView;

/// How long a start or an action stays locked without an answer: longer than
/// the client's own bounds on a call.
pub const SEND_TIMEOUT_MS: u64 = 90_000;

/// What the right of the page shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Pane {
    #[default]
    Empty,
    New,
    Report(DiscussionId),
}

/// What stands in the way of a press, said under the controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// The app could not take the press (not connected, its inbox full):
    /// nothing was sent.
    NotSent,
    /// No answer came to a start in time. Pressing it again is safe only when
    /// the form is unchanged (the same id is sent).
    NoAnswer,
    /// No answer came to a stop or a resume in time.
    NoAnswerAction,
    /// No answer came to a cost check in time: it can be asked again.
    NoAnswerEstimate,
}

/// Whether the owner can start the discussion the form describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartGate {
    /// The form is not complete: why.
    Blocked(FormProblem),
    /// Complete, and the cost has not been checked for this exact form.
    NeedsEstimate,
    Estimating,
    Ready,
    /// A start is on its way.
    Sending,
}

/// What stands where the list would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListBody {
    Reading,
    Failed,
    /// Read, and the serve has no discussion.
    Empty,
    /// Read, and every discussion it listed was left out (the notes say how
    /// many): not an empty list.
    NoneShown,
    Rows,
}

/// What stands where the report would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportBody {
    Reading,
    Failed,
    Show,
}

/// A control of the page, in the order Tab visits them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DiscussionStop {
    New,
    Refresh,
    Row(DiscussionId),
    Question,
    Criteria,
    Mode(HelperMode),
    Helper(String),
    Rounds(u32),
    Budget(u64),
    Estimate,
    Start,
    Stop,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscussionsPage {
    pub view: DiscussionsView,
    pub pane: Pane,
    pub form: NewForm,
    pub note: Option<Note>,
    /// The discussion the note is about, when it is about a stop or a resume
    /// (it is said beside that report only); `None` for the form.
    pub(super) note_for: Option<DiscussionId>,
    attempt: Option<(StartRequest, String)>,
    attempts: u32,
    /// The id of the start on its way, and when it was pressed.
    sending: Option<(String, Held<StartSlot>)>,
    handled_start: Option<DiscussionId>,
    /// The request whose cost check is on its way, and when it was pressed.
    asked: Option<(StartRequest, u64)>,
    acting: Option<(ActionKind, DiscussionId, Held<ActionSlot>)>,
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".to_owned();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

impl DiscussionsPage {
    // ---- the driver's view in ----

    /// The driver's view replaces what the page holds of the serve. Returns
    /// the call the page now needs: a discussion that was just started opens
    /// on its report, once.
    pub fn adopt(&mut self, view: DiscussionsView, now_ms: u64) -> Option<DiscussionsCall> {
        self.view = view;
        if let Some((asked, since)) = self.asked.take() {
            let answered = match &self.view.estimate {
                EstimateSlot::Ready(e) => e.request == asked,
                EstimateSlot::Failed(r, _) => *r == asked,
                _ => false,
            };
            if !answered {
                if now_ms.saturating_sub(since) > SEND_TIMEOUT_MS {
                    self.say(Note::NoAnswerEstimate, None);
                } else {
                    self.asked = Some((asked, since));
                }
            }
        }
        if let Some((id, mut held)) = self.sending.take() {
            let answers = match &self.view.start {
                StartSlot::Failed(r, _) => r.id.as_deref() == Some(id.as_str()),
                StartSlot::Started(started) => started.as_str() == id,
                _ => false,
            };
            let flying = matches!(&self.view.start,
                StartSlot::Starting(r) if r.id.as_deref() == Some(id.as_str()));
            if !held.answered(&self.view.start, self.view.answers.0, flying, answers) {
                if now_ms.saturating_sub(held.since) > SEND_TIMEOUT_MS {
                    self.say(Note::NoAnswer, None);
                } else {
                    self.sending = Some((id, held));
                }
            }
        }
        if let Some((kind, id, mut held)) = self.acting.take() {
            let answers = match &self.view.action {
                ActionSlot::Done(k, i) | ActionSlot::Failed(k, i, _) => *k == kind && *i == id,
                _ => false,
            };
            let flying = matches!(&self.view.action,
                ActionSlot::Working(k, i) if *k == kind && *i == id);
            if !held.answered(&self.view.action, self.view.answers.1, flying, answers) {
                if now_ms.saturating_sub(held.since) > SEND_TIMEOUT_MS {
                    self.say(Note::NoAnswerAction, Some(id.clone()));
                } else {
                    self.acting = Some((kind, id, held));
                }
            }
        }
        if let StartSlot::Started(id) = self.view.start.clone() {
            if self.handled_start.as_ref() != Some(&id) {
                self.handled_start = Some(id.clone());
                // Only the discussion the form's own attempt named closes the
                // form: a late answer of an earlier start (the owner has
                // edited the form and pressed Start again since) neither
                // drops the lock of the start on its way nor takes the form.
                let current = self.form.request(&self.view.helpers).ok();
                let ours = self.attempt.as_ref().is_some_and(|(r, named)| {
                    named.as_str() == id.as_str() && Some(r) == current.as_ref()
                });
                if ours {
                    self.form = NewForm::default();
                    self.attempt = None;
                    self.sending = None;
                    self.asked = None;
                    self.hush();
                    self.pane = Pane::Report(id.clone());
                    return Some(DiscussionsCall::Select(Some(id)));
                }
            }
        }
        None
    }

    /// The app could not take `call`: nothing was sent, so what the press
    /// locked is free again.
    pub fn call_refused(&mut self, call: &DiscussionsCall) {
        let scope = match call {
            DiscussionsCall::Start(_) => {
                self.sending = None;
                None
            }
            DiscussionsCall::Estimate(_) => {
                self.asked = None;
                None
            }
            DiscussionsCall::Stop(id) | DiscussionsCall::Resume(id) => {
                self.acting = None;
                Some(id.clone())
            }
            DiscussionsCall::Refresh | DiscussionsCall::Select(_) => return,
        };
        self.say(Note::NotSent, scope);
    }

    // ---- presses ----

    pub fn press_refresh(&mut self) -> DiscussionsCall {
        DiscussionsCall::Refresh
    }

    /// "New": the form takes the right of the page.
    pub fn press_new(&mut self) -> Option<DiscussionsCall> {
        self.hush();
        let was_report = matches!(self.pane, Pane::Report(_));
        self.pane = Pane::New;
        was_report.then_some(DiscussionsCall::Select(None))
    }

    /// A row: its report takes the right of the page. A row that is not in the
    /// list is not a discussion to open.
    pub fn press_row(&mut self, id: &DiscussionId) -> Option<DiscussionsCall> {
        if !self.view.list.rows.iter().any(|r| r.id == *id) {
            return None;
        }
        self.hush();
        self.pane = Pane::Report(id.clone());
        Some(DiscussionsCall::Select(Some(id.clone())))
    }

    pub fn start_gate(&self) -> StartGate {
        let request = match self.form.request(&self.view.helpers) {
            Ok(r) => r,
            Err(problem) => return StartGate::Blocked(problem),
        };
        if self.sending.is_some() || matches!(self.view.start, StartSlot::Starting(_)) {
            return StartGate::Sending;
        }
        if self.asked.as_ref().map(|(r, _)| r) == Some(&request) {
            return StartGate::Estimating;
        }
        match &self.view.estimate {
            EstimateSlot::Ready(e) if e.request == request => StartGate::Ready,
            EstimateSlot::Asking(r) if *r == request => StartGate::Estimating,
            _ => StartGate::NeedsEstimate,
        }
    }

    /// "Check the cost": a dry run of the form's request.
    pub fn press_estimate(&mut self, now_ms: u64) -> Option<DiscussionsCall> {
        if !matches!(
            self.start_gate(),
            StartGate::NeedsEstimate | StartGate::Ready
        ) {
            return None;
        }
        let request = self.form.request(&self.view.helpers).ok()?;
        self.hush();
        self.asked = Some((request.clone(), now_ms));
        Some(DiscussionsCall::Estimate(request))
    }

    /// "Start discussion": the one press that spends. It sends only a request
    /// whose cost was checked just as it is, and only once.
    pub fn press_start(&mut self, now_ms: u64) -> Option<DiscussionsCall> {
        if self.start_gate() != StartGate::Ready {
            return None;
        }
        let mut request = self.form.request(&self.view.helpers).ok()?;
        let id = match &self.attempt {
            Some((same, id)) if *same == request => id.clone(),
            _ => {
                self.attempts = self.attempts.wrapping_add(1);
                let id = format!("d-{}-{}", base36(now_ms), base36(u64::from(self.attempts)));
                self.attempt = Some((request.clone(), id.clone()));
                id
            }
        };
        request.id = Some(id.clone());
        self.hush();
        self.sending = Some((id, Held::new(now_ms, &self.view.start, self.view.answers.0)));
        Some(DiscussionsCall::Start(request))
    }

    /// Whether the next Start of `current` names the id of the last attempt.
    pub(super) fn id_is_kept(&self, current: Option<&StartRequest>) -> bool {
        self.attempt
            .as_ref()
            .is_some_and(|(r, _)| Some(r) == current)
    }

    /// The report that is open, when it is the one that was picked.
    pub fn open_report(&self) -> Option<&super::report::Report> {
        let Pane::Report(id) = &self.pane else {
            return None;
        };
        self.view.shown_report().filter(|r| r.id == *id)
    }

    fn can_act(&self) -> bool {
        self.acting.is_none() && !self.view.action.is_working()
    }

    pub fn can_stop(&self) -> bool {
        self.can_act() && self.open_report().is_some_and(|r| r.can_stop())
    }

    pub fn can_resume(&self) -> bool {
        self.can_act() && self.open_report().is_some_and(|r| r.can_resume())
    }

    /// "Stop here": the open discussion closes with the report so far.
    pub fn press_stop(&mut self, now_ms: u64) -> Option<DiscussionsCall> {
        if !self.can_stop() {
            return None;
        }
        let id = self.open_report()?.id.clone();
        self.hush();
        self.acting = Some((
            ActionKind::Stop,
            id.clone(),
            Held::new(now_ms, &self.view.action, self.view.answers.1),
        ));
        Some(DiscussionsCall::Stop(id))
    }

    /// "Resume": continue a discussion nobody drives.
    pub fn press_resume(&mut self, now_ms: u64) -> Option<DiscussionsCall> {
        if !self.can_resume() {
            return None;
        }
        let id = self.open_report()?.id.clone();
        self.hush();
        self.acting = Some((
            ActionKind::Resume,
            id.clone(),
            Held::new(now_ms, &self.view.action, self.view.answers.1),
        ));
        Some(DiscussionsCall::Resume(id))
    }

    // ---- the form ----

    pub fn set_mode(&mut self, mode: HelperMode) {
        // "Let Tole choose" is a choice only while there is a proposal.
        if mode == HelperMode::Owner || self.form.proposal.is_some() {
            self.form.mode = mode;
        }
    }

    /// Tole's proposal of helpers, for the owner to confirm. Names that are not
    /// among the helpers listed are not proposed. Nothing runs from here: the
    /// discussion starts only when the owner presses Start.
    pub fn propose(&mut self, names: &[String]) {
        let mut usable: Vec<String> = Vec::new();
        for name in names {
            if self.view.helpers.has(name) && !usable.contains(name) {
                usable.push(name.clone());
            }
        }
        self.form.proposal = (!usable.is_empty()).then_some(usable);
        if self.form.proposal.is_none() {
            self.form.mode = HelperMode::Owner;
        }
    }

    pub fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// The controls Tab visits, first to last.
    pub fn stops(&self) -> Vec<DiscussionStop> {
        let mut out = vec![DiscussionStop::New, DiscussionStop::Refresh];
        for group in Group::ALL {
            out.extend(
                self.view
                    .list
                    .rows_in(group)
                    .map(|r| DiscussionStop::Row(r.id.clone())),
            );
        }
        match &self.pane {
            Pane::Empty => {}
            Pane::New => {
                out.push(DiscussionStop::Question);
                out.push(DiscussionStop::Criteria);
                out.push(DiscussionStop::Mode(HelperMode::Owner));
                if self.form.proposal.is_some() {
                    out.push(DiscussionStop::Mode(HelperMode::Tole));
                }
                if self.form.mode == HelperMode::Owner {
                    out.extend(
                        self.view
                            .helpers
                            .helpers
                            .iter()
                            .map(|h| DiscussionStop::Helper(h.name.clone())),
                    );
                }
                out.extend(super::form::ROUND_CHOICES.map(DiscussionStop::Rounds));
                out.extend(super::form::BUDGET_CHOICES.map(DiscussionStop::Budget));
                if matches!(
                    self.start_gate(),
                    StartGate::NeedsEstimate | StartGate::Ready
                ) {
                    out.push(DiscussionStop::Estimate);
                }
                if self.start_gate() == StartGate::Ready {
                    out.push(DiscussionStop::Start);
                }
            }
            Pane::Report(_) => {
                if self.can_stop() {
                    out.push(DiscussionStop::Stop);
                }
                if self.can_resume() {
                    out.push(DiscussionStop::Resume);
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "page_lock_tests.rs"]
mod lock_tests;
