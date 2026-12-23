//! Owner notes in the ledger (#1078): a note on an open discussion is one
//! appended record; a closed discussion is never written again, so a note on
//! it starts a new ledger that names the old one.

use super::{DiscussionLog, Event, Next};
use crate::discussion::{note_ok, Continues, Contract, MAX_OWNER_NOTES};

impl DiscussionLog {
    /// Record an owner note (already through `clean_note`) on an open
    /// discussion. `Ok(false)` when the newest note says the same and nobody
    /// has been asked anything since: a repeat after a crash writes nothing.
    ///
    /// A discussion that is finishing or closed takes none: its outcome is
    /// decided, and a note cannot take it back.
    pub fn note(&self, text: &str, now: u64) -> Result<bool, String> {
        note_ok(text)?;
        let _guard = self.lock()?;
        let st = self.state()?;
        let round = match st.next() {
            Next::NeedContract => return Err("the discussion has no contract".into()),
            Next::Done => return Err("the discussion is closed".into()),
            Next::Finish { .. } => {
                return Err("the discussion is finishing: its outcome is already decided".into())
            }
            _ => st.open_round().ok_or("no round is open")?,
        };
        if let Some(last) = st.notes.last() {
            // Nothing but the note itself is on the ledger's end.
            if last.text == text && last.seq == st.last_seq {
                return Ok(false);
            }
        }
        if st.notes.len() >= MAX_OWNER_NOTES {
            return Err(format!(
                "this discussion already has {MAX_OWNER_NOTES} owner notes, the most it takes: \
                 start a new one"
            ));
        }
        let text = text.to_string();
        self.append(&st, Event::OwnerNote { round, text }, now)
            .map(|_| true)
    }

    /// Record the contract of a discussion that continues a closed one, with
    /// the owner's notes, in one record. Once, like [`DiscussionLog::start`].
    pub fn start_continuation(
        &self,
        contract: Contract,
        continues: Continues,
        notes: Vec<String>,
        now: u64,
    ) -> Result<(), String> {
        if notes.is_empty() || notes.len() > MAX_OWNER_NOTES {
            return Err(format!(
                "a continuation has 1 to {MAX_OWNER_NOTES} owner notes, not {}: start a new \
                 discussion",
                notes.len()
            ));
        }
        for n in &notes {
            note_ok(n)?;
        }
        let _guard = self.lock()?;
        let st = self.state()?;
        if st.next() != Next::NeedContract {
            return Err("this discussion already has a contract".into());
        }
        let event = Event::Continuation {
            contract,
            continues,
            notes,
        };
        self.append(&st, event, now).map(|_| ())
    }
}
