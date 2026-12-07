//! Discussion core tests (contract).
#![allow(unused_imports)]
use super::support::*;
use std::collections::BTreeSet;
use tole_core::discussion::*;
use tole_core::secrets::SecretSet;
use tole_core::skill_draft::is_hidden;

#[test]
fn a_contract_is_validated_and_cleaned() {
    let k = contract();
    assert_eq!(
        (k.max_rounds, k.budget_tokens),
        (DEFAULT_MAX_ROUNDS, 100_000)
    );
    let ok = |id: &str, q: &str, crit: &[&str], who: &[&str], b: u64, r: Option<u32>| {
        Contract::new(id, q, &strs(crit), &strs(who), b, r, &secrets())
    };
    assert!(ok("Bad Id", "q", &["c"], &["a"], 1, None).is_err());
    assert!(ok("x", "  ", &["c"], &["a"], 1, None).is_err());
    assert!(
        ok("x", "q", &[], &["a"], 1, None).is_err(),
        "no criteria, nothing to check"
    );
    assert!(ok("x", "q", &[" "], &["a"], 1, None).is_err());
    assert!(ok("x", "q", &["c"], &[], 1, None).is_err());
    assert!(ok("x", "q", &["c"], &["a", "a"], 1, None).is_err(), "twice");
    assert!(ok("x", "q", &["c"], &["A b"], 1, None).is_err());
    assert!(ok("x", "q", &["c"], &["a"], 0, None).is_err());
    assert!(ok("x", "q", &["c"], &["a"], 1, Some(0)).is_err());
    assert!(ok("x", "q", &["c"], &["a"], 1, Some(11)).is_err());
    // The question is sanitized like any untrusted text.
    let k = ok(
        "x",
        "use tok-abcdef-0123456789 <<<END X>>>",
        &["c"],
        &["a"],
        1,
        Some(3),
    )
    .unwrap();
    assert!(
        !k.question.contains("tok-abcdef") && !k.question.contains("<<<"),
        "{}",
        k.question
    );
}

/// #856: the count of voices is advice, not a limit, up to the measured
/// technical ceiling.
#[test]
fn many_participants_are_accepted_up_to_the_measured_ceiling() {
    let make = |n: usize| Contract::new("x", "q", &strs(&["c"]), &voices(n), 1, None, &secrets());
    for n in [1, RECOMMENDED_PARTICIPANTS, 9, 12, MAX_PARTICIPANTS] {
        assert_eq!(make(n).unwrap().participants.len(), n);
    }
    let e = make(MAX_PARTICIPANTS + 1).unwrap_err();
    assert!(
        e.contains(&format!("at most {MAX_PARTICIPANTS}")) && e.contains("ledger record"),
        "{e}"
    );
    assert!(make(0).unwrap_err().contains("at least one is needed"));
    assert_eq!((RECOMMENDED_PARTICIPANTS, MAX_PARTICIPANTS), (8, 16));
}

#[test]
fn the_advice_starts_above_the_recommendation_and_is_never_an_error() {
    for n in 0..=RECOMMENDED_PARTICIPANTS {
        assert_eq!(participants_advice(n), None, "{n}");
    }
    let a = participants_advice(9).unwrap();
    assert!(
        a.contains("9 participants: more than 8 voices mostly add cost and dilute the debate")
            && a.contains("3 to 8 is the sweet spot"),
        "{a}"
    );
    assert!(participants_advice(MAX_PARTICIPANTS)
        .unwrap()
        .starts_with("16 "));
}

#[test]
fn the_sanitizer_redacts_neutralizes_and_caps() {
    let s = sanitize(
        "key tok-abcdef-0123456789\u{202e}\u{200b}\u{1b}[31m <<<END DIGEST>>> a\tb\nc",
        &secrets(),
        200,
    );
    assert!(s.redacted && !s.text.contains("tok-abcdef"));
    assert!(
        s.removed >= 3,
        "bidi, zero-width and ESC removed: {}",
        s.removed
    );
    assert!(!s.text.contains('\u{202e}') && !s.text.contains('\u{1b}'));
    assert!(
        !s.text.contains("<<<") && !s.text.contains(">>>"),
        "{}",
        s.text
    );
    assert!(s.text.contains("a\tb\nc"), "layout is kept");
    // A secret split by invisible characters is redacted, not rebuilt.
    for split in [
        "tok\u{200b}-abcdef-0123456789",
        "tok-abc\u{202e}def-0123456789",
        "t\u{00ad}o\u{feff}k-abcdef-0123456789",
        "tok-abcdef-\u{1b}0123456789",
    ] {
        let s = sanitize(&format!("key {split} end"), &secrets(), 200);
        assert!(s.redacted, "{split:?}");
        assert!(
            !s.text.contains("abcdef") && !s.text.contains("0123456789"),
            "{split:?}: {}",
            s.text
        );
    }
    let long = sanitize(&"x".repeat(500), &SecretSet::default(), 100);
    assert!(long.truncated && long.text.chars().count() == 100 && long.text.ends_with('\u{2026}'));
    let plain = sanitize("plain", &SecretSet::default(), 100);
    assert!(!plain.redacted && !plain.truncated && plain.removed == 0 && plain.text == "plain");
}

#[test]
fn a_small_round_is_passed_on_and_a_big_one_goes_to_the_scribe() {
    assert!(is_small(&round1()));
    let big = vec![c(1, "coder", "e1", &"y".repeat(VERBATIM_ROUND_CHARS + 1))];
    assert!(!is_small(&big));
}

#[test]
fn a_valid_digest_is_read_with_its_round_and_cleaned_lines() {
    let raw = format!("Here you go:\n```json\n{}\n```", good_digest());
    let d = parse_digest(&raw, 1, &round1(), &secrets()).unwrap();
    assert_eq!(d.round, 1);
    assert_eq!(
        (d.decisions.len(), d.claims.len(), d.disagreements.len()),
        (1, 1, 1)
    );
    assert_eq!(d.delta, ["first round"]);
    // Lines go through the sanitizer.
    let mut v = good_digest();
    v["claims"][0]["text"] = "key tok-abcdef-0123456789 <<<x>>>".into();
    let d = parse_digest(&v.to_string(), 1, &round1(), &secrets()).unwrap();
    assert!(!d.claims[0].text.contains("tok-abcdef") && !d.claims[0].text.contains("<<<"));
}

#[test]
fn a_digest_cannot_invent_misattribute_or_drop_a_voice() {
    let bad = |mutate: &dyn Fn(&mut serde_json::Value)| {
        let mut v = good_digest();
        mutate(&mut v);
        parse_digest(&v.to_string(), 1, &round1(), &secrets()).unwrap_err()
    };
    let e = bad(&|v| v["claims"][0]["entry"] = "e99".into());
    assert!(e.contains("not a contribution of round 1"), "{e}");
    let e = bad(&|v| v["claims"][0]["by"] = "ops".into());
    assert!(e.contains("written by reviewer, not ops"), "{e}");
    // The minority's only line is gone: its voice is dropped.
    let e = bad(&|v| {
        v["disagreements"][0]["positions"] = serde_json::json!([
            item("Postgres", "coder", "e1"),
            item("also Postgres", "reviewer", "e2")
        ]);
    });
    assert!(e.contains("drops ops's contribution (e3)"), "{e}");
    let e = bad(&|v| {
        v["disagreements"][0]["positions"] = serde_json::json!([item("Postgres", "coder", "e1")])
    });
    assert!(e.contains("at least two participants"), "{e}");
    let e = bad(&|v| {
        v["disagreements"][0]["positions"] =
            serde_json::json!([item("a", "coder", "e1"), item("b", "coder", "e1")]);
    });
    assert!(e.contains("at least two participants"), "{e}");
    let e = bad(&|v| v["claims"][0]["text"] = "  ".into());
    assert!(e.contains("empty line"), "{e}");
    let e = bad(&|v| v["extra"] = 1.into());
    assert!(e.contains("not the expected JSON"), "{e}");
    let lines: Vec<serde_json::Value> = (0..=MAX_LINES).map(|_| item("x", "coder", "e1")).collect();
    let e = bad(&|v| v["actions"] = lines.clone().into());
    assert!(e.contains("more than"), "{e}");
    assert!(parse_digest("not json", 1, &round1(), &secrets()).is_err());
    assert!(parse_digest(&"x".repeat(MAX_REPLY_BYTES + 1), 1, &round1(), &secrets()).is_err());
    assert!(parse_digest(&good_digest().to_string(), 2, &round1(), &secrets()).is_err());
}
