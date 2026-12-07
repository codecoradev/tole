//! Why a turn failed, from the serve's `problem` and from the durable error
//! entry, through the client's own decoders.

use super::{entry, entry_frame};
use crate::adapter::task::{
    entry_failure, latest_failure, one_failure, problem_failure, prompt_failure, EntryMapper,
};
use serde_json::{json, Value};
use tole_client::{Error, FailureKind as Wire, PromptReply, StreamItem};
use tole_desktop_model::strings::failure as words;
use tole_desktop_model::task::{Failure, FailureKind, MAX_TECHNICAL_CHARS};

fn reply(problem: Value) -> PromptReply {
    serde_json::from_value(json!({"stopReason": "refusal", "problem": problem})).unwrap()
}

fn provider(kind: Option<&str>, detail: Option<&str>) -> PromptReply {
    let mut p = json!({"kind": "provider", "subject": null, "retryable": true});
    if let Some(k) = kind {
        p["failure_kind"] = json!(k);
    }
    if let Some(d) = detail {
        p["detail"] = json!(d);
    }
    reply(p)
}

fn failed_entry(payload: Value) -> tole_client::Entry {
    entry(9, "e_9", Some("e_1"), "error", payload)
}

#[test]
fn every_kind_the_serve_can_send_maps_to_the_model_kind_of_the_same_name() {
    // The client's enum is tole-core's: every name it can write is covered.
    let want = [
        (Wire::Network, FailureKind::Network),
        (Wire::Timeout, FailureKind::Timeout),
        (Wire::AuthRefused, FailureKind::AuthRefused),
        (Wire::LimitReached, FailureKind::LimitReached),
        (Wire::ServerError, FailureKind::ServerError),
        (Wire::BadRequest, FailureKind::BadRequest),
        (Wire::Unknown, FailureKind::Unknown),
    ];
    assert_eq!(
        want.len(),
        Wire::ALL.len(),
        "a kind of the serve has no row here"
    );
    for (wire, model) in want {
        assert_eq!(wire.as_str(), model.wire_name(), "{wire:?}");
        let r = provider(Some(wire.as_str()), Some("x"));
        assert_eq!(
            problem_failure(r.problem.as_ref().unwrap()).unwrap().kind,
            model
        );
        let e = failed_entry(json!({"error": "provider failed", "detail": "x",
            "failure_kind": wire.as_str()}));
        assert_eq!(entry_failure(&e).unwrap().kind, model);
    }
}

#[test]
fn a_provider_problem_is_a_failure_with_the_words_of_its_kind() {
    let r = Ok(provider(
        Some("auth_refused"),
        Some("http status: 401 Unauthorized"),
    ));
    let f = prompt_failure(&r).expect("a failure");
    assert_eq!(f.kind, FailureKind::AuthRefused);
    assert_eq!(f.says(), words::AUTH_REFUSED_SAYS);
    assert_eq!(f.try_this(), words::AUTH_REFUSED_TRY);
    assert_eq!(f.technical, "http status: 401 Unauthorized");
}

#[test]
fn an_older_serve_or_log_without_a_kind_is_unknown() {
    let f = prompt_failure(&Ok(provider(None, Some("http status: 429")))).unwrap();
    assert_eq!(f.kind, FailureKind::Unknown);
    assert_eq!(f.says(), words::UNKNOWN_SAYS);
    let e = failed_entry(json!({"error": "provider failed", "detail": "http status: 429"}));
    assert_eq!(entry_failure(&e).unwrap().kind, FailureKind::Unknown);
}

#[test]
fn a_name_from_the_future_or_a_value_of_another_type_is_unknown_never_an_error() {
    for odd in [
        json!("rate_limited_by_region"),
        json!(""),
        json!(3),
        json!(["network"]),
    ] {
        let r = reply(
            json!({"kind": "provider", "subject": null, "retryable": true,
            "failure_kind": odd}),
        );
        assert_eq!(
            prompt_failure(&Ok(r)).unwrap().kind,
            FailureKind::Unknown,
            "{odd}"
        );
        let e = failed_entry(json!({"error": "provider failed", "detail": "x",
            "failure_kind": odd}));
        assert_eq!(
            entry_failure(&e).unwrap().kind,
            FailureKind::Unknown,
            "{odd}"
        );
    }
}

#[test]
fn the_service_text_never_picks_the_kind() {
    // The text claims a bad key and a rate limit; the serve said server_error.
    let text = "401 Unauthorized: invalid api key; rate limit exceeded";
    let r = Ok(provider(Some("server_error"), Some(text)));
    assert_eq!(prompt_failure(&r).unwrap().kind, FailureKind::ServerError);
    // And with no kind at all, the same text is still unknown.
    let r = Ok(provider(None, Some(text)));
    assert_eq!(prompt_failure(&r).unwrap().kind, FailureKind::Unknown);
    let e = failed_entry(json!({"error": "provider failed", "detail": text}));
    assert_eq!(entry_failure(&e).unwrap().kind, FailureKind::Unknown);
}

#[test]
fn only_a_provider_problem_is_a_failure() {
    for kind in [
        "loop",
        "stop_gate",
        "approval",
        "storage",
        "unknown_tool",
        "budget",
        "internal",
        "",
    ] {
        let r = reply(json!({"kind": kind, "subject": "t", "retryable": false,
            "failure_kind": "network", "detail": "x"}));
        assert_eq!(prompt_failure(&Ok(r)), None, "{kind}");
    }
    let no_problem: PromptReply =
        serde_json::from_value(json!({"stopReason": "end_turn"})).unwrap();
    assert_eq!(prompt_failure(&Ok(no_problem)), None);
    assert_eq!(
        prompt_failure(&Err(Error::Io(std::io::ErrorKind::TimedOut.into()))),
        None
    );
}

#[test]
fn only_a_provider_failed_entry_is_a_failure() {
    let other = [
        entry(
            1,
            "e_1",
            None,
            "message",
            json!({"role": "user", "text": "hi"}),
        ),
        failed_entry(json!({"ok": false, "error": "boom"})),
        failed_entry(
            json!({"error": "budget exhausted", "detail": "x", "failure_kind": "network"}),
        ),
        failed_entry(json!({"error": "provider transient failure, retrying", "detail": "x"})),
        entry(
            2,
            "e_2",
            None,
            "tool_result",
            json!({"error": "provider failed"}),
        ),
        failed_entry(json!({"error": 7, "detail": "x"})),
    ];
    for e in &other {
        assert_eq!(entry_failure(e), None, "{e:?}");
    }
}

#[test]
fn the_service_text_is_cleaned_and_bounded_for_the_technical_details() {
    let hostile = format!(
        "bad\u{1b}[31m key\u{202E}\u{200B}\n{}",
        "x".repeat(MAX_TECHNICAL_CHARS * 3)
    );
    let f = prompt_failure(&Ok(provider(Some("bad_request"), Some(&hostile)))).unwrap();
    assert!(
        f.technical.starts_with("bad [31m key\n"),
        "{:?}",
        f.technical
    );
    assert!(f.technical_cut && f.technical.chars().count() == MAX_TECHNICAL_CHARS);
    assert!(!f.technical.contains('\u{1b}') && !f.technical.contains('\u{202E}'));
    let e = failed_entry(json!({"error": "provider failed", "detail": hostile,
        "failure_kind": "bad_request"}));
    assert_eq!(entry_failure(&e).unwrap(), f);
    // The owner's words never carry the service's text.
    assert!(!f.says().contains("bad") && !f.try_this().contains("bad"));
    // A detail that is not text is no text.
    let e = failed_entry(json!({"error": "provider failed", "detail": {"a": 1}}));
    assert_eq!(
        entry_failure(&e).unwrap(),
        Failure::new(FailureKind::Unknown, None)
    );
}

#[test]
fn a_failed_turns_entry_on_the_live_stream_is_read_like_one_from_the_history() {
    let e = failed_entry(
        json!({"error": "provider failed", "detail": "timeout: global",
        "failure_kind": "timeout"}),
    );
    // Through the client's own frame decoder, as the stream delivers it.
    let StreamItem::Event(tole_client::Event::Entry(live)) = entry_frame(&e) else {
        panic!("an entry frame")
    };
    assert_eq!(entry_failure(&live), entry_failure(&e));
    assert_eq!(entry_failure(&live).unwrap().kind, FailureKind::Timeout);
    // The entry still maps to no task event: nothing in the turn state changes.
    assert!(EntryMapper::new().entry(&live).is_empty());
}

fn said(text: &str) -> tole_client::Entry {
    entry(
        1,
        "m",
        None,
        "message",
        json!({"role": "user", "text": text}),
    )
}

fn provider_failed(detail: &str, kind: &str) -> tole_client::Entry {
    failed_entry(json!({"error": "provider failed", "detail": detail, "failure_kind": kind}))
}

#[test]
fn only_the_latest_turns_failure_is_the_one_the_owner_sees() {
    // A history page: an old turn failed, then a turn finished.
    let history = vec![
        said("one"),
        provider_failed("old", "auth_refused"),
        said("two"),
        entry(
            3,
            "a",
            None,
            "message",
            json!({"role": "assistant", "text": "ok"}),
        ),
    ];
    assert!(latest_failure(&history).is_none(), "a later turn finished");
    // The old failure is not attached to a newer turn that has none yet.
    assert!(latest_failure(&history[..3]).is_none());
    // The newest turn failed: its own cause, not the older one's.
    let mut failed = history[..3].to_vec();
    failed.push(provider_failed("new", "server_error"));
    let f = latest_failure(&failed).expect("the newest turn failed");
    assert_eq!(f.kind, FailureKind::ServerError);
    // A newest error that is not a provider failure says nothing.
    let mut other = failed.clone();
    other.push(failed_entry(json!({"error": "cancelled"})));
    assert!(latest_failure(&other).is_none());
    assert!(latest_failure(&[]).is_none());
}

#[test]
fn the_answers_failure_wins_over_the_live_entrys_and_nothing_is_merged() {
    // The two readings disagree on purpose: the pick is whole, never a mix.
    let answer = problem_failure(
        provider(Some("auth_refused"), Some("from the answer"))
            .problem
            .as_ref()
            .unwrap(),
    );
    let live = entry_failure(&provider_failed("from the entry", "limit_reached"));
    let one = one_failure(answer, live.clone()).expect("one failure");
    assert_eq!(one.kind, FailureKind::AuthRefused);
    assert_eq!(one.technical, "from the answer");
    // Without an answer the entry's is the one, as it is.
    let one = one_failure(None, live).expect("the entry's");
    assert_eq!(one.kind, FailureKind::LimitReached);
    assert_eq!(one.technical, "from the entry");
    assert!(one_failure(None, None).is_none());
}
