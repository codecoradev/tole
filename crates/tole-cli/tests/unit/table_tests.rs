use super::*;
use tole_core::discussion::{Contract, CriterionVerdict, Disagreement};
use tole_core::discussion_log::DiscussionLog;
use tole_core::secrets::SecretSet;

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn item(text: &str, by: &str, entry: &str) -> Item {
    Item {
        text: text.into(),
        by: by.into(),
        entry: entry.into(),
    }
}

/// A one-round discussion closed with REPORT; the digest is built from the
/// two contributions' entry ids by `digest`.
fn report(digest: impl Fn(&str, &str) -> Digest) -> (State, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new("tole-table");
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    let c = Contract::new(
        "pick-db",
        "Which database?",
        &strs(&["a choice is named"]),
        &strs(&["coder", "ops"]),
        10_000,
        Some(3),
        &SecretSet::default(),
    )
    .unwrap();
    l.start(c, 1).unwrap();
    let a = l
        .contribute(1, "coder", "Use postgres, see https://example.org/pg.", 2)
        .unwrap();
    let b = l.contribute(1, "ops", "No url here", 2).unwrap();
    l.summarize(RoundSummary::Digest(digest(&a.entry, &b.entry)), 3)
        .unwrap();
    l.check(
        1,
        vec![CriterionVerdict {
            met: true,
            evidence: vec![a.entry.clone()],
        }],
        4,
    )
    .unwrap();
    l.usage(1, 100, 5).unwrap();
    assert_eq!(l.decide(1, 6).unwrap(), Gate::Report);
    l.close("done", 7).unwrap();
    (l.state().unwrap(), dir)
}

fn digest(a: &str, b: &str) -> Digest {
    Digest {
        round: 1,
        decisions: vec![item("use postgres", "coder", a)],
        claims: vec![item("it is boring | and fine", "ops", b)],
        disagreements: vec![Disagreement {
            topic: "hosting".into(),
            positions: vec![item("self-host", "ops", b), item("managed", "coder", a)],
        }],
        open_questions: vec!["which version?".into()],
        actions: vec![],
        delta: vec!["new".into()],
    }
}

#[test]
fn the_table_has_a_row_per_finding_with_its_source_and_check() {
    let (st, _d) = report(digest);
    let t = decision_table(&st).unwrap();
    assert!(t.contains("| item | value | source | confidence |"), "{t}");
    let a = &st.contributions[0].entry;
    let b = &st.contributions[1].entry;
    assert!(
        t.contains(&format!(
            "| decision | use postgres | {a}, https://example.org/pg (by coder) | checked |"
        )),
        "{t}"
    );
    // The pipe is escaped, an entry without a URL shows its id only.
    assert!(
        t.contains(&format!(
            "| claim | it is boring \\| and fine | {b} (by ops) | unchecked |"
        )),
        "{t}"
    );
    assert!(t.contains("| open question | which version? | (no source) | unchecked |"));
}

#[test]
fn a_line_without_a_known_entry_says_no_source() {
    // The ledger refuses a digest that cites an unknown entry, so this is the
    // defensive path: never a made-up source.
    assert_eq!(source(&State::default(), "e999"), "(no source)");
    assert_eq!(source(&State::default(), ""), "(no source)");
}

#[test]
fn every_position_of_a_disagreement_stays_visible() {
    let (st, _d) = report(digest);
    let t = decision_table(&st).unwrap();
    assert!(t.contains("| disagreement: hosting | self-host |"), "{t}");
    assert!(t.contains("| disagreement: hosting | managed |"), "{t}");
}

#[test]
fn only_a_reported_discussion_gets_a_table() {
    let dir = crate::test_dir::TestDir::new("tole-table-open");
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    assert!(decision_table(&l.state().unwrap()).is_none());
}

#[test]
fn a_round_passed_on_as_written_says_there_is_no_digest() {
    let dir = crate::test_dir::TestDir::new("tole-table-verbatim");
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    let c = Contract::new(
        "pick-db",
        "Q?",
        &strs(&["c"]),
        &strs(&["coder"]),
        10_000,
        Some(3),
        &SecretSet::default(),
    )
    .unwrap();
    l.start(c, 1).unwrap();
    let a = l.contribute(1, "coder", "x", 2).unwrap();
    l.summarize(
        RoundSummary::Verbatim {
            round: 1,
            contributions: vec![a.clone()],
        },
        3,
    )
    .unwrap();
    l.check(
        1,
        vec![CriterionVerdict {
            met: true,
            evidence: vec![a.entry],
        }],
        4,
    )
    .unwrap();
    l.usage(1, 10, 5).unwrap();
    assert_eq!(l.decide(1, 6).unwrap(), Gate::Report);
    l.close("done", 7).unwrap();
    let t = decision_table(&l.state().unwrap()).unwrap();
    assert!(t.contains("no digest"), "{t}");
}

#[test]
fn the_template_is_chosen_by_name_and_prose_changes_nothing() {
    assert_eq!(OutcomeTemplate::parse("prose"), Ok(OutcomeTemplate::Prose));
    assert_eq!(
        OutcomeTemplate::parse("decision-table"),
        Ok(OutcomeTemplate::DecisionTable)
    );
    let e = OutcomeTemplate::parse("grid").unwrap_err();
    assert!(
        e.contains("\"prose\"") && e.contains("\"decision-table\""),
        "{e}"
    );
    let (st, _d) = report(digest);
    assert_eq!(
        with_template("text\n".into(), &st, OutcomeTemplate::Prose),
        "text\n"
    );
    let t = with_template("text\n".into(), &st, OutcomeTemplate::DecisionTable);
    assert!(t.starts_with("text\n") && t.contains("Decision table (round 1)"));
}

#[test]
fn a_url_stops_at_punctuation_and_a_bare_scheme_is_none() {
    assert_eq!(first_url("see (https://a.io/x)."), Some("https://a.io/x"));
    assert_eq!(first_url("http://"), None);
    assert_eq!(first_url("none"), None);
}

// ---- the host: the template changes the text, never the calls ----

fn run_with(template: Option<&str>) -> (String, usize) {
    use crate::discuss::tests::{agreeable, config, factory, tmp};
    let dir = tmp("table-e2e");
    let mut cfg = config();
    cfg.discussions = template.map(|t| crate::config::DiscussionsConfig {
        outcome_template: Some(t.into()),
        ..Default::default()
    });
    let (calls, make) = factory(100, agreeable());
    let env = crate::discuss::Env {
        dir: &dir,
        cfg: &cfg,
        paths: (None, None),
        secrets: SecretSet::default(),
        make,
        workdir: &dir,
        delegator: None,
        web: None,
    };
    let args = crate::discuss::StartArgs {
        id: Some("pick-db".into()),
        question: "Which database?".into(),
        criteria: strs(&["a choice is named"]),
        participants: strs(&["coder", "ops"]),
        budget_tokens: 50_000,
        max_rounds: Some(3),
        files: vec![],
        tools: vec![],
        parallel: false,
        web_searches: 0,
    };
    let out = crate::discuss::start(&args, &env).unwrap();
    let n = calls.lock().unwrap().len();
    // `show` of the finished discussion, in the same template.
    let shown = crate::discuss::show_with(
        &dir,
        Some("pick-db"),
        false,
        &env.secrets,
        OutcomeTemplate::of(&cfg),
    )
    .unwrap();
    (format!("{out}\n---show---\n{shown}"), n)
}

#[test]
fn the_default_is_prose_and_decision_table_adds_a_table_with_no_extra_call() {
    let (prose, prose_calls) = run_with(None);
    assert!(!prose.contains("Decision table"), "{prose}");
    let (explicit, _) = run_with(Some("prose"));
    assert!(!explicit.contains("Decision table"), "{explicit}");
    let (table, table_calls) = run_with(Some("decision-table"));
    // The agreeable run reports (the scribe is not needed for a small round),
    // so the table (here: no digest) is shown by `start` and by `show`.
    assert_eq!(table.matches("Decision table").count(), 2, "{table}");
    assert_eq!(prose_calls, table_calls);
}
