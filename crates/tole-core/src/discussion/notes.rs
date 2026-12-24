//! What the owner adds to a discussion after its contract (#1078): a note,
//! and the reference to the closed discussion a new one continues.
//!
//! A note is data like the question: it passes the same sanitizer, it is shown
//! only inside a fence, and it is text and nothing else. It cannot name a
//! tool, a participant, a file, a budget or a round limit: those are the
//! contract's, which a note never changes.

use super::{sanitize, Gate, Item, RoundSummary, MAX_QUESTION_CHARS};
use crate::secrets::SecretSet;
use serde::{Deserialize, Serialize};

/// Longest owner note, in characters: the question's limit. Over it a note is
/// refused, never cut.
pub const MAX_NOTE_CHARS: usize = MAX_QUESTION_CHARS;
/// Most owner notes one discussion holds, the ones it carries over from the
/// discussions it continues included. Every later call reads all of them, and
/// a continuation holds them in one ledger record: six of the longest, in
/// 4-byte characters, fit it next to the longest contract.
pub const MAX_OWNER_NOTES: usize = 6;
/// Most characters of the earlier discussion's last round a continuation
/// keeps.
pub const MAX_CONTINUES_CHARS: usize = 16_000;

/// One owner note, folded from the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerNote {
    /// The ledger line that holds it.
    pub seq: u64,
    /// The round that was open when it was written.
    pub round: u32,
    pub text: String,
}

/// The closed discussion a new one continues: its id, how it ended and what
/// its last round said, so the new ledger replays without the old file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Continues {
    pub id: String,
    pub outcome: Gate,
    /// Participants' statements, sanitized and capped at
    /// [`MAX_CONTINUES_CHARS`]; empty when no round was finished.
    pub summary: String,
}

/// Most passes [`clean_note`] makes. Two settle nearly every text.
const CLEAN_PASSES: usize = 8;

/// An owner note through the question's sanitizer: refused when it is empty
/// or over [`MAX_NOTE_CHARS`], never cut.
///
/// The sanitizer runs until it changes nothing: a neutralized fence marker can
/// uncover a secret (`--password <<<value`), which the next pass masks. The
/// ledger's own check, which knows no secret by value, is part of each pass,
/// so what this returns is always recorded.
pub fn clean_note(raw: &str, secrets: &SecretSet) -> Result<String, String> {
    let pass = |text: &str| {
        let known = sanitize(text, secrets, usize::MAX).text;
        let shapes = sanitize(&known, &SecretSet::default(), usize::MAX).text;
        shapes.trim().to_string()
    };
    let mut text = raw.to_string();
    let mut passes = 0;
    loop {
        let next = pass(&text);
        if next == text {
            break;
        }
        passes += 1;
        if passes > CLEAN_PASSES {
            return Err("the note cannot be cleaned of secrets; word it differently".into());
        }
        text = next;
    }
    let n = text.chars().count();
    if n > MAX_NOTE_CHARS {
        return Err(format!(
            "the note is {n} characters, over the {MAX_NOTE_CHARS}-character limit; nothing was \
             dropped and nothing started. Shorten it and try again"
        ));
    }
    if text.is_empty() {
        return Err("the note is empty".into());
    }
    Ok(text)
}

/// The ledger's own check of a note: what [`clean_note`] returns passes it,
/// so text with a fence marker or a control character is never recorded.
pub(super) fn note_ok(text: &str) -> Result<(), String> {
    match clean_note(text, &SecretSet::default()) {
        Ok(t) if t == text => Ok(()),
        Ok(_) => Err("an owner note must go through the sanitizer first".into()),
        Err(e) => Err(e),
    }
}

/// What a continuation keeps of the earlier discussion's last round. Entry
/// ids are left out on purpose: they are the OLD ledger's, and a model citing
/// one would name another entry of the new ledger.
pub fn earlier_summary(last: Option<&RoundSummary>, secrets: &SecretSet) -> String {
    let Some(last) = last else {
        return String::new();
    };
    let mut out = Vec::new();
    match last {
        RoundSummary::Digest(d) => {
            let mut items = |title: &str, list: &[Item]| {
                out.extend(
                    list.iter()
                        .map(|i| format!("{title} ({}): {}", i.by, i.text)),
                );
            };
            // Disagreements first: if the cap cuts, it cuts no dissent before
            // agreement.
            for x in &d.disagreements {
                items(&format!("disagreement on {}", x.topic), &x.positions);
            }
            items("decision", &d.decisions);
            items("claim", &d.claims);
            items("action", &d.actions);
            out.extend(
                d.open_questions
                    .iter()
                    .map(|q| format!("open question: {q}")),
            );
        }
        // Every voice gets the same share, so a cut never drops one.
        RoundSummary::Verbatim { contributions, .. }
        | RoundSummary::Fallback { contributions, .. } => {
            let share = MAX_CONTINUES_CHARS / contributions.len().max(1);
            out.extend(contributions.iter().map(|c| {
                let line = format!("{} wrote: {}", c.participant, c.text);
                sanitize(&line, secrets, share.saturating_sub(1)).text
            }));
        }
    }
    let s = sanitize(&out.join("\n"), secrets, MAX_CONTINUES_CHARS);
    if s.truncated {
        format!(
            "{}\n[cut: only the first {MAX_CONTINUES_CHARS} characters]",
            s.text
        )
    } else {
        s.text
    }
}
