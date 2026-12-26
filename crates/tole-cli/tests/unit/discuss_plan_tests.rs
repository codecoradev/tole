//! What the start plan of `tole discuss` counts.

use super::tools::note_helpers::{helpers, CONFIG};
use super::tools::tool_args;
use super::*;

#[test]
fn the_estimate_grows_with_the_question_and_says_how_long_it_is() {
    // #1038: a question of 12 000 characters travels with every call, so the
    // dry run's floor and the plan text both carry it.
    let s = SecretSet::default();
    let with = |q: &str| StartArgs {
        question: q.into(),
        ..args(500_000)
    };
    let short = contract(&with("Which database?"), Path::new("."), 1, &s).unwrap();
    let long_q = "q".repeat(tole_core::discussion::MAX_QUESTION_CHARS);
    let long = contract(&with(&long_q), Path::new("."), 1, &s).unwrap();
    let (a, b) = (host::round_floor(&short), host::round_floor(&long));
    // Two participants and the checker each read the question once: about
    // 3 000 tokens apiece on top of the short question's floor.
    assert!(
        b >= a + 3 * 2_900,
        "the floor grows with the question: {a} -> {b}"
    );
    let (pa, pb) = (cost_plan(&short), cost_plan(&long));
    assert!(pa.contains("Question: 15 characters"), "{pa}");
    assert!(
        pb.contains("Question: 12000 characters (about 3000 tokens)"),
        "{pb}"
    );
    assert!(
        pb.contains(&format!("a round reserves at least {b} tokens")),
        "{pb}"
    );
    // The dry run passes a 12 000-character question and writes nothing.
    let dir = tmp("long-dry");
    let cfg = config();
    let (calls, make) = factory(100, agreeable());
    let out = plan(&with(&long_q), &env(&dir, &cfg, make)).unwrap();
    assert!(out.contains("Question: 12000 characters"), "{out}");
    assert!(calls.lock().unwrap().is_empty());
    assert!(!dir.join("pick-db.jsonl").exists());
}

/// #1582: helpers with tools read the background files themselves. The plan
/// reserves for them what their turns do, and does not count or list excerpts.
#[test]
fn the_start_plan_of_helpers_is_what_their_turns_reserve() {
    let (dir, work) = (tmp("plan-helpers"), tmp("plan-helpers-work"));
    let names = ["a.md", "b.md", "c.md", "d.md"];
    for n in names {
        std::fs::write(work.join(n), "\u{e9}".repeat(12_000)).unwrap();
    }
    let cfg = crate::config::parse(CONFIG, Path::new("user.toml")).unwrap();
    let (_, make) = factory(100, agreeable());
    let e = Env {
        delegator: Some(helpers(&dir, CONFIG)),
        ..env_in(&dir, &work, &cfg, make)
    };
    let a = StartArgs {
        files: names.map(String::from).to_vec(),
        budget_tokens: 45_000,
        ..tool_args()
    };
    let est = estimate(&a, &e).unwrap();
    let floor = est["round_floor_tokens"].as_u64().unwrap();
    assert!((40_000..42_000).contains(&floor), "{floor}");
    assert_eq!(est["advice"], serde_json::json!([]), "a round fits");
    let text = est["plan"].as_str().unwrap();
    assert!(
        text.contains(&format!("reserves at least {floor} tokens")),
        "{text}"
    );
    assert!(
        text.contains("reads itself: a.md; b.md; c.md; d.md.")
            && !text.contains("characters shown"),
        "{text}"
    );
    // Too little for the two helpers: said once.
    let poor = StartArgs {
        budget_tokens: 30_000,
        ..a.clone()
    };
    let said = advice_for(&poor, &work, &SecretSet::default());
    assert_eq!(said.len(), 1, "{said:?}");

    // The helpers end without a report, so the round stops; what was reserved
    // for a turn is in the ledger.
    let _ = start(&a, &e);
    let st = state(&dir);
    let c = st.contract.as_ref().unwrap();
    let turns = floor - host::checker_floor(c, &Default::default());
    let asked: Vec<u64> = st
        .reservations
        .values()
        .filter(|r| r.what.starts_with("participant-"))
        .map(|r| r.tokens)
        .collect();
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|t| t * 2 == turns), "{asked:?} {turns}");
}
