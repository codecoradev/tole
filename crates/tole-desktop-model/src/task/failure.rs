//! Why a turn failed, as the window says it to the owner.
//!
//! The serve decides the cause from the HTTP status and the transport's error
//! class and sends it as a short name (`failure_kind`); it never has the
//! window read the service's own text for it. This module is the window's side
//! of that: the closed set of causes it has words for ([`FailureKind`], in
//! [`crate::strings::failure`]), and the serve's technical text, made safe to
//! draw and bounded, for "Show technical details" only ([`Failure`]).
//!
//! A name this window does not know, or none (an older serve, an older log), is
//! [`FailureKind::Unknown`], whose words say that nothing is known. Nothing
//! here makes a call or draws.

use crate::plain::printable_text;

/// The longest technical text kept, in characters (a cut ends in an ellipsis).
pub const MAX_TECHNICAL_CHARS: usize = 1000;

/// Why a turn failed. Mirrors the serve's `failure_kind`
/// names; keep in step with `FailureKind::ALL` of `tole-core` (a test of the
/// adapter checks every name the serve can send).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FailureKind {
    /// The connection failed: not reached, refused, or dropped part way.
    Network,
    /// The service took too long.
    Timeout,
    /// The service refused the key or the access (a 401 or 403).
    AuthRefused,
    /// The service says a limit was reached (too many requests, or no balance).
    LimitReached,
    /// The service failed on its side.
    ServerError,
    /// The service did not accept the request.
    BadRequest,
    /// Nothing says why.
    #[default]
    Unknown,
}

impl FailureKind {
    /// Every kind, for tests and for a page that lists them.
    pub const ALL: [FailureKind; 7] = [
        FailureKind::Network,
        FailureKind::Timeout,
        FailureKind::AuthRefused,
        FailureKind::LimitReached,
        FailureKind::ServerError,
        FailureKind::BadRequest,
        FailureKind::Unknown,
    ];

    /// The name the serve sends.
    pub fn wire_name(self) -> &'static str {
        match self {
            FailureKind::Network => "network",
            FailureKind::Timeout => "timeout",
            FailureKind::AuthRefused => "auth_refused",
            FailureKind::LimitReached => "limit_reached",
            FailureKind::ServerError => "server_error",
            FailureKind::BadRequest => "bad_request",
            FailureKind::Unknown => "unknown",
        }
    }

    /// The kind a name stands for: exactly a name of today, else `Unknown`.
    pub fn from_wire(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.wire_name() == name)
            .unwrap_or_default()
    }
}

/// A failed turn as the owner is told of it: the cause, and the serve's own
/// words kept for the technical details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// The serve's text, cleaned and cut. Shown only behind "Show technical
    /// details", never as the owner's sentence. Empty when the serve sent none.
    pub technical: String,
    /// The technical text was cut to [`MAX_TECHNICAL_CHARS`].
    pub technical_cut: bool,
}

impl Failure {
    /// `kind`, with `technical` (a serve's text, or none) made printable and
    /// bounded: hidden and control characters are dropped or turned into
    /// spaces, line breaks stay.
    pub fn new(kind: FailureKind, technical: Option<&str>) -> Self {
        let (technical, technical_cut) =
            printable_text(technical.unwrap_or_default(), MAX_TECHNICAL_CHARS);
        Failure {
            kind,
            technical: technical.trim().to_owned(),
            technical_cut,
        }
    }

    /// The one sentence for the owner.
    pub fn says(&self) -> &'static str {
        crate::strings::failure::says(self.kind)
    }

    /// The one line of what to try.
    pub fn try_this(&self) -> &'static str {
        crate::strings::failure::try_this(self.kind)
    }

    /// Whether there is anything to show behind "Show technical details".
    pub fn has_technical(&self) -> bool {
        !self.technical.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plain::is_hidden_char;

    #[test]
    fn a_name_of_today_is_its_kind_and_any_other_is_unknown() {
        for k in FailureKind::ALL {
            assert_eq!(FailureKind::from_wire(k.wire_name()), k);
        }
        for other in [
            "",
            "Network",
            "NETWORK",
            " network",
            "quota_exhausted",
            "401",
            "rate limit",
        ] {
            assert_eq!(
                FailureKind::from_wire(other),
                FailureKind::Unknown,
                "{other:?}"
            );
        }
        assert_eq!(FailureKind::default(), FailureKind::Unknown);
    }

    #[test]
    fn the_wire_names_are_distinct() {
        let mut names: Vec<_> = FailureKind::ALL.iter().map(|k| k.wire_name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), FailureKind::ALL.len());
    }

    #[test]
    fn technical_text_is_clean_and_keeps_its_lines() {
        let f = Failure::new(
            FailureKind::BadRequest,
            Some("  http status: 400\u{1b}[31m\n{\"error\":\"x\u{202E}y\"}\r\n\u{200B}end  "),
        );
        assert_eq!(
            f.technical,
            "http status: 400 [31m\n{\"error\":\"xy\"}\nend"
        );
        assert!(!f.technical.chars().any(|c| c != '\n' && is_hidden_char(c)));
        assert!(f.has_technical() && !f.technical_cut);
    }

    #[test]
    fn long_technical_text_is_cut_and_says_so() {
        let f = Failure::new(FailureKind::Unknown, Some(&"a".repeat(5000)));
        assert_eq!(f.technical.chars().count(), MAX_TECHNICAL_CHARS);
        assert!(f.technical.ends_with('\u{2026}') && f.technical_cut);
        let exact = Failure::new(FailureKind::Unknown, Some(&"b".repeat(MAX_TECHNICAL_CHARS)));
        assert!(!exact.technical_cut);
    }

    #[test]
    fn no_technical_text_is_none() {
        for none in [None, Some(""), Some("  \n\u{200B} ")] {
            let f = Failure::new(FailureKind::Network, none);
            assert!(
                !f.has_technical() && f.technical.is_empty() && !f.technical_cut,
                "{none:?}"
            );
        }
    }

    #[test]
    fn the_words_come_from_the_string_table() {
        let f = Failure::new(FailureKind::Timeout, Some("timeout: global"));
        assert_eq!(
            f.says(),
            crate::strings::failure::says(FailureKind::Timeout)
        );
        assert_eq!(
            f.try_this(),
            crate::strings::failure::try_this(FailureKind::Timeout)
        );
        // The serve's text is never the owner's sentence.
        assert!(!f.says().contains("global") && !f.try_this().contains("global"));
    }
}
