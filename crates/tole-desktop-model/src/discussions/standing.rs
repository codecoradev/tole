//! What the serve's words for a discussion's state mean. An unknown word is
//! `Unknown` and is worded as "not known", never guessed as a state.

/// Why Tole stopped and is reporting to the owner (the gate's reasons).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A Write is waiting for the owner's approval.
    PendingApproval,
    /// A disagreement only the owner can decide.
    OwnerDecision,
    /// The token limit is spent.
    Budget,
    /// The round limit is reached.
    MaxRounds,
    /// Two rounds in a row added nothing new.
    Stalled,
    /// The owner stopped it.
    Stopped,
}

/// A gate: what the checker decided after a round, or how a discussion closed
/// (`report`, `continue`, `escalate: <reason>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The acceptance criteria are met: the report is ready.
    Report,
    Continue,
    Escalate(Reason),
    Unknown,
}

impl Gate {
    pub fn parse(word: &str) -> Gate {
        match word.trim() {
            "report" => Gate::Report,
            "continue" => Gate::Continue,
            other => match other.strip_prefix("escalate: ") {
                Some("pending_approval") => Gate::Escalate(Reason::PendingApproval),
                Some("owner_decision") => Gate::Escalate(Reason::OwnerDecision),
                Some("budget") => Gate::Escalate(Reason::Budget),
                Some("max_rounds") => Gate::Escalate(Reason::MaxRounds),
                Some("stalled") => Gate::Escalate(Reason::Stalled),
                Some("stopped") => Gate::Escalate(Reason::Stopped),
                _ => Gate::Unknown,
            },
        }
    }
}

/// The `status` of a list row or a discussion: `open`, `closed (<gate>)` or
/// `unreadable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Open,
    Closed(Gate),
    Unreadable,
    Unknown,
}

impl Standing {
    pub fn parse(status: &str) -> Standing {
        let status = status.trim();
        match status {
            "open" => Standing::Open,
            "unreadable" => Standing::Unreadable,
            _ => match status
                .strip_prefix("closed (")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                Some(gate) => Standing::Closed(Gate::parse(gate)),
                None => Standing::Unknown,
            },
        }
    }

    pub fn is_open(self) -> bool {
        self == Standing::Open
    }
}

/// The detail's `state`: whether anything on the serve drives the discussion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// A thread of the serve runs it.
    Running,
    /// Open and nobody drives it (a crash, a failed call): it can be resumed.
    Interrupted,
    Closed,
    Unknown,
}

impl Liveness {
    pub fn parse(state: &str) -> Liveness {
        match state.trim() {
            "running" => Liveness::Running,
            "interrupted" => Liveness::Interrupted,
            "closed" => Liveness::Closed,
            _ => Liveness::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_serves_words_parse_and_an_unknown_one_is_unknown() {
        assert_eq!(Standing::parse("open"), Standing::Open);
        assert_eq!(
            Standing::parse("closed (report)"),
            Standing::Closed(Gate::Report)
        );
        assert_eq!(
            Standing::parse("closed (escalate: budget)"),
            Standing::Closed(Gate::Escalate(Reason::Budget))
        );
        assert_eq!(Standing::parse("unreadable"), Standing::Unreadable);
        for odd in [
            "",
            "OPEN",
            "closed",
            "closed (escalate: tired)",
            "closed (x",
        ] {
            let s = Standing::parse(odd);
            assert!(
                matches!(s, Standing::Unknown | Standing::Closed(Gate::Unknown)),
                "{odd:?} -> {s:?}"
            );
        }
        assert_eq!(Liveness::parse("interrupted"), Liveness::Interrupted);
        assert_eq!(Liveness::parse("sleeping"), Liveness::Unknown);
    }
}
