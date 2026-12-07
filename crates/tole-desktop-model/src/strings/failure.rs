//! The words of a failed turn: what the owner is told when the AI service
//! could not answer (issue of the typed failure kind, epic #1378). Reached as
//! `strings::failure`. Wording is a draft, as in the rest of [`crate::strings`].
//!
//! For each cause, one sentence of what happened and one line of what to try.
//! Plain words: no status codes, no "provider", "token" or "timeout". The
//! serve's own text is not here: it is shown only behind "Show technical
//! details" ([`SHOW_DETAILS`]). `Unknown` says that nothing is known, and
//! promises nothing.

use crate::task::FailureKind;

pub use crate::approvals::strings::{HIDE_DETAILS, SHOW_DETAILS};

pub const NETWORK_SAYS: &str = "Tole can't reach the AI service.";
pub const NETWORK_TRY: &str = "Check your internet connection, then send your message again.";
pub const TIMEOUT_SAYS: &str = "The AI service took too long to answer.";
pub const TIMEOUT_TRY: &str = "Wait a moment, then send your message again.";
pub const AUTH_REFUSED_SAYS: &str = "The AI service did not accept your key.";
pub const AUTH_REFUSED_TRY: &str = "Check that the key you gave Tole is correct and still valid.";
pub const LIMIT_REACHED_SAYS: &str = "You have used up your limit or are going too fast.";
pub const LIMIT_REACHED_TRY: &str =
    "Wait a few minutes. If it keeps happening, check your plan or balance with the AI service.";
pub const SERVER_ERROR_SAYS: &str = "The AI service is having trouble on its side.";
pub const SERVER_ERROR_TRY: &str = "Wait a few minutes, then send your message again.";
pub const BAD_REQUEST_SAYS: &str = "The AI service did not accept this request.";
pub const BAD_REQUEST_TRY: &str =
    "Send it again in other words. If it keeps happening, start a new task.";
pub const UNKNOWN_SAYS: &str = "The AI service could not answer, and Tole does not know why.";
pub const UNKNOWN_TRY: &str = "Send your message again. The technical details may say more.";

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
    fn the_owner_sentences_the_design_asked_for_are_these() {
        assert_eq!(
            says(FailureKind::Network),
            "Tole can't reach the AI service."
        );
        assert_eq!(
            says(FailureKind::AuthRefused),
            "The AI service did not accept your key."
        );
        assert_eq!(
            says(FailureKind::LimitReached),
            "You have used up your limit or are going too fast."
        );
    }

    #[test]
    fn unknown_says_that_nothing_is_known_and_the_others_do_not() {
        assert!(says(FailureKind::Unknown).contains("does not know"));
        for k in FailureKind::ALL
            .into_iter()
            .filter(|k| *k != FailureKind::Unknown)
        {
            assert!(!says(k).contains("know"), "{k:?}");
        }
    }
}
