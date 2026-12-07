//! Make an open task stricter: the one call the window's care control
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

/// The most characters of the serve's own words that reach the screen.
const MAX_REASON: usize = 160;

impl CareError {
    /// A refusal's reason: the serve's words, cleaned and cut before any screen
    /// sees them (control and bidirectional characters, length).
    fn refused(message: &str) -> CareError {
        CareError::Refused(tole_desktop_model::printable(message, MAX_REASON))
    }

    /// A failure's reason, from words that may come from outside.
    fn failed(why: &str) -> CareError {
        CareError::Failed(tole_desktop_model::printable(why, MAX_REASON))
    }

    /// What the window says about it. Every part that came from the serve was
    /// cleaned and cut when the error was made.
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
        .ok_or_else(|| CareError::failed("the call failed"))?
        .map_err(|e| match e {
            Error::Status {
                status: 400..=499,
                message,
                ..
            } => CareError::refused(&message),
            other => CareError::failed(&other.to_string()),
        })?;
    // The answer must be about this task and name the level that was asked for:
    // the serve answers the stricter of the two, and a request that passed the
    // check above is stricter than the level the task had.
    match TaskCare::from_wire(&reply.care) {
        Some(now) if now == to && reply.id == session => Ok(now),
        _ => Err(CareError::failed(
            "the answer was not about this task or did not name the level asked for",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::fake::FakeApi;
    use serde_json::Value;
    use tole_client::CareReply;

    fn reply(id: &str, care: &str, changed: bool) -> Result<CareReply, Error> {
        Ok(CareReply {
            id: id.into(),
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

    fn ask(api: &FakeApi) -> Result<TaskCare, CareError> {
        change_care(api, "s-1", TaskCare::Configured, TaskCare::AskFirst)
    }

    #[test]
    fn a_stricter_level_is_sent_and_the_answer_is_the_new_care() {
        let api = FakeApi::new();
        api.reply_care(reply("s-1", "ask_first", true));
        assert_eq!(ask(&api), Ok(TaskCare::AskFirst));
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
    fn a_refusal_of_the_serve_keeps_its_reason_whatever_the_4xx() {
        for code in [400, 403, 404, 409, 413] {
            let api = FakeApi::new();
            api.reply_care(Err(status(code, "a turn is running")));
            let got = ask(&api);
            assert_eq!(
                got,
                Err(CareError::Refused("a turn is running".to_string())),
                "{code}"
            );
            assert!(got.unwrap_err().words().contains("a turn is running"));
        }
    }

    #[test]
    fn a_server_error_or_a_call_with_no_answer_is_a_failure_not_a_refusal() {
        let api = FakeApi::new();
        api.reply_care(Err(status(500, "boom")));
        assert!(matches!(ask(&api), Err(CareError::Failed(_))));
        // Nothing scripted: the fake refuses the call with a status of its own.
        let got = ask(&FakeApi::new());
        assert!(
            matches!(got, Err(CareError::Refused(_) | CareError::Failed(_))),
            "{got:?}"
        );
    }

    #[test]
    fn an_answer_that_is_not_believed_changes_nothing() {
        for (id, care) in [
            ("s-1", "allow_all"),
            ("s-1", ""),
            ("s-1", "configured"), // looser than asked
            ("s-1", "look_only"),  // stricter than asked: not what was asked
            ("s-2", "ask_first"),  // about another task
            ("", "ask_first"),
        ] {
            let api = FakeApi::new();
            api.reply_care(reply(id, care, true));
            let got = ask(&api);
            assert!(
                matches!(got, Err(CareError::Failed(_))),
                "{id:?} {care:?} -> {got:?}"
            );
        }
    }

    /// What the serve says goes to a screen: control and bidirectional
    /// characters are gone and the length is bounded, in every variant.
    #[test]
    fn the_serves_words_are_cleaned_and_cut_before_any_screen() {
        let hostile = format!(
            "bad\u{7}\n\u{1b}[2J\u{202E}evil\u{200B}{}",
            "x".repeat(1 << 20)
        );
        for code in [409, 500] {
            let api = FakeApi::new();
            api.reply_care(Err(status(code, &hostile)));
            let words = ask(&api).unwrap_err().words();
            assert!(!words.chars().any(|c| c.is_control()), "{words:?}");
            for hidden in ['\u{202E}', '\u{200B}'] {
                assert!(!words.contains(hidden), "{words:?}");
            }
            assert!(
                words.chars().count() < 260,
                "{} characters",
                words.chars().count()
            );
            assert!(words.contains("bad"));
        }
    }
}
