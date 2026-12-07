//! The words of a failed turn: what the owner is told when a turn fails (issue
//! of the typed failure kind, epic #1378). Reached as `strings::failure`.
//! Wording is a draft, as in the rest of [`crate::strings`].
//!
//! For each cause, one sentence of what happened and one line of what to try.
//! Each says only what the window knows and no more: a 403 can be a valid key
//! without access to the model, a 4xx can be a wrong address, a dropped stream
//! is not "can't reach", and `Unknown` also covers a refusal that never reached
//! the service. Plain words: no status codes, no "provider", "token" or
//! "timeout". The serve's own text is not here: it is shown only behind "Show
//! technical details" ([`SHOW_DETAILS`]). `Unknown` says that nothing is known,
//! and promises nothing.

use crate::task::FailureKind;

pub use crate::approvals::strings::{HIDE_DETAILS, SHOW_DETAILS};

pub const NETWORK_SAYS: &str = "The connection to the AI service failed.";
pub const NETWORK_TRY: &str = "Check your internet connection and try again.";
pub const TIMEOUT_SAYS: &str = "The AI service took too long to answer.";
pub const TIMEOUT_TRY: &str = "Wait a moment, then send your message again.";
pub const AUTH_REFUSED_SAYS: &str = "The AI service refused Tole's access.";
pub const AUTH_REFUSED_TRY: &str = "Check that your key is current and that it can use this model.";
pub const LIMIT_REACHED_SAYS: &str = "The AI service says a limit has been reached.";
pub const LIMIT_REACHED_TRY: &str =
    "Wait a little and try again. If it keeps happening, check your plan or billing with the service.";
pub const SERVER_ERROR_SAYS: &str = "The AI service is having trouble on its side.";
pub const SERVER_ERROR_TRY: &str = "Wait a few minutes, then send your message again.";
pub const BAD_REQUEST_SAYS: &str = "The AI service did not accept the request.";
pub const BAD_REQUEST_TRY: &str =
    "Check the model name and address your Tole is set up with, and try a shorter message.";
pub const UNKNOWN_SAYS: &str = "Something went wrong and Tole cannot tell what.";
pub const UNKNOWN_TRY: &str = "Try again. The technical details may say more.";

/// The one sentence for the owner.
pub fn says(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::Network => NETWORK_SAYS,
        FailureKind::Timeout => TIMEOUT_SAYS,
        FailureKind::AuthRefused => AUTH_REFUSED_SAYS,
        FailureKind::LimitReached => LIMIT_REACHED_SAYS,
        FailureKind::ServerError => SERVER_ERROR_SAYS,
        FailureKind::BadRequest => BAD_REQUEST_SAYS,
        FailureKind::Unknown => UNKNOWN_SAYS,
    }
}

/// The one line of what to try.
pub fn try_this(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::Network => NETWORK_TRY,
        FailureKind::Timeout => TIMEOUT_TRY,
        FailureKind::AuthRefused => AUTH_REFUSED_TRY,
        FailureKind::LimitReached => LIMIT_REACHED_TRY,
        FailureKind::ServerError => SERVER_ERROR_TRY,
        FailureKind::BadRequest => BAD_REQUEST_TRY,
        FailureKind::Unknown => UNKNOWN_TRY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_own_sentence_and_its_own_line() {
        let mut seen = Vec::new();
        for k in FailureKind::ALL {
            for text in [says(k), try_this(k)] {
                assert!(!text.is_empty() && text.ends_with('.'), "{k:?}: {text}");
                assert!(text.chars().count() <= 100, "one short line: {text}");
                assert!(!seen.contains(&text), "{text} is said twice");
                seen.push(text);
            }
        }
    }

    #[test]
    fn the_words_are_plain() {
        // No status codes, no names of the plumbing.
        let jargon = [
            "http",
            "api",
            "status",
            "token",
            "provider",
            "timeout",
            "error",
            "server",
            "401",
            "403",
            "429",
            "5xx",
            "tls",
            "dns",
            "socket",
            "request failed",
        ];
        for k in FailureKind::ALL {
            for text in [says(k), try_this(k)] {
                let lower = text.to_ascii_lowercase();
                for word in jargon {
                    assert!(!lower.contains(word), "{k:?} says {word:?}: {text}");
                }
                assert!(!text.chars().any(|c| c.is_ascii_digit()), "{text}");
            }
        }
    }

    #[test]
    fn the_sentences_claim_only_what_the_window_knows() {
        // A 401/403 is a refused access, not proof the key is wrong.
        assert_eq!(
            says(FailureKind::AuthRefused),
            "The AI service refused Tole's access."
        );
        let try_auth = try_this(FailureKind::AuthRefused);
        assert!(try_auth.contains("key") && try_auth.contains("model"));
        // 402 and 429 both: the service says a limit was reached, no blame.
        assert_eq!(
            says(FailureKind::LimitReached),
            "The AI service says a limit has been reached."
        );
        // A dropped connection is not "can't reach", and "internet" is advice.
        assert_eq!(
            says(FailureKind::Network),
            "The connection to the AI service failed."
        );
        assert!(!says(FailureKind::Network).contains("reach"));
        // A 404 is a wrong model or address, which "other words" cannot fix.
        let try_bad = try_this(FailureKind::BadRequest);
        assert!(try_bad.contains("model") && try_bad.contains("address"));
        // The window is a client of the serve: the model and address live in
        // the serve host's setup, and this window may have no screen for them.
        assert!(!try_bad.contains("settings"));
        assert!(!try_bad.contains("other words"));
        // Unknown also covers a refusal that never reached the service.
        assert!(!says(FailureKind::Unknown).contains("AI service"));
    }

    #[test]
    fn unknown_says_that_nothing_is_known_and_the_others_do_not() {
        assert!(says(FailureKind::Unknown).contains("cannot tell"));
        for k in FailureKind::ALL
            .into_iter()
            .filter(|k| *k != FailureKind::Unknown)
        {
            assert!(!says(k).contains("cannot tell"), "{k:?}");
        }
    }
}
