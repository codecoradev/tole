//! The approval card inside a task (board S4): which card a task shows, and
//! the controls it adds to the page.
//!
//! The card is the one the Approvals page draws, from the same queue
//! ([`ApprovalsState`]): a request belongs to a task by its `session_id`, and
//! the task shows the first one that waits, soonest first, the order of the
//! Waiting list. Answering it is `ApprovalsState::answer`, the one path that
//! sends once, so a press on the task's card and a press on the page's card are
//! the same press. This module only picks the card and words what is around
//! it; it adds no state to the queue.

use crate::approvals::{ApprovalCard, ApprovalsState};

/// The card a task shows and how many more of its requests wait behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub card: ApprovalCard,
    /// Requests of this task that wait after this one.
    pub more: usize,
}

impl TaskCard {
    /// The controls the card adds to the page, for the order Tab visits them
    /// in (see `task_stops`).
    pub fn stops(&self) -> CardStops {
        CardStops {
            answerable: self.card.answerable(),
        }
    }
}

/// What the keyboard order needs of the card of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardStops {
    /// The two answers can be pressed (the request waits and is in time).
    pub answerable: bool,
}

/// The id of the request whose card task `session_id` shows, if one waits.
pub fn card_id(queue: &ApprovalsState, session_id: &str) -> Option<String> {
    queue.waiting_of(session_id).into_iter().next()
}

/// The card task `session_id` shows at `now_ms`: its first waiting request.
/// `None` when none waits, or when the queue does not know of one yet (the
/// task's status can still say it waits: see `strings::approvals::CARD_NOT_LOADED`).
pub fn task_card(queue: &ApprovalsState, session_id: &str, now_ms: u64) -> Option<TaskCard> {
    let waiting = queue.waiting_of(session_id);
    let card = queue.card(waiting.first()?, now_ms)?;
    Some(TaskCard {
        card,
        more: waiting.len() - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approvals::{ActionSummary, Tab};
    use crate::approvals::{ApprovalRequest, ApprovalsAction as A, Decision, FetchId, Scope};

    const T0: u64 = 1_000_000;

    fn req(id: &str, session: Option<&str>, left: u64) -> ApprovalRequest {
        let mut r = ApprovalRequest::new(id, "write_file", "pending");
        r.session_id = session.map(str::to_owned);
        r.expires_in_secs = Some(left);
        r.created_at_ms = Some(T0);
        r.summary = Some(ActionSummary {
            kind: "create_file".into(),
            target: "a.txt".into(),
            effect: "adds".into(),
            inside_workspace: true,
            target_truncated: false,
            preview: vec![],
            preview_truncated: false,
        });
        r
    }

    fn known(rows: Vec<ApprovalRequest>) -> ApprovalsState {
        let mut q = ApprovalsState::new();
        q.apply(A::FetchStarted(Scope::All, FetchId(1)));
        q.apply(A::Snapshot(rows, Scope::All, FetchId(1), T0));
        q
    }

    #[test]
    fn a_task_shows_the_soonest_of_its_own_requests_and_counts_the_rest() {
        let q = known(vec![
            req("late", Some("t-1"), 800),
            req("other", Some("t-2"), 100),
            req("soon", Some("t-1"), 300),
            req("child", None, 50),
        ]);
        let shown = task_card(&q, "t-1", T0).expect("a card");
        assert_eq!((shown.card.id.as_str(), shown.more), ("soon", 1));
        assert_eq!(card_id(&q, "t-1").as_deref(), Some("soon"));
        let alone = task_card(&q, "t-2", T0).expect("a card");
        assert_eq!((alone.card.id.as_str(), alone.more), ("other", 0));
        assert!(task_card(&q, "t-3", T0).is_none());
        assert!(task_card(&ApprovalsState::new(), "t-1", T0).is_none());
    }

    #[test]
    fn the_card_in_a_task_is_the_page_queue_answered_once() {
        let mut q = known(vec![req("a", Some("t-1"), 900)]);
        let shown = task_card(&q, "t-1", T0).unwrap();
        assert!(shown.stops().answerable);
        let intent = q.answer("a", Decision::AllowOnce, T0).expect("sent");
        assert_eq!(
            (intent.id.as_str(), intent.decision),
            ("a", Decision::AllowOnce)
        );
        // The same press again, from either page, sends nothing.
        assert!(q.answer("a", Decision::AllowOnce, T0).is_err());
        assert!(q.answer("a", Decision::DontAllow, T0).is_err());
        // Answered: the card says so and has no buttons to reach.
        let sent = task_card(&q, "t-1", T0).unwrap();
        assert!(!sent.stops().answerable);
        // Decided requests are not the task's card any more.
        q.apply(A::Resolved(
            {
                let mut r = req("a", Some("t-1"), 900);
                r.status = "approved".into();
                r
            },
            T0 + 1,
        ));
        assert!(task_card(&q, "t-1", T0 + 1).is_none());
        q.apply(A::SelectTab(Tab::Decided));
    }

    #[test]
    fn a_request_whose_time_is_up_is_not_answerable_in_the_task_either() {
        let q = known(vec![req("a", Some("t-1"), 900)]);
        let late = task_card(&q, "t-1", T0 + 901_000).expect("a card");
        assert!(!late.stops().answerable);
        assert!(late.card.state_note.is_some());
    }
}
