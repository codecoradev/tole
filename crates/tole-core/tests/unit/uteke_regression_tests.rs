use super::*;

#[test]
fn recall_rejects_flag_like_room() {
    // Regression: room values must never reach argv as flags.
    let t = UtekeRecallTool::new();
    let err = t
        .execute(json!({"query": "x", "room": "--json"}))
        .unwrap_err();
    assert!(err.contains("not starting with a hyphen"), "{err}");
}

#[test]
fn recall_room_grammar_boundary() {
    let t = UtekeRecallTool::new();
    for bad in [
        "-x",
        "--json",
        "foo:bar:baz",
        "Project:x",
        "project:X",
        ":x",
        "x:",
        "-a:b",
        "a b:c",
    ] {
        let err = t.execute(json!({"query": "q", "room": bad})).unwrap_err();
        assert!(err.contains("category:title form"), "{bad}: {err}");
    }
    let long = format!("a:{}", "b".repeat(63));
    let err = t.execute(json!({"query": "q", "room": long})).unwrap_err();
    assert!(err.contains("category:title form"), "{err}");
}

#[test]
fn room_validator_grammar() {
    for ok in [
        "ops",
        "repo-foo_bar",
        "Profile-Foo",
        "agent-a-1f-2-0",
        "_x",
        "project:qa-check",
        "research:docker",
        "team:weekly.standup",
        "a:0",
        "x-1:y_z",
    ] {
        assert!(validate_room_id(ok).is_ok(), "{ok}");
    }
    let at_limit = format!("a:{}", "b".repeat(62));
    assert_eq!(at_limit.len(), 64);
    assert!(validate_room_id(&at_limit).is_ok());
    assert!(validate_room_id(&format!("{at_limit}b")).is_err());
    for bad in [
        "",
        "-x",
        "--json",
        "-a:b",
        "foo:bar:baz",
        ":x",
        "x:",
        ":",
        "Project:x",
        "project:X",
        "1a:b",
        "a:-b",
        "a:.b",
        "a_b:c",
        "a b",
        "a:b c",
        "a:b\n",
        "project:utéke",
    ] {
        assert!(validate_room_id(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn colon_room_is_never_an_argv_flag() {
    // Every accepted colon id starts with a lowercase letter, so it can
    // never parse as a flag; call sites pass it as a positional value
    // after `room recall` / `room add-document`.
    for id in ["project:qa-check", "a:b", "x-1:0"] {
        assert!(validate_room_id(id).is_ok());
        assert!(!id.starts_with('-'));
    }
    for id in ["-x", "--json:a", "-p:q", "-:x"] {
        assert!(validate_room_id(id).is_err(), "{id}");
    }
}

#[test]
fn recall_rejects_bad_room_charset() {
    let t = UtekeRecallTool::new();
    assert!(t
        .execute(json!({"query": "x", "room": "bad room"}))
        .is_err());
}

#[test]
fn recall_rejects_leading_dash_query() {
    // A leading-dash query would reach the uteke CLI as a flag, not
    // as search text (CodeCora scan 2026-09-18, MAJOR).
    let t = UtekeRecallTool::new();
    assert!(t.execute(json!({"query": "--store /elsewhere"})).is_err());
    assert!(t.execute(json!({"query": "-x"})).is_err());
    // Benign queries pass the guard; the rest of the pipeline may go
    // either way depending on whether the uteke binary is installed
    // and the store reachable — assert the FAILURE REASON, not
    // success/failure itself (this test must never touch the real
    // store non-deterministically).
    match t.execute(json!({"query": "state machine design"})) {
        Ok(_) => {}
        Err(err) => assert!(
            !err.contains("must not start with '-'"),
            "guard fired on benign query: {err}"
        ),
    }
}
