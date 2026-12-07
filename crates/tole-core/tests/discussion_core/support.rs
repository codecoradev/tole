//! Helpers of the discussion core tests.
#![allow(unused_imports)]
use std::collections::BTreeSet;
use tole_core::discussion::*;
use tole_core::secrets::SecretSet;
use tole_core::skill_draft::is_hidden;

pub fn secrets() -> SecretSet {
    SecretSet::default().with("DEPLOY_TOKEN", "tok-abcdef-0123456789")
}

pub fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

pub fn contract() -> Contract {
    Contract::new(
        "pick-db",
        "Which database for the new service?",
        &strs(&["a choice is named", "the main risk is addressed"]),
        &strs(&["coder", "reviewer", "ops"]),
        100_000,
        None,
        &secrets(),
    )
    .unwrap()
}

pub fn c(round: u32, who: &str, entry: &str, text: &str) -> Contribution {
    Contribution {
        round,
        participant: who.into(),
        entry: entry.into(),
        text: text.into(),
    }
}

pub fn round1() -> Vec<Contribution> {
    vec![
        c(1, "coder", "e1", "Use Postgres."),
        c(
            1,
            "reviewer",
            "e2",
            "Postgres is fine, watch the migrations.",
        ),
        c(1, "ops", "e3", "I would take SQLite for a single node."),
    ]
}

pub fn item(text: &str, by: &str, entry: &str) -> serde_json::Value {
    serde_json::json!({"text": text, "by": by, "entry": entry})
}

pub fn voices(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("voice-{i}")).collect()
}

pub fn good_digest() -> serde_json::Value {
    serde_json::json!({
        "decisions": [item("Postgres is the default", "coder", "e1")],
        "claims": [item("migrations are the risk", "reviewer", "e2")],
        "disagreements": [{"topic": "engine", "positions": [
            item("Postgres", "coder", "e1"), item("SQLite on one node", "ops", "e3")]}],
        "open_questions": ["how many nodes?"],
        "delta": ["first round"]
    })
}

pub fn input<'a>(verdicts: Option<&'a [CriterionVerdict]>) -> GateInput<'a> {
    GateInput {
        round: 1,
        max_rounds: 4,
        tokens_used: 10,
        budget: 1000,
        verdicts,
        stalled_rounds: 0,
        owner_only_disagreement: false,
        pending_approval: false,
    }
}

pub fn met() -> Vec<CriterionVerdict> {
    vec![CriterionVerdict {
        met: true,
        evidence: vec!["e1".into()],
    }]
}

// ------------------------------------------------ background files (#1038)

pub fn bg(path: &str, text: &str) -> Background {
    Background {
        path: path.into(),
        text: text.into(),
        sha256: sha256_hex(text.as_bytes()),
        truncated: false,
        redacted: false,
    }
}
