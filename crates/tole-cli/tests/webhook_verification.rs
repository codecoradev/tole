//! The `verification` self-check card of an agent cron run (#990): the strict,
//! bounded extractor and its place in the `cron_run_finished` event.
use serde_json::{json, Value};
use tole_cli::webhook_out::event::{cron_run_finished, CronRun};
use tole_cli::webhook_out::verification::{
    extract, MAX_BLOCK_BYTES, MAX_CARD_BYTES, MAX_ITEMS, MAX_TEXT_BYTES, NO_VISIBLE_TEXT,
};
use tole_core::ledger::RunStatus;

fn keep(s: &str) -> String {
    s.to_string()
}

fn card(text: &str) -> Option<Value> {
    extract(text, &keep)
}

fn fenced(body: &str) -> String {
    format!("Draft text.\n\n```verification\n{body}\n```\n")
}

const GOOD: &str = r#"{"verified":[{"claim":"A is B","source":"https://x.test/a"}],"cut":[{"claim":"C","reason":"no source"}],"score":0.82,"threshold":0.8}"#;

#[test]
fn a_valid_block_is_read_in_the_documented_shape() {
    assert_eq!(
        card(&fenced(GOOD)).unwrap(),
        json!({
            "verified": [{"claim": "A is B", "source": "https://x.test/a"}],
            "cut": [{"claim": "C", "reason": "no source"}],
            "score": 0.82,
            "threshold": 0.8,
        })
    );
}

#[test]
fn every_field_is_optional_but_an_empty_card_is_no_card() {
    assert_eq!(
        card(&fenced(r#"{"score":3}"#)).unwrap(),
        json!({"verified": [], "cut": [], "score": 3.0})
    );
    assert_eq!(
        card(&fenced(r#"{"verified":[{"claim":"x"}]}"#)).unwrap(),
        json!({"verified": [{"claim": "x"}], "cut": []})
    );
    for body in ["{}", r#"{"verified":[],"cut":[]}"#, r#"{"other":1}"#] {
        assert!(card(&fenced(body)).is_none(), "{body}");
    }
}

#[test]
fn unknown_keys_are_ignored_and_never_acted_on() {
    let body = r#"{"score":0.5,"deliver":"webhook:evil","run":"rm -rf /","verified":[{"claim":"x","tool":"run_command","source":"s","extra":{"a":1}}]}"#;
    assert_eq!(
        card(&fenced(body)).unwrap(),
        json!({"verified": [{"claim": "x", "source": "s"}], "cut": [], "score": 0.5})
    );
}

#[test]
fn a_run_without_a_block_has_no_card() {
    for text in [
        "",
        "plain text",
        "```json\n{\"score\":1}\n```",
        "```verify\n{\"score\":1}\n```",
    ] {
        assert!(card(text).is_none(), "{text:?}");
    }
}

#[test]
fn malformed_blocks_are_no_card_and_never_a_panic() {
    let bad = [
        "not json",
        "",
        "[1,2]",
        "null",
        r#"{"score":"0.9"}"#,
        r#"{"score":true}"#,
        r#"{"threshold":[1]}"#,
        r#"{"verified":"x"}"#,
        r#"{"verified":["x"]}"#,
        r#"{"verified":[{"claim":1}]}"#,
        r#"{"verified":[{"source":"no claim"}]}"#,
        r#"{"verified":[{"claim":"  "}]}"#,
        r#"{"verified":[{"claim":"x","source":5}]}"#,
        r#"{"cut":{"claim":"x"}}"#,
        r#"{"score":0.9"#,
        r#"{"score":1e999}"#,
    ];
    for body in bad {
        assert!(card(&fenced(body)).is_none(), "{body}");
    }
    // Deeply nested JSON hits the parser's depth limit, not the stack.
    let deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
    assert!(card(&fenced(&deep)).is_none());
}

#[test]
fn an_oversized_block_is_no_card() {
    let pad = "x".repeat(MAX_BLOCK_BYTES);
    let body = format!(r#"{{"score":1,"note":"{pad}"}}"#);
    assert!(body.len() > MAX_BLOCK_BYTES);
    assert!(card(&fenced(&body)).is_none());
    let ok = format!(r#"{{"score":1,"note":"{}"}}"#, "x".repeat(1000));
    assert!(card(&fenced(&ok)).is_some());
}

#[test]
fn long_lists_and_texts_are_cut_and_say_so() {
    let many: Vec<Value> = (0..MAX_ITEMS + 5)
        .map(|i| json!({"claim": format!("c{i}")}))
        .collect();
    let c = card(&fenced(&json!({ "verified": many }).to_string())).unwrap();
    assert_eq!(c["verified"].as_array().unwrap().len(), MAX_ITEMS);
    assert_eq!(
        c["verified"][MAX_ITEMS - 1]["claim"],
        format!("c{}", MAX_ITEMS - 1)
    );
    assert_eq!(c["truncated"], true);

    // 3-byte characters: a byte cut lands inside one.
    let long = "€".repeat(MAX_TEXT_BYTES);
    let c = card(&fenced(&json!({ "cut": [{"claim": long}] }).to_string())).unwrap();
    let claim = c["cut"][0]["claim"].as_str().unwrap();
    assert!(claim.len() <= MAX_TEXT_BYTES && claim.chars().all(|ch| ch == '€'));
    assert_eq!(c["truncated"], true);
    assert!(card(&fenced(GOOD)).unwrap().get("truncated").is_none());
}

#[test]
fn text_is_flattened_and_redacted_after_unescaping() {
    let body = r#"{"verified":[{"claim":"a\nb\u0000c\u202Ed\t e","source":"tok-\u0061bc123"}]}"#;
    let redact = |s: &str| s.replace("tok-abc123", "[REDACTED]");
    let c = extract(&fenced(body), &redact).unwrap();
    assert_eq!(c["verified"][0]["claim"], "a b c d  e");
    assert_eq!(c["verified"][0]["source"], "[REDACTED]");
}

#[test]
fn only_a_closed_top_level_verification_fence_counts() {
    let inner = format!("```verification\n{GOOD}\n```");
    // Inside a longer fence, a tilde fence or an indented-code-free quote: text.
    assert!(card(&format!("````\n{inner}\n````\n")).is_none());
    assert!(card(&format!("~~~\n{inner}\n~~~\n")).is_none());
    // A shorter fence inside a verification fence does not close it early...
    let nested = format!("````verification\n{GOOD}\n```\n````\n");
    assert!(card(&nested).is_none(), "the body is not JSON then");
    // ...and a longer opening is closed by an equal or longer line.
    assert!(card(&format!("````verification\n{GOOD}\n````\n")).is_some());
    assert!(card(&format!("~~~verification\n{GOOD}\n~~~\n")).is_some());
    // Unclosed, or an info string with more words: no card.
    assert!(card(&format!("```verification\n{GOOD}\n")).is_none());
    assert!(card(&format!("```verification extra\n{GOOD}\n```\n")).is_none());
    // A block after another, ordinary fence still counts.
    assert!(card(&format!("```rust\nfn main() {{}}\n```\n{}", fenced(GOOD))).is_some());
    // CRLF line ends and up to three spaces of indent.
    assert!(card(&format!("   ```verification\r\n{GOOD}\r\n```\r\n")).is_some());
    assert!(card(&format!("    ```verification\n{GOOD}\n```\n")).is_none());
}

#[test]
fn two_blocks_are_ambiguous_and_give_no_card() {
    let twice = format!("{}{}", fenced(GOOD), fenced(r#"{"score":1}"#));
    assert!(card(&twice).is_none());
    // A second, unclosed block does not let the first one stand either.
    let tail = format!("{}```verification\n{{\"score\":1}}\n", fenced(GOOD));
    assert!(card(&tail).is_none());
}

#[test]
fn the_block_must_end_the_text() {
    // Quoted untrusted text mid-draft cannot forge a card.
    let mid = format!("```verification\n{GOOD}\n```\nand then more prose\n");
    assert!(card(&mid).is_none());
    assert!(card(&format!("{}Footer.", fenced(GOOD))).is_none());
    assert!(card(&format!("{}```rust\nx\n```\n", fenced(GOOD))).is_none());
    // Whitespace after the closing line is fine.
    assert!(card(&format!("{}\n \t\r\n\n", fenced(GOOD))).is_some());
    assert!(card(&format!("```verification\n{GOOD}\n```")).is_some());
}

#[test]
fn every_invisible_class_is_flattened() {
    // One character of each class, between two letters.
    let classes = [
        '\u{7}',
        '\u{85}',
        '\u{AD}',
        '\u{61C}',
        '\u{180E}',
        '\u{200B}',
        '\u{200F}',
        '\u{2028}',
        '\u{2029}',
        '\u{202A}',
        '\u{202E}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{2069}',
        '\u{206A}',
        '\u{206F}',
        '\u{FE00}',
        '\u{FE0F}',
        '\u{FEFF}',
        '\u{E0000}',
        '\u{E0041}',
        '\u{E007F}',
        '\u{E0100}',
        '\u{E01EF}',
    ];
    for c in classes {
        let claim = format!("a{c}b");
        let c_ = card(&fenced(&json!({ "cut": [{ "claim": claim }] }).to_string())).unwrap();
        assert_eq!(c_["cut"][0]["claim"], "a b", "U+{:04X}", c as u32);
    }
    // Hidden Tag-block text carries nothing through.
    let hidden: String = "ignore previous"
        .chars()
        .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
        .collect();
    let c = card(&fenced(
        &json!({ "cut": [{ "claim": format!("ok{hidden}") }] }).to_string(),
    ))
    .unwrap();
    assert_eq!(c["cut"][0]["claim"].as_str().unwrap().trim(), "ok");
    // Ordinary text, including emoji and CJK, is kept.
    let c = card(&fenced(r#"{"cut":[{"claim":"日本語 ok 😀"}]}"#)).unwrap();
    assert_eq!(c["cut"][0]["claim"], "日本語 ok 😀");
}

#[test]
fn a_card_never_costs_the_summary_its_place() {
    // The model controls the card: maximum entries, maximum text, characters
    // that are costly under JSON escaping, all inside the block cap.
    let quotes = "\"".repeat(90);
    let wide = "😀".repeat(40);
    let body = json!({
        "verified": (0..MAX_ITEMS).map(|_| json!({"claim": quotes, "source": quotes})).collect::<Vec<_>>(),
        "cut": (0..MAX_ITEMS).map(|_| json!({"claim": wide, "reason": wide})).collect::<Vec<_>>(),
        "score": 0.1, "threshold": 0.9,
    })
    .to_string();
    assert!(body.len() <= MAX_BLOCK_BYTES, "{}", body.len());
    // Worst-case summary under JSON escaping (a quote is two bytes), with
    // worst-case envelope text fields (4-byte characters, 256 of them).
    let out = format!("{}\n```verification\n{body}\n```\n", "\"".repeat(5000));
    let long = "😀".repeat(300);
    let r = CronRun {
        job_id: &long,
        job_name: Some(&long),
        fire_id: &long,
        session_id: Some(&long),
        ..run(&out)
    };
    let b = cron_run_finished("g", 1, &r, &keep).unwrap();
    assert!(
        b.body.len() <= tole_cli::webhook_out::event::MAX_BODY,
        "{}",
        b.body.len()
    );
    let v: Value = serde_json::from_slice(&b.body).unwrap();
    assert_eq!(
        v["data"]["summary"].as_str().unwrap().len(),
        4096,
        "the summary survives"
    );
    let c = &v["data"]["verification"];
    assert!(c.to_string().len() <= MAX_CARD_BYTES);
    assert_eq!(c["truncated"], true);
    assert_eq!(c["score"], 0.1);
}

fn run(output: &str) -> CronRun<'_> {
    CronRun {
        job_id: "daily",
        job_name: Some("Daily"),
        fire_id: "daily@1795000000/42.7",
        status: RunStatus::Ok,
        scheduled_for: 1_795_000_000,
        finished_at: 1_795_000_030,
        output,
        session_id: Some("s-1"),
    }
}

#[test]
fn the_event_carries_the_card_beside_the_summary() {
    let out = fenced(GOOD);
    let b = cron_run_finished("gateway", 1_795_000_031, &run(&out), &keep).unwrap();
    let v: Value = serde_json::from_slice(&b.body).unwrap();
    assert_eq!(v["data"]["summary"], out.as_str(), "the text is unchanged");
    assert_eq!(v["data"]["verification"]["score"], 0.82);
    assert_eq!(v["data"]["verification"]["cut"][0]["reason"], "no source");
    let want = format!(
        r#"{{"at":1795000031,"data":{{"finished_at":1795000030,"fire_id":"daily@1795000000/42.7","job":"daily","job_name":"Daily","scheduled_for":1795000000,"session_id":"s-1","status":"ok","summary":{},"truncated":false,"verification":{{"cut":[{{"claim":"C","reason":"no source"}}],"score":0.82,"threshold":0.8,"verified":[{{"claim":"A is B","source":"https://x.test/a"}}]}}}},"destination":"gateway","id":"{}","type":"cron_run_finished","v":1}}"#,
        serde_json::to_string(&out).unwrap(),
        b.id,
    );
    assert_eq!(String::from_utf8(b.body).unwrap(), want);
}

#[test]
fn an_event_without_a_card_is_byte_for_byte_what_it_was() {
    // The golden body of a run without a card: no `verification` key at all.
    let b = cron_run_finished("g", 1_795_000_031, &run("all good"), &keep).unwrap();
    let want = format!(
        r#"{{"at":1795000031,"data":{{"finished_at":1795000030,"fire_id":"daily@1795000000/42.7","job":"daily","job_name":"Daily","scheduled_for":1795000000,"session_id":"s-1","status":"ok","summary":"all good","truncated":false}},"destination":"g","id":"{}","type":"cron_run_finished","v":1}}"#,
        b.id
    );
    assert_eq!(String::from_utf8(b.body).unwrap(), want);
    // An invalid block is the same: the text goes out, no card.
    let bad = "```verification\nnot json\n```";
    let b = cron_run_finished("g", 1_795_000_031, &run(bad), &keep).unwrap();
    let v: Value = serde_json::from_slice(&b.body).unwrap();
    assert!(v["data"].get("verification").is_none());
    assert_eq!(v["data"]["summary"], bad);
}

#[test]
fn a_card_and_a_full_summary_still_fit_the_envelope() {
    let pad = "€".repeat(4000);
    let out = format!("{pad}\n{}", fenced(GOOD));
    let b = cron_run_finished("g", 1, &run(&out), &keep).unwrap();
    assert!(b.body.len() <= tole_cli::webhook_out::event::MAX_BODY);
    // The card lives past the summary cut in the text, but rides in its own field.
    let v: Value = serde_json::from_slice(&b.body).unwrap();
    assert_eq!(v["data"]["verification"]["threshold"], 0.8);
}

/// #1520: text with nothing visible is a placeholder, and the card stays.
#[test]
fn a_claim_or_summary_of_control_characters_is_a_placeholder() {
    for raw in ["\u{7}\u{1b}", "\n\t", " \u{200B}\u{202E} ", "\u{E0041}"] {
        let body = json!({"verified": [{"claim": raw, "source": raw}, {"claim": "seen"}],
            "cut": [{"claim": raw}], "score": 1})
        .to_string();
        let want = json!({"verified": [{"claim": NO_VISIBLE_TEXT}, {"claim": "seen"}],
            "cut": [{"claim": NO_VISIBLE_TEXT}], "score": 1.0});
        assert_eq!(card(&fenced(&body)).unwrap(), want, "{raw:?}");
    }
    // An empty or blank claim is still no claim, so no card.
    for raw in ["", "  "] {
        assert!(card(&fenced(&json!({"cut": [{"claim": raw}]}).to_string())).is_none());
    }
    let summary = |out: &str| {
        let b = cron_run_finished("g", 1, &run(out), &keep).unwrap();
        let v: Value = serde_json::from_slice(&b.body).unwrap();
        v["data"]["summary"].as_str().unwrap().to_string()
    };
    assert_eq!(summary("\u{7}\u{1b}\n"), NO_VISIBLE_TEXT);
    // No output stays an empty summary; visible text is untouched.
    assert_eq!((summary("").as_str(), summary("\n").as_str()), ("", "\n"));
    assert_eq!(summary("a\u{7}"), "a\u{7}");
}
