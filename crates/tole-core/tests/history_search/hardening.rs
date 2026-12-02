//! What the tool must not hand back: a secret (whole, split by the excerpt
//! window, or guessed), the content of a verbatim read, raw control
//! characters, or another session's entries on a replayed call.

use super::*;
use tole_core::machine::{begin, ReplaySafety};
use tole_core::state::{Pc, StateTransition};
use tole_core::turn::resume_turn;

/// A secret the log learned after the entries were written, built from
/// pieces so no scanner flags a literal.
fn secret() -> String {
    ["s3cr3t-", "Value-", "0123456789ab"].concat()
}

/// A session whose entries are raw (written before `secret` was known), then
/// told the secret, as a long-lived ledger would be.
fn learned(tag: &str, texts: &[String]) -> (JsonlStorage, TestDir) {
    let (mut s, d) = storage(tag);
    for t in texts {
        msg(&mut s, "assistant", t);
    }
    s.set_secrets(SecretSet::default().with("DEPLOY_TOKEN", &secret()));
    (s, d)
}

fn mentions(out: &Value, piece: &str) -> bool {
    out.to_string().contains(piece)
}

/// The window is `EXCERPT_CHARS` wide, half before the match: a secret cut by
/// either edge must come back as its marker, never as a prefix or a tail.
#[test]
fn a_secret_split_by_the_excerpt_window_returns_no_piece_of_it() {
    let sec = secret();
    let half = EXCERPT_CHARS / 2;
    // The right edge cuts it: the match is at 0, so the window is the first
    // `EXCERPT_CHARS` characters, and the secret starts 5 of them before its end.
    let right = format!("zzmark {}{sec} tail", "r".repeat(EXCERPT_CHARS - 7 - 5));
    // The left edge cuts it: it ends 5 characters after the window starts.
    let left = format!("{sec}{}zzmark end", "l".repeat(half - 5 - 1));
    let (s, _d) = learned("window", &[right, left]);
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "zzmark" }));
    assert_eq!(hits(&out).len(), 2, "{out}");
    for piece in [&sec[..5], &sec[sec.len() - 5..], &sec[..]] {
        assert!(!mentions(&out, piece), "{piece}: {out}");
    }
    // The edges cut the marker (a piece of `«DEPLOY_TOKEN»`), never the secret.
    assert!(mentions(&out, "«DEPL") && mentions(&out, "TOKEN»"), "{out}");
}

/// The result byte cap cuts between hits, never inside one, so a hit that is
/// kept holds a whole marker; many hits near the cap hold no secret piece.
#[test]
fn a_secret_cannot_leak_through_the_result_byte_cap() {
    let sec = secret();
    let texts: Vec<String> = (0..MAX_LIMIT)
        .map(|i| format!("{i} zzmark {sec} {}", "p".repeat(900)))
        .collect();
    let (s, _d) = learned("cap", &texts);
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "zzmark", "limit": MAX_LIMIT }));
    assert_eq!(out["truncated"], json!(true), "{}", hits(&out).len());
    assert!(!mentions(&out, &sec[..5]) && !mentions(&out, &sec[sec.len() - 5..]));
    assert!(Value::Array(hits(&out).clone()).to_string().len() <= MAX_RESULT_BYTES);
}

/// A hit must not confirm a guess: the query is matched on the redacted text
/// only, so the value, a prefix, a middle piece and a longer text that holds
/// it all find nothing, while the marker is findable.
#[test]
fn a_query_for_a_secret_finds_nothing() {
    let sec = secret();
    let (s, _d) = learned("oracle", &[format!("deploy token={sec} done")]);
    let reg = registry(&s, "unused");
    for q in [
        sec.clone(),
        sec[..12].to_string(),
        sec[3..15].to_string(),
        format!("token={sec}"),
    ] {
        let out = search(&reg, json!({ "query": q }));
        assert!(hits(&out).is_empty(), "{q}: {out}");
    }
    let out = search(&reg, json!({ "query": "deploy token=" }));
    assert_eq!(hits(&out).len(), 1);
    assert!(!mentions(&out, &sec[..5]), "{out}");
    let out = search(&reg, json!({ "query": "«DEPLOY_TOKEN»" }));
    assert_eq!(hits(&out).len(), 1, "{out}");
}

/// A verbatim read (`read_file_raw`, approved for one call) is not searched:
/// neither its result nor its error comes back, its call (the path) does.
#[test]
fn a_verbatim_read_is_never_replayed() {
    let (mut s, _dir) = storage("raw");
    let (intent, _) = settled(
        &mut s,
        "read_file_raw",
        json!({ "path": "deploy.pem" }),
        json!({ "path": "deploy.pem", "content": "RAW-KEY-MATERIAL" }),
    );
    let failed = commit(
        &mut s,
        NewEntry::root(
            EntryType::new(EntryType::INTENT),
            json!({ "tool": "read_file_raw", "input": { "path": "gone.pem" } }),
        ),
    );
    commit(
        &mut s,
        NewEntry::with_parent(
            &failed.id,
            EntryType::new(EntryType::ERROR),
            json!({ "ok": false, "error": "RAW-ERROR-TEXT: no such file" }),
        ),
    );
    // The same content under an ordinary tool is a hit: only the raw read is withheld.
    settled(
        &mut s,
        "detail",
        json!({}),
        json!({ "stdout": "RAW-KEY-MATERIAL" }),
    );
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "RAW-KEY-MATERIAL" }));
    assert_eq!(hits(&out).len(), 1, "{out}");
    assert_eq!(hits(&out)[0]["tool"], "detail");
    assert!(hits(&search(&reg, json!({ "query": "RAW-ERROR-TEXT" }))).is_empty());
    let out = search(&reg, json!({ "query": "deploy.pem" }));
    assert_eq!(ids(&out), [intent.id.as_str()], "{out}");
}

/// An excerpt is one safe line: controls, bidi marks, the line separator and
/// the zero-width space show as visible escapes.
#[test]
fn an_excerpt_is_one_safe_line() {
    let (mut s, _dir) = storage("safe");
    msg(
        &mut s,
        "assistant",
        "a needle \u{1b}[2K \u{202e}rtl \u{2066}iso\u{2069} sep\u{2028}x zw\u{200b}y\nnext",
    );
    let reg = registry(&s, "unused");
    let out = search(&reg, json!({ "query": "needle" }));
    let excerpt = hits(&out)[0]["excerpt"].as_str().unwrap();
    assert!(!excerpt.chars().any(|c| c.is_control()), "{excerpt:?}");
    for want in [
        "\\u{1b}",
        "\\u{202e}",
        "\\u{2066}",
        "\\u{2069}",
        "\\u{2028}",
        "\\u{200b}",
        "\\u{a}",
    ] {
        assert!(excerpt.contains(want), "{want}: {excerpt:?}");
    }
}

/// A call interrupted by a crash is replayed by `resume_turn` BEFORE the turn
/// loop runs. On a registry reused for another session (the TUI keeps it)
/// the replay must read the session being resumed, not the previous one.
#[test]
fn a_replayed_call_on_a_reused_registry_reads_its_own_session() {
    let (mut a, _da) = storage("a");
    msg(&mut a, "assistant", "a: shared-token");
    let reg = registry(&a, "unused"); // seeded with session a
    let (mut b, _db) = storage("b");
    msg(&mut b, "assistant", "b: shared-token");
    let seq = b.state().seq;
    b.commit(
        Commit::new()
            .entry(NewEntry::root(
                EntryType::new(EntryType::MESSAGE),
                json!({ "role": "user", "text": "find it" }),
            ))
            .transition(StateTransition::from(seq, Pc::Planning)),
    )
    .unwrap();
    let seq = b.state().seq;
    b.commit(Commit::new().transition(StateTransition::from(seq, Pc::ToolCall)))
        .unwrap();
    begin(
        &mut b,
        NAME,
        json!({ "query": "shared-token" }),
        ReplaySafety::Idempotent,
        None,
    )
    .unwrap();

    resume_turn(&mut b, &mut Recorder::new(vec![final_text("done")]), &reg).unwrap();
    let found = results(b.entries(), NAME);
    assert_eq!(found.len(), 1);
    assert_eq!(hits(found[0]).len(), 1, "{}", found[0]);
    let text = found[0].to_string();
    assert!(text.contains("b: shared-token"), "{text}");
    assert!(!text.contains("a: shared-token"), "{text}");
}

/// An old entry as the ledger held it before redaction existed: not committed
/// (a commit redacts), handed to the tool as it is.
fn raw_entry(seq: u64, kind: &str, parent: Option<&str>, payload: Value) -> Entry {
    Entry {
        seq,
        id: format!("raw_{seq}"),
        parent_id: parent.map(str::to_string),
        kind: EntryType::from_string(kind),
        timestamp: 0,
        payload,
    }
}

/// A value hidden only by its FIELD NAME (`password`, `api_key`, #597) is
/// hidden from the provider by `redact_value`, so the search must not match or
/// show it either: no hit for the value, a prefix, or the assignment form.
#[test]
fn a_value_hidden_only_by_its_field_name_is_not_found() {
    let (s, _dir) = storage("fields");
    let pass = ["Hunter", "-Pass-", "Word1234"].concat();
    let key = ["Zq9x", "-ApiKey-", "Mm77aa55"].concat();
    let intent = raw_entry(
        1,
        "intent",
        None,
        json!({ "tool": "detail", "input": { "password": pass, "visible": "visible-note" } }),
    );
    let result = raw_entry(
        2,
        "tool_result",
        Some("raw_1"),
        json!({ "ok": true, "output": { "api_key": key, "visible": "visible-note" } }),
    );
    let reg = registry(&s, "unused");
    reg.sync_history("fields", &[intent, result], &SecretSet::default());
    for q in [
        pass.clone(),
        pass[..6].to_string(),
        format!("password={pass}"),
        key.clone(),
        key[..6].to_string(),
        format!("api_key={key}"),
    ] {
        let out = search(&reg, json!({ "query": q }));
        assert!(hits(&out).is_empty(), "{q}: {out}");
    }
    // Control: the neighbouring field is a hit and its excerpt holds neither value.
    let out = search(&reg, json!({ "query": "visible-note" }));
    assert_eq!(hits(&out).len(), 2, "{out}");
    for piece in [&pass[..6], &key[..6]] {
        assert!(!mentions(&out, piece), "{piece}: {out}");
    }
}
