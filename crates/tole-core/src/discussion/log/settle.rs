//! How a reserved call ends in the ledger: at what it cost, at its estimate,
//! or unsent.

use super::{DiscussionLog, Event};

impl DiscussionLog {
    /// Record what a reserved call spent, once; it replaces the estimate.
    pub fn settle(&self, call: &str, tokens: u64, now: u64) -> Result<(), String> {
        self.settle_as(call, tokens, None, false, now)
    }

    /// [`DiscussionLog::settle`] for a call that reported no usage but may
    /// have spent (a transport timeout, a failure after the request was
    /// sent; #804): it is charged its reserved estimate, never more (the
    /// estimate is the call's carve), and the record says why in `charged`.
    /// Like any settle it is final: a resume cannot charge the call again.
    /// Returns the tokens charged.
    pub fn settle_charged(&self, call: &str, why: &str, now: u64) -> Result<u64, String> {
        let tokens = self
            .state()?
            .reservations
            .get(call)
            .map(|r| r.tokens)
            .ok_or_else(|| format!("no reserved call {call}"))?;
        self.settle_as(call, tokens, Some(why.to_string()), false, now)?;
        Ok(tokens)
    }

    /// [`DiscussionLog::settle`] at 0 for a call that was never sent (#1078).
    /// An older binary reads it as any call that cost nothing.
    pub fn settle_unsent(&self, call: &str, now: u64) -> Result<(), String> {
        self.settle_as(call, 0, None, true, now)
    }

    fn settle_as(
        &self,
        call: &str,
        tokens: u64,
        charged: Option<String>,
        unsent: bool,
        now: u64,
    ) -> Result<(), String> {
        let _guard = self.lock()?;
        let st = self.state()?;
        if st.closed.is_some() {
            return Err("the discussion is closed".into());
        }
        match st.reservations.get(call) {
            Some(r) if r.settled.is_none() => {}
            Some(_) => return Err(format!("call {call} is already settled")),
            None => return Err(format!("no reserved call {call}")),
        }
        self.append(
            &st,
            Event::Settle {
                call: call.to_string(),
                tokens,
                charged,
                unsent,
            },
            now,
        )
        .map(|_| ())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/settle_tests.rs"]
mod tests;
