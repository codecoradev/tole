//! The uteke documents of a discussion (#588): the goal document and one per
//! round. Built from the ledger's state; never a raw contribution.

use tole_core::discussion::{self, RoundSummary};
use tole_core::discussion_log::{describe, State};

/// The goal document `goal-<id>`: the contract, the status and, once
/// closed, the outcome and the checklist. Never a raw contribution.
pub fn goal_doc(st: &State) -> Option<(String, String)> {
    let c = st.contract.as_ref()?;
    let slug = format!("goal-{}", c.id);
    let mut md = vec![
        format!("# Discussion {}", c.id),
        String::new(),
        format!("Question: {}", c.question),
        String::new(),
        "Acceptance criteria:".to_string(),
    ];
    md.extend(
        c.criteria
            .iter()
            .enumerate()
            .map(|(i, t)| format!("{}. {t}", i + 1)),
    );
    if let Some(k) = &st.continues {
        md.push(String::new());
        md.push(format!("Continues: goal-{}", k.id));
    }
    md.push(String::new());
    md.push(format!(
        "Participants: {}. Budget: {} tokens, {} used. Max rounds: {}.",
        c.participants.join(", "),
        c.budget_tokens,
        st.tokens_used,
        c.max_rounds
    ));
    let rounds: Vec<String> = st
        .summaries
        .keys()
        .map(|r| format!("{slug}-r{r}"))
        .collect();
    if !rounds.is_empty() {
        md.push(format!("Rounds: {}", rounds.join(", ")));
    }
    match &st.closed {
        None => md.push("Status: open.".into()),
        Some((g, _)) => {
            md.push(format!("Outcome: {}.", describe(*g)));
            if let Some((round, v)) = st.verdicts.iter().next_back() {
                md.push(format!("Checklist (claim-checker, round {round}):"));
                for (i, (crit, v)) in c.criteria.iter().zip(v).enumerate() {
                    let met = if v.met { "met" } else { "not met" };
                    md.push(format!("- {}. [{met}] {crit}", i + 1));
                }
            }
        }
    }
    md.push(String::new());
    md.push("Raw contributions stay in the tole discussion ledger.".into());
    // Last: a document is cut at its cap, and the notes may be longer than it.
    for n in &st.notes {
        md.push(String::new());
        md.push(format!("Owner note (round {}): {}", n.round, n.text));
    }
    Some((slug, md.join("\n")))
}

/// The round document `goal-<id>-r<n>` under `goal-<id>`: the digest, or
/// that the round was passed on as written. Never a raw contribution.
pub fn round_doc(st: &State, round: u32) -> Option<(String, String, String)> {
    let c = st.contract.as_ref()?;
    let s = st.summaries.get(&round)?;
    let parent = format!("goal-{}", c.id);
    let slug = format!("{parent}-r{round}");
    let mut md = vec![
        format!("# Discussion {} round {round}", c.id),
        String::new(),
        format!("Parent: {parent}"),
        String::new(),
    ];
    let items = |md: &mut Vec<String>, title: &str, list: &[discussion::Item]| {
        if !list.is_empty() {
            md.push(format!("## {title}"));
            md.extend(
                list.iter()
                    .map(|i| format!("- {} ({}, {})", i.text, i.by, i.entry)),
            );
        }
    };
    match s {
        RoundSummary::Digest(d) => {
            items(&mut md, "Decisions", &d.decisions);
            items(&mut md, "Claims", &d.claims);
            if !d.disagreements.is_empty() {
                md.push("## Disagreements".into());
                for x in &d.disagreements {
                    md.push(format!("- {}", x.topic));
                    md.extend(
                        x.positions
                            .iter()
                            .map(|p| format!("  - {} ({}, {})", p.text, p.by, p.entry)),
                    );
                }
            }
            for (title, list) in [("Open questions", &d.open_questions), ("New", &d.delta)] {
                if !list.is_empty() {
                    md.push(format!("## {title}"));
                    md.extend(list.iter().map(|t| format!("- {t}")));
                }
            }
            items(&mut md, "Actions", &d.actions);
        }
        RoundSummary::Verbatim { contributions, .. } => md.push(format!(
            "Passed on as written ({} contributions, from {}); no digest.",
            contributions.len(),
            speakers(contributions)
        )),
        RoundSummary::Fallback {
            contributions,
            reason,
            ..
        } => md.push(format!(
            "Passed on as written ({} contributions, from {}): {reason}",
            contributions.len(),
            speakers(contributions)
        )),
    }
    if let Some(g) = st.gates.get(&round) {
        md.push(String::new());
        md.push(format!("Gate: {}.", describe(*g)));
    }
    Some((slug, parent, md.join("\n")))
}

fn speakers(cs: &[discussion::Contribution]) -> String {
    cs.iter()
        .map(|c| c.participant.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}
