//! #1023: the typed `problem` of a prompt answer decodes, keeps a kind it does
//! not know, and serializes back to the JSON the server sent.

use serde_json::json;
use tole_client::{FailureKind, Problem, PromptReply};

#[test]
fn a_prompt_answer_with_a_problem_decodes_and_round_trips() {
    let wire = json!({"stopReason": "refusal", "problem": {
        "kind": "provider", "subject": null, "retryable": true, "detail": "slow down"}});
    let reply: PromptReply = serde_json::from_value(wire.clone()).unwrap();
    let want = Problem {
        kind: "provider".into(),
        subject: None,
        retryable: true,
        detail: Some("slow down".into()),
        failure_kind: None,
    };
    assert_eq!(reply.problem, Some(want));
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
}

#[test]
fn a_kind_added_later_still_decodes_and_an_old_server_has_no_problem() {
    let wire = json!({"stopReason": "refusal", "problem": {
        "kind": "rate_limited", "subject": "web_search", "retryable": true}});
    let reply: PromptReply = serde_json::from_value(wire.clone()).unwrap();
    let p = reply.problem.as_ref().expect("a problem");
    assert_eq!(
        (p.kind.as_str(), p.detail.as_deref()),
        ("rate_limited", None)
    );
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);

    let old: PromptReply = serde_json::from_value(json!({"stopReason": "end_turn"})).unwrap();
    assert_eq!(old.problem, None);
}

#[test]
fn the_failure_kind_of_a_provider_problem_decodes_and_round_trips() {
    for k in FailureKind::ALL {
        let wire = json!({"stopReason": "refusal", "problem": {
            "kind": "provider", "subject": null, "retryable": true,
            "detail": "http status: 429", "failure_kind": k.as_str()}});
        let reply: PromptReply = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(reply.problem.as_ref().unwrap().failure_kind, Some(k));
        assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
    }
}

#[test]
fn an_older_server_has_no_failure_kind() {
    let wire = json!({"stopReason": "refusal", "problem": {
        "kind": "provider", "subject": null, "retryable": true, "detail": "x"}});
    let reply: PromptReply = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(reply.problem.as_ref().unwrap().failure_kind, None);
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
}

#[test]
fn a_failure_kind_from_the_future_reads_as_unknown_and_never_fails_the_reply() {
    // A name this client does not know, and values of other types.
    for odd in [
        json!("rate_limited_by_region"),
        json!(""),
        json!(3),
        json!(null),
        json!(["x"]),
    ] {
        let wire = json!({"stopReason": "refusal", "problem": {
            "kind": "provider", "subject": null, "retryable": true, "failure_kind": odd}});
        let reply: PromptReply = serde_json::from_value(wire).expect("the reply still decodes");
        let p = reply.problem.expect("a problem");
        let want = if odd.is_null() {
            None
        } else {
            Some(FailureKind::Unknown)
        };
        assert_eq!(p.failure_kind, want, "{odd}");
        assert_eq!((p.kind.as_str(), p.retryable), ("provider", true));
    }
}

#[test]
fn the_committed_schema_names_every_failure_kind() {
    // The schema types the field as a string (a newer server may add a name); its
    // description is where a generated client learns the names of today.
    let text = include_str!("../schema/tole-client.schema.json");
    let doc: serde_json::Value = serde_json::from_str(text).unwrap();
    let field = &doc["$defs"]["Problem"]["properties"]["failure_kind"];
    let words = field["description"].as_str().expect("a description");
    for k in FailureKind::ALL {
        assert!(
            words.contains(&format!("`{}`", k.as_str())),
            "{k:?} missing: {words}"
        );
    }
}
