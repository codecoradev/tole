//! Make an open task stricter (#1378): the one call the window's care control
//! makes, and the rules it keeps before and after the serve answers.
//!
//! The serve is the authority (it refuses a looser level with a `409`), but
//! the window does not rely on that: [`change_care`] sends nothing for a level
//! that is not stricter than the one the task has, and it believes only a
//! level word it knows in the answer. A task can be made stricter, never
//! looser, and nothing here can allow more: the owner's config is the only way
//! to do that.

use tole_client::{CareRequest, Error};
use tole_desktop_model::task::TaskCare;

use crate::driver::api::Api;
use crate::driver::guard::guarded;

/// Why the care of a task did not change. The words are for the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CareError {
    /// The level asked for is not stricter than the task's own; nothing was sent.
    NotStricter,
    /// The serve said no, with its reason (a looser level, a turn running, a
    /// token that may only read).
    Refused(String),
    /// The serve could not be asked, or answered with a level this window does
    /// not know; the care shown stays what it was.
    Failed(String),
}

impl CareError {
    /// What the window says about it.
    pub fn words(&self) -> String {
        match self {
            CareError::NotStricter => {
                "A task can be made stricter here, not looser. To allow more, change your config."
                    .to_string()
            }
            CareError::Refused(why) => format!("Tole did not change the care: {why}"),
            CareError::Failed(why) => format!("The care could not be changed: {why}"),
        }
    }
}

/// Ask the serve to move `session` from `from` to `to`, and return the level the
/// serve says the task is at now (which may be stricter than `to`, never looser).
pub fn change_care(
    api: &dyn Api,
    session: &str,
    from: TaskCare,
    to: TaskCare,
) -> Result<TaskCare, CareError> {
    if !from.can_request(to) {
        return Err(CareError::NotStricter);
    }
    let req = CareRequest::new(to.wire());
    let reply = guarded(|| api.set_care(session, &req))
        .ok_or_else(|| CareError::Failed("the call failed".to_string()))?
        .map_err(|e| match e {
            Error::Status {
                status: 400..=499,
                message,
                ..
            } => CareError::Refused(message),
            other => CareError::Failed(other.to_string()),
        })?;
    match TaskCare::from_wire(&reply.care) {
        Some(now) if now >= to => Ok(now),
        _ => Err(CareError::Failed(
            "the answer did not name a level this window knows".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::fake::FakeApi;
    use serde_json::Value;
    use tole_client::CareReply;

    fn reply(care: &str, changed: bool) -> Result<CareReply, Error> {
        Ok(CareReply {
            id: "s-1".into(),
            care: care.into(),
            changed,
        })
    }

    fn status(code: u16, why: &str) -> Error {
        Error::Status {
            status: code,
            message: why.into(),
            body: Value::Null,
        }
    }

    #[test]
    fn a_stricter_level_is_sent_and_the_answer_is_the_new_care() {
        let api = FakeApi::new();
        api.reply_care(reply("ask_first", true));
        let now = change_care(&*api, "s-1", TaskCare::Configured, TaskCare::AskFirst);
        assert_eq!(now, Ok(TaskCare::AskFirst));
        assert_eq!(
            api.care_calls(),
            vec![("s-1".to_string(), "ask_first".to_string())]
        );
    }

    #[test]
    fn a_level_that_is_not_stricter_is_never_sent() {
        let api = FakeApi::new();
        let all = [TaskCare::Configured, TaskCare::AskFirst, TaskCare::LookOnly];
        for from in all {
            for to in all {
                if !from.can_request(to) {
                    let got = change_care(&*api, "s-1", from, to);
                    assert_eq!(got, Err(CareError::NotStricter), "{from:?} -> {to:?}");
                }
            }
        }
        assert!(api.care_calls().is_empty(), "nothing went to the serve");
    }

    #[test]
    fn a_refusal_of_the_serve_keeps_its_reason_and_changes_nothing_here() {
        let api = FakeApi::new();
        api.reply_care(Err(status(409, "a turn is running")));
        let got = change_care(&*api, "s-1", TaskCare::Configured, TaskCare::AskFirst);
        assert_eq!(
            got,
            Err(CareError::Refused("a turn is running".to_string()))
        );
        assert!(got.unwrap_err().words().contains("a turn is running"));
    }

    #[test]
    fn a_failed_call_or_an_unknown_or_looser_answer_is_not_believed() {
        for answer in [
            Err(status(500, "boom")),
            reply("allow_all", true),
            reply("", true),
            reply("configured", true), // looser than the level asked for, impossible
        ] {
            let api = FakeApi::new();
            api.reply_care(answer);
            let got = change_care(&*api, "s-1", TaskCare::Configured, TaskCare::AskFirst);
            assert!(matches!(got, Err(CareError::Failed(_))), "{got:?}");
        }
        // No scripted answer: the fake refuses the call.
        let api = FakeApi::new();
        let got = change_care(&*api, "s-1", TaskCare::Configured, TaskCare::AskFirst);
        assert!(matches!(
            got,
            Err(CareError::Failed(_)) | Err(CareError::Refused(_))
        ));
    }
}
