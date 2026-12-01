//! What a hit carries and how the result is bounded: through the tool
//! directly, on a ledger built by hand.

use super::*;

#[test]
fn hits_carry_id_seq_kind_and_a_bounded_excerpt_oldest_first() {
    let (mut s, _dir) = storage("shape");
    let long = format!("{} needle {}", "x".repeat(600), "y".repeat(600));
    let user = msg(&mut s, "user", "a needle in a user message");
    let (intent, result) = settled(
        &mut s,
        "detail",
        json!({ "path": "needle.txt" }),
        json!({ "stdout": long }),
    );
    msg(&mut s, "assistant", "nothing here");
    let reg = registry(&s, "unused");
    let all = search(&reg, json!({ "query": "needle" }));
    assert_eq!(all["truncated"], json!(false));
    assert_eq!(
        ids(&all),
        [user.id.as_str(), intent.id.as_str(), result.id.as_str()]
    );
    assert_eq!(hits(&all)[0]["seq"], json!(user.seq));
    assert_eq!(hits(&all)[0]["kind"], "message");
    assert_eq!(hits(&all)[0]["role"], "user");
    assert!(hits(&all)[0].get("tool").is_none());
    assert_eq!(hits(&all)[1]["kind"], "intent");
    assert_eq!(hits(&all)[1]["tool"], "detail");
    assert!(hits(&all)[1]["excerpt"]
        .as_str()
        .unwrap()
        .contains("needle.txt"));
    assert_eq!(hits(&all)[2]["kind"], "tool_result");
    // The excerpt is a window around the match, cut on both sides.
    let excerpt = hits(&all)[2]["excerpt"].as_str().unwrap();
    assert!(
        excerpt.starts_with('…') && excerpt.ends_with('…'),
        "{excerpt}"
    );
    assert!(excerpt.contains("needle"));
    assert_eq!(excerpt.chars().count(), EXCERPT_CHARS + 2);
    // The kind filter keeps one kind only.
    let only = search(&reg, json!({ "query": "needle", "kind": "intent" }));
    assert_eq!(ids(&only), [intent.id.as_str()]);
    assert!(hits(&search(&reg, json!({ "query": "needle", "kind": "error" }))).is_empty());
    // Case-sensitive, as the spec says.
    assert!(hits(&search(&reg, json!({ "query": "NEEDLE" }))).is_empty());
}

#[test]
fn bad_input_is_an_error_and_the_limit_is_clamped() {
    let (mut s, _dir) = storage("input");
    let reg = registry(&s, "unused");
    let t = reg.get(NAME).unwrap();
    let bad = [
        json!({}),
        json!({ "query": "" }),
        json!({ "query": "  " }),
        json!({ "query": 7 }),
        json!({ "query": "x", "kind": 3 }),
        json!({ "query": "x", "kind": "messages" }),
        json!({ "query": "x", "limit": 0 }),
        json!({ "query": "x", "limit": -1 }),
        json!({ "query": "x", "limit": "many" }),
        json!({ "query": "x", "limit": 1.5 }),
    ];
    for input in bad {
        assert!(t.execute(input.clone()).is_err(), "{input}");
    }
    // A match on every entry: the default limit, then the clamp.
    for i in 0..80 {
        msg(&mut s, "user", &format!("match number {i}"));
    }
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "match number" }));
    assert_eq!(hits(&out).len(), history::DEFAULT_LIMIT);
    assert_eq!(out["truncated"], json!(true));
    let out = search(&reg, json!({ "query": "match number", "limit": 1000 }));
    assert_eq!(hits(&out).len(), MAX_LIMIT);
    assert_eq!(out["truncated"], json!(true));
    let out = search(&reg, json!({ "query": "match number", "limit": 3 }));
    assert_eq!(
        (hits(&out).len(), out["truncated"].clone()),
        (3, json!(true))
    );
    // Past the maximum, a limit is the maximum (80 entries match).
    for limit in [MAX_LIMIT, 2 * MAX_LIMIT] {
        let out = search(&reg, json!({ "query": "match number", "limit": limit }));
        assert_eq!(
            (hits(&out).len(), out["truncated"].clone()),
            (MAX_LIMIT, json!(true))
        );
    }
    let out = search(
        &reg,
        json!({ "query": "match number", "limit": MAX_LIMIT - 1 }),
    );
    assert_eq!(hits(&out).len(), MAX_LIMIT - 1);
}

/// The whole result is capped in bytes: multibyte excerpts would otherwise
/// carry several bytes per character past the per-hit limit.
#[test]
fn the_result_is_capped_in_bytes_and_says_so() {
    let (mut s, _dir) = storage("cap");
    for i in 0..60 {
        msg(
            &mut s,
            "user",
            &format!("{} ✓match{i}✓ {}", "é".repeat(400), "é".repeat(400)),
        );
    }
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "match", "limit": MAX_LIMIT }));
    let bytes = json!(hits(&out)).to_string().len();
    assert!(bytes <= MAX_RESULT_BYTES, "{bytes}");
    assert!(
        bytes > MAX_RESULT_BYTES / 2,
        "the cap is what stopped it: {bytes}"
    );
    assert_eq!(out["truncated"], json!(true));
    assert!(hits(&out).len() < MAX_LIMIT);
}
