//! The decision-table outcome template (#1047): the owner-facing outcome of a
//! finished discussion as a table of the last digest, one row per finding with
//! the entry it rests on.
//!
//! Rendering is local. It reads records the ledger already holds (the last
//! digest, the contributions, the claim-checker's last verdicts) and calls no
//! model, so it cannot drop a dissent the scribe kept or add a finding the
//! digest does not carry. The ledger format is untouched.
//!
//! Columns: item, value, source, confidence.
//! - source: the ledger entry id the digest line cites, plus the first URL
//!   that entry's contribution holds; `(no source)` when the line cites no
//!   entry the discussion knows.
//! - confidence: `checked` when the claim-checker cited that entry as
//!   evidence for a criterion it called met, `unchecked` otherwise. The digest
//!   itself carries no confidence, so none is invented.

use std::path::Path;

use tole_core::discussion::{Digest, Gate, Item, RoundSummary};
use tole_core::discussion_log::{DiscussionLog, State};
use tole_core::secrets::SecretSet;

use super::{finish, Env};
use crate::discussion_host::Outcome;

/// Longest cell, in characters.
const CELL_CHARS: usize = 300;

/// How the owner-facing outcome is shown, from `[discussions]
/// outcome_template`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutcomeTemplate {
    /// The host-built text, as it always was.
    #[default]
    Prose,
    /// The text followed by the decision table.
    DecisionTable,
}

impl OutcomeTemplate {
    /// The value of `outcome_template`, or why it is not allowed.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "prose" => Ok(Self::Prose),
            "decision-table" => Ok(Self::DecisionTable),
            other => Err(format!(
                "outcome_template must be \"prose\" or \"decision-table\", got {other:?}"
            )),
        }
    }

    /// The configured template; an unset or invalid value is `Prose` (an
    /// invalid one is refused at load, so it does not reach here).
    pub fn of(cfg: &crate::config::Config) -> Self {
        cfg.discussions
            .as_ref()
            .and_then(|d| d.outcome_template.as_deref())
            .and_then(|t| Self::parse(t).ok())
            .unwrap_or_default()
    }
}

/// `text` followed by the decision table of `st`, when the template asks for
/// it and the gate reported.
pub fn with_template(text: String, st: &State, template: OutcomeTemplate) -> String {
    match (template, decision_table(st)) {
        (OutcomeTemplate::DecisionTable, Some(t)) => format!("{text}\n{t}"),
        _ => text,
    }
}

/// The table of the last digest of a discussion the gate closed with REPORT;
/// `None` for any other state.
pub fn decision_table(st: &State) -> Option<String> {
    match &st.closed {
        Some((Gate::Report, _)) => {}
        _ => return None,
    }
    let last = st.summaries.values().next_back()?;
    let d = match last {
        RoundSummary::Digest(d) => d,
        other => {
            return Some(format!(
                "Decision table: not available, round {} was passed on as written (no digest).\n",
                other.round()
            ))
        }
    };
    let checked: Vec<&str> = st
        .verdicts
        .values()
        .next_back()
        .into_iter()
        .flatten()
        .filter(|v| v.met)
        .flat_map(|v| v.evidence.iter().map(String::as_str))
        .collect();
    let src = |i: &Item| source(st, &i.entry);
    let conf = |i: &Item| {
        if checked.contains(&i.entry.as_str()) {
            "checked"
        } else {
            "unchecked"
        }
    };
    let mut rows: Vec<[String; 4]> = Vec::new();
    let mut push = |kind: &str, i: &Item, label: String| {
        rows.push([
            format!("{kind}{label}"),
            i.text.clone(),
            format!("{} (by {})", src(i), i.by),
            conf(i).to_string(),
        ])
    };
    for i in &d.decisions {
        push("decision", i, String::new());
    }
    for i in &d.claims {
        push("claim", i, String::new());
    }
    for dis in &d.disagreements {
        for i in &dis.positions {
            push("disagreement", i, format!(": {}", dis.topic));
        }
    }
    for i in &d.actions {
        push("action", i, String::new());
    }
    for q in &d.open_questions {
        rows.push([
            "open question".into(),
            q.clone(),
            "(no source)".into(),
            "unchecked".into(),
        ]);
    }
    Some(render(d, &rows))
}

fn render(d: &Digest, rows: &[[String; 4]]) -> String {
    let mut s = format!("Decision table (round {}):\n\n", d.round);
    if rows.is_empty() {
        s.push_str("(the digest holds no findings)\n");
        return s;
    }
    s.push_str("| item | value | source | confidence |\n|---|---|---|---|\n");
    for r in rows {
        s.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            cell(&r[0]),
            cell(&r[1]),
            cell(&r[2]),
            cell(&r[3])
        ));
    }
    s
}

/// The source of a digest line: its entry id and the first URL in that
/// entry's contribution, or `(no source)`.
fn source(st: &State, entry: &str) -> String {
    let Some(c) = st.contributions.iter().find(|c| c.entry == entry) else {
        return "(no source)".into();
    };
    match first_url(&c.text) {
        Some(u) => format!("{entry}, {u}"),
        None => entry.to_string(),
    }
}

fn first_url(text: &str) -> Option<&str> {
    let at = text.find("http://").or_else(|| text.find("https://"))?;
    let rest = &text[at..];
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '`'))
        .unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches(['.', ',', ';', ':']);
    (url.len() > "https://".len()).then_some(url)
}

/// A table cell: one line, no pipes, bounded.
fn cell(s: &str) -> String {
    let one: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let one = one.replace('|', "\\|");
    let one = one.trim();
    if one.chars().count() > CELL_CHARS {
        let cut: String = one.chars().take(CELL_CHARS).collect();
        format!("{cut}...")
    } else {
        one.to_string()
    }
}

/// [`finish`], then the decision table when `[discussions] outcome_template`
/// asks for it (#1047). Read from the ledger the run just wrote; a ledger
/// that cannot be read leaves the prose as it is.
pub(super) fn finish_in(out: &Outcome, id: &str, env: &Env<'_>) -> String {
    let text = finish(out, &env.secrets);
    templated(
        text,
        env.dir,
        id,
        OutcomeTemplate::of(env.cfg),
        &env.secrets,
    )
}

pub(super) fn templated(
    text: String,
    dir: &Path,
    id: &str,
    template: OutcomeTemplate,
    secrets: &SecretSet,
) -> String {
    if template == OutcomeTemplate::Prose {
        return text;
    }
    match DiscussionLog::at(dir, id).and_then(|l| l.state()) {
        Ok(st) => secrets
            .redact(&with_template(text, &st, template))
            .into_owned(),
        Err(_) => text,
    }
}

/// [`show`] with the owner's outcome template: for one discussion in the
/// text view, `DecisionTable` adds the table of a finished one (#1047). The
/// JSON view and the list are the same under every template.
pub fn show_with(
    dir: &Path,
    id: Option<&str>,
    as_json: bool,
    secrets: &SecretSet,
    template: OutcomeTemplate,
) -> Result<String, String> {
    if let Some(id) = id {
        if !tole_core::discussion::id_ok(id) {
            return Err(format!("invalid discussion id {id:?}"));
        }
    }
    let text = crate::audit_discussion::discussions(dir, id, as_json, secrets)?;
    Ok(match id {
        Some(id) if !as_json => templated(text, dir, id, template, secrets),
        _ => text,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/table_tests.rs"]
mod tests;
