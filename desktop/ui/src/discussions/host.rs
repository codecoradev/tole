//! How a press on the Discussions page changes the shell model.
//!
//! One method per kind of press, in the style of the Automations page: the
//! model's page (`DiscussionsPage`) decides what a press comes to and returns
//! the call it needs, if any; the call is queued for the host to take once
//! (`take_discussions_call`), oldest first. Nothing here decides a rule.
//!
//! A press that would spend (Start) or change something (Stop, Resume) is
//! locked by the page until the serve answered for that very attempt, so it
//! cannot queue twice. When the queue is full the host is not taking calls:
//! the new call is refused back to the page (nothing was sent, and what the
//! press locked is free again) instead of an older call being dropped.

use std::collections::VecDeque;

use rune::TextEdit;
use tole_desktop_model::discussions::{
    DiscussionId, DiscussionsCall, DiscussionsPage, DiscussionsView, HelperMode,
};
use tole_desktop_model::Action;

use crate::model::ShellModel;

/// The most calls kept for the host. Far more than an owner presses between
/// two looks of a host that is running.
pub const MAX_PENDING_CALLS: usize = 16;

/// The page as the shell holds it: the model's page, the two text fields of
/// the form and the calls the host has not taken.
#[derive(Debug, Clone, Default)]
pub struct DiscussionsUi {
    /// The model's page: what the driver gave, the pane, the form, the locks.
    pub page: DiscussionsPage,
    /// The question field. The owner's words are never cleaned in the box;
    /// the page's form takes them as typed and the request is the model's.
    pub question: TextEdit,
    /// The criteria field, one per line.
    pub criteria: TextEdit,
    pub(crate) calls: VecDeque<DiscussionsCall>,
    /// The host's clock as of its last pump (`0` before any). The shell's own
    /// clock moves once a minute, too coarse to time a start by.
    clock_ms: u64,
}

impl DiscussionsUi {
    /// The fields show what the form holds: after a discussion started, the
    /// form is fresh and so are the boxes.
    fn sync_fields(&mut self) {
        if self.question.text != self.page.form.question {
            self.question.replace_text(self.page.form.question.clone());
        }
        if self.criteria.text != self.page.form.criteria {
            self.criteria.replace_text(self.page.form.criteria.clone());
        }
    }
}

impl ShellModel {
    /// The host's clock, read once per pump: what the page's presses and its
    /// timeouts judge time by. A host with no clock of its own (a preview) has
    /// the shell's.
    pub fn discussions_clock(&mut self, now_ms: u64) {
        self.discussions.clock_ms = now_ms;
    }

    fn discussions_now(&self) -> u64 {
        match self.discussions.clock_ms {
            0 => self.now_ms,
            now => now,
        }
    }

    fn push_discussions_call(&mut self, call: DiscussionsCall) {
        if self.discussions.calls.len() >= MAX_PENDING_CALLS {
            self.discussions.page.call_refused(&call);
            return;
        }
        self.discussions.calls.push_back(call);
    }

    fn push_discussions_calls(&mut self, call: Option<DiscussionsCall>) {
        if let Some(call) = call {
            self.push_discussions_call(call);
        }
    }

    /// The driver's view of the serve, as the host gives it now (with the
    /// host's clock). The rail's count follows (`badge`: the
    /// unknown mark until the list is read, current and complete). A discussion
    /// that was just started opens on its report: the follow-up call is queued.
    pub fn set_discussions(&mut self, view: DiscussionsView) {
        let follow = self.discussions.page.adopt(view, self.discussions_now());
        self.push_discussions_calls(follow);
        self.discussions.sync_fields();
        let badge = self.discussions.page.badge();
        self.dispatch(Action::SetDiscussionsNeedYou(badge));
    }

    /// "Refresh": read the list again.
    pub fn discussions_refresh(&mut self) {
        let call = self.discussions.page.press_refresh();
        self.push_discussions_call(call);
    }

    /// "New": the form takes the right of the page.
    pub fn discussions_new(&mut self) {
        let call = self.discussions.page.press_new();
        self.push_discussions_calls(call);
    }

    /// A row: its report takes the right of the page.
    pub fn discussions_row(&mut self, id: &DiscussionId) {
        let call = self.discussions.page.press_row(id);
        self.push_discussions_calls(call);
    }

    /// A choice of who picks the helpers.
    pub fn discussions_mode(&mut self, mode: HelperMode) {
        self.discussions.page.set_mode(mode);
    }

    /// A helper chosen or dropped.
    pub fn discussions_helper(&mut self, name: &str) {
        self.discussions.page.form.toggle_helper(name);
    }

    pub fn discussions_rounds(&mut self, rounds: u32) {
        self.discussions.page.form.set_rounds(rounds);
    }

    pub fn discussions_budget(&mut self, tokens: u64) {
        self.discussions.page.form.set_budget(tokens);
    }

    /// The question field changed: the form takes what was typed.
    pub fn discussions_question_changed(&mut self) {
        self.discussions.page.form.question = self.discussions.question.text.clone();
    }

    /// The criteria field changed: the form takes what was typed.
    pub fn discussions_criteria_changed(&mut self) {
        self.discussions.page.form.criteria = self.discussions.criteria.text.clone();
    }

    /// "Check the cost": a dry run, nothing starts.
    pub fn discussions_estimate(&mut self) {
        let call = self.discussions.page.press_estimate(self.discussions_now());
        self.push_discussions_calls(call);
    }

    /// "Start discussion": the one press that spends. The page sends it only
    /// for a request whose cost was checked just as it is, and once.
    pub fn discussions_start(&mut self) {
        let call = self.discussions.page.press_start(self.discussions_now());
        self.push_discussions_calls(call);
    }

    /// "Stop here" on the open report.
    pub fn discussions_stop(&mut self) {
        let call = self.discussions.page.press_stop(self.discussions_now());
        self.push_discussions_calls(call);
    }

    /// "Resume" on the open report.
    pub fn discussions_resume(&mut self) {
        let call = self.discussions.page.press_resume(self.discussions_now());
        self.push_discussions_calls(call);
    }

    /// The host could not take `call`: nothing was sent.
    pub fn discussions_call_refused(&mut self, call: &DiscussionsCall) {
        self.discussions.page.call_refused(call);
    }

    /// The owner's oldest press the host has not taken, once.
    pub fn take_discussions_call(&mut self) -> Option<DiscussionsCall> {
        self.discussions.calls.pop_front()
    }

    /// Presses on the page not yet taken by the host.
    pub fn pending_discussions_calls(&self) -> usize {
        self.discussions.calls.len()
    }
}
