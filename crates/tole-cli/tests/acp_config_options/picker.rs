//! The model picker: advertisement, `session/set_config_option`, the durable override.

use crate::harness::{temp_cwd, AcpProcess};
use crate::mock::spawn_mock;
use serde_json::{json, Value};
use std::time::Duration;

/// The `effort` selector's currentValue from a session reply.
fn effort_current(reply: &Value) -> Value {
    reply["result"]["configOptions"]
        .as_array()
        .and_then(|opts| opts.iter().find(|o| o["id"] == "effort"))
        .map(|o| o["currentValue"].clone())
        .expect("effort entry advertised")
}

/// The model picker is advertised on session/new when TOLE_MODELS is set,
/// with the env default as currentValue.
#[test]
fn session_new_advertises_model_picker() {
    let mut acp = AcpProcess::spawn_with(&[
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a, model-b"),
    ]);
    acp.initialize(1);
    let cwd = temp_cwd("advertise");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let created = acp.wait_response(2, Duration::from_secs(20));
    let opts = created["result"]["configOptions"]
        .as_array()
        .expect("configOptions advertised");
    // Approval first (priority order), model picker second (issue #176),
    // effort selector third (#1479).
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[0]["id"], "approval");
    let model = &opts[1];
    assert_eq!(model["id"], "model");
    assert_eq!(model["category"], "model");
    assert_eq!(model["type"], "select");
    assert_eq!(model["currentValue"], "model-a");
    assert_eq!(model["options"].as_array().expect("options").len(), 2);
    let effort = &opts[2];
    assert_eq!(effort["id"], "effort");
    assert_eq!(effort["category"], "thought_level");
    assert_eq!(effort["type"], "select");
    assert_eq!(
        effort["currentValue"], "unset",
        "no register, no process effort"
    );
    assert_eq!(effort["options"].as_array().expect("options").len(), 5);
}

/// Without TOLE_MODELS only the approval selector is advertised — the
/// model picker stays hidden (the host renders no model dropdown,
/// exactly pre-#176 picker behavior).
#[test]
fn no_tole_models_advertises_no_model_picker() {
    let mut acp = AcpProcess::spawn_with(&[("TOLE_MODEL", "model-a")]);
    acp.initialize(1);
    let cwd = temp_cwd("noplcker");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let created = acp.wait_response(2, Duration::from_secs(20));
    let opts = created["result"]["configOptions"]
        .as_array()
        .expect("approval entry always advertised");
    assert_eq!(opts.len(), 2, "approval and effort, no model picker");
    assert_eq!(opts[0]["id"], "approval");
    assert_eq!(opts[1]["id"], "effort");
}

/// set_config_option switches the picker, validates values, and the
/// override survives a session/load in a FRESH process (durable
/// register write, not process memory).
#[test]
fn set_config_option_switches_validates_and_persists() {
    let mut acp = AcpProcess::spawn_with(&[
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a,model-b"),
    ]);
    acp.initialize(1);
    let cwd = temp_cwd("switch");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let session_id = acp.wait_response(2, Duration::from_secs(20))["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();

    // Switch to model-b: the response carries the FULL config state.
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "model", "value": "model-b"}
    }));
    let switched = acp.wait_response(3, Duration::from_secs(20));
    assert_eq!(
        switched["result"]["configOptions"][1]["currentValue"], "model-b",
        "response must carry the complete config state: {switched}"
    );

    // Invalid value / unknown configId / unknown session: JSON-RPC errors.
    for (id, params, why) in [
        (
            10u64,
            json!({"sessionId": session_id, "configId": "model", "value": "model-z"}),
            "unknown model value",
        ),
        (
            11,
            json!({"sessionId": session_id, "configId": "vibe", "value": "model-b"}),
            "unknown configId",
        ),
        (
            12,
            json!({"sessionId": "acp-does-not-exist", "configId": "model", "value": "model-b"}),
            "unknown session",
        ),
    ] {
        acp.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
            "params": params
        }));
        let err = acp.wait_response(id, Duration::from_secs(20));
        assert!(err.get("error").is_some(), "{why} must error: {err}");
    }

    // Fresh process, session/load: the override is still model-b. The first
    // process must be gone: it holds the session's writer lock.
    drop(acp);
    let mut acp2 = AcpProcess::spawn_with(&[
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a,model-b"),
    ]);
    acp2.initialize(1);
    acp2.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/load",
        "params": {"cwd": cwd.to_string_lossy(), "sessionId": session_id}
    }));
    let loaded = acp2.wait_response(2, Duration::from_secs(20));
    assert_eq!(loaded["result"]["sessionId"], session_id);
    assert_eq!(
        loaded["result"]["configOptions"][1]["currentValue"], "model-b",
        "durable override must survive a fresh process: {loaded}"
    );
}

/// The switched model actually reaches the provider request body —
/// per-session (a second session without an override still uses the env
/// default), applied from the durable register on every turn.
#[test]
fn prompt_uses_switched_model_per_session() {
    let (base_url, seen, _models_hits, _efforts) = spawn_mock();
    let mut acp = AcpProcess::spawn_with(&[
        ("TOLE_BASE_URL", base_url.as_str()),
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a,model-b"),
        ("TOLE_API_KEY", "sk-test"),
    ]);
    acp.initialize(1);
    let cwd = temp_cwd("prompt");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let session_id = acp.wait_response(2, Duration::from_secs(20))["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "model", "value": "model-b"}
    }));
    let switched = acp.wait_response(3, Duration::from_secs(20));
    assert_eq!(
        switched["result"]["configOptions"][1]["currentValue"],
        "model-b"
    );

    acp.send(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "session/prompt",
        "params": {"sessionId": session_id, "prompt": [{"type": "text", "text": "hi"}]}
    }));
    let done = acp.wait_response(4, Duration::from_secs(30));
    assert_eq!(done["result"]["stopReason"], "end_turn", "{done}");
    {
        let seen = seen.lock().unwrap();
        assert!(
            seen.iter().all(|m| m == "model-b"),
            "every provider request must carry the override: {seen:?}"
        );
    }

    // A SECOND session with no override keeps the env default — the
    // override is per-session, not process-global.
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 5, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let session2 = acp.wait_response(5, Duration::from_secs(20))["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 6, "method": "session/prompt",
        "params": {"sessionId": session2, "prompt": [{"type": "text", "text": "hi"}]}
    }));
    let done2 = acp.wait_response(6, Duration::from_secs(30));
    assert_eq!(done2["result"]["stopReason"], "end_turn", "{done2}");
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.last().expect("second prompt"), "model-a");
    }
}

/// Regression (cora MAJOR, PR 2): flipping the approval selector must
/// reply with the session's CURRENT model — the durable override, not
/// the first advertised entry.
#[test]
fn approval_flip_reply_keeps_current_model() {
    let mut acp = AcpProcess::spawn_with(&[
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a,model-b"),
    ]);
    acp.initialize(1);
    let cwd = temp_cwd("flipreply");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let session_id = acp.wait_response(2, Duration::from_secs(20))["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();

    acp.send(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "model", "value": "model-b"}
    }));
    let _ = acp.wait_response(3, Duration::from_secs(20));

    acp.send(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "approval", "value": "auto"}
    }));
    let reply = acp.wait_response(4, Duration::from_secs(20));
    let opts = reply["result"]["configOptions"].as_array().unwrap();
    let model = opts
        .iter()
        .find(|o| o["id"] == "model")
        .expect("model entry");
    assert_eq!(
        model["currentValue"], "model-b",
        "approval flip must not render a stale model: {reply}"
    );
    let approval = opts.iter().find(|o| o["id"] == "approval").unwrap();
    assert_eq!(approval["currentValue"], "auto");
}

/// The effort selector (#1479): switching persists as a durable register
/// write (fresh process, session/load), invalid values are refused, and
/// `unset` clears the override. The model entry is untouched throughout.
#[test]
fn set_config_option_effort_persists_and_clears() {
    let env = [
        ("TOLE_MODEL", "model-a"),
        ("TOLE_MODELS", "model-a,model-b"),
    ];
    let mut acp = AcpProcess::spawn_with(&env);
    acp.initialize(1);
    let cwd = temp_cwd("effort");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let created = acp.wait_response(2, Duration::from_secs(20));
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_string();
    assert_eq!(effort_current(&created), json!("unset"));

    // Switch to high: the response carries the FULL config state, with the
    // model entry unchanged.
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "effort", "value": "high"}
    }));
    let switched = acp.wait_response(3, Duration::from_secs(20));
    assert_eq!(effort_current(&switched), json!("high"), "{switched}");
    assert_eq!(
        switched["result"]["configOptions"][1]["currentValue"], "model-a",
        "the effort flip must not disturb the model entry: {switched}"
    );

    // Invalid values are refused like unknown model values.
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "effort", "value": "ultra"}
    }));
    let err = acp.wait_response(4, Duration::from_secs(20));
    assert!(
        err.get("error").is_some(),
        "unknown effort value must error: {err}"
    );

    // Fresh process, session/load: the override is still high (the same
    // durable `fact/reasoning_effort` register the TUI /thinking writes).
    drop(acp);
    let mut acp2 = AcpProcess::spawn_with(&env);
    acp2.initialize(1);
    acp2.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/load",
        "params": {"cwd": cwd.to_string_lossy(), "sessionId": session_id}
    }));
    let loaded = acp2.wait_response(2, Duration::from_secs(20));
    assert_eq!(loaded["result"]["sessionId"], session_id);
    assert_eq!(
        effort_current(&loaded),
        json!("high"),
        "durable override must survive a fresh process: {loaded}"
    );

    // `unset` clears the override: the session goes back to the process
    // default (nothing installed here -> the provider default).
    acp2.send(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "effort", "value": "unset"}
    }));
    assert_eq!(
        effort_current(&acp2.wait_response(3, Duration::from_secs(20))),
        json!("unset")
    );
}

/// The selector changes what the provider RECEIVES (#1479): the process
/// default (`TOLE_REASONING_EFFORT`) is rendered and sent, the session's
/// register beats it, and a cleared register falls back to the process
/// effort — which, with none installed, sends NOTHING (`unset` means "not
/// sent"). The override is per-session.
#[test]
fn prompt_sends_selected_effort_and_unset_falls_back_to_process_default() {
    let (base_url, seen, _models_hits, efforts) = spawn_mock();
    let mut acp = AcpProcess::spawn_with(&[
        ("TOLE_BASE_URL", base_url.as_str()),
        ("TOLE_MODEL", "model-a"),
        ("TOLE_REASONING_EFFORT", "low"),
        ("TOLE_API_KEY", "sk-test"),
    ]);
    acp.initialize(1);
    let cwd = temp_cwd("effortwire");
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd.to_string_lossy()}
    }));
    let created = acp.wait_response(2, Duration::from_secs(20));
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_string();
    assert_eq!(
        effort_current(&created),
        json!("low"),
        "the selector must render the process default: {created}"
    );

    let prompt = |acp: &mut AcpProcess, id: u64, sid: &str| {
        acp.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "session/prompt",
            "params": {"sessionId": sid, "prompt": [{"type": "text", "text": "hi"}]}
        }));
        let done = acp.wait_response(id, Duration::from_secs(30));
        assert_eq!(done["result"]["stopReason"], "end_turn", "{done}");
    };

    // The process default goes on the wire.
    prompt(&mut acp, 3, &session_id);
    assert_eq!(efforts.lock().unwrap().last(), Some(&Some("low".into())));
    assert_eq!(seen.lock().unwrap().last(), Some(&"model-a".to_string()));

    // The session register beats the process default.
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "effort", "value": "high"}
    }));
    let _ = acp.wait_response(4, Duration::from_secs(20));
    prompt(&mut acp, 5, &session_id);
    assert_eq!(
        efforts.lock().unwrap().last(),
        Some(&Some("high".into())),
        "the session register must beat the process default"
    );

    // `unset` clears the register: the session falls back to the process
    // effort (the same precedence the TUI /thinking writes go through).
    acp.send(&json!({
        "jsonrpc": "2.0", "id": 6, "method": "session/set_config_option",
        "params": {"sessionId": session_id, "configId": "effort", "value": "unset"}
    }));
    let cleared = acp.wait_response(6, Duration::from_secs(20));
    assert_eq!(effort_current(&cleared), json!("unset"), "{cleared}");
    prompt(&mut acp, 7, &session_id);
    assert_eq!(
        efforts.lock().unwrap().last(),
        Some(&Some("low".into())),
        "a cleared register falls back to the process effort"
    );

    // With NO process effort installed, the cleared session sends NOTHING:
    // `unset` means "not sent". A fresh process (no TOLE_REASONING_EFFORT)
    // loads the same durable session and prompts.
    drop(acp);
    let mut plain = AcpProcess::spawn_with(&[
        ("TOLE_BASE_URL", base_url.as_str()),
        ("TOLE_MODEL", "model-a"),
        ("TOLE_API_KEY", "sk-test"),
    ]);
    plain.initialize(1);
    plain.send(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/load",
        "params": {"cwd": cwd.to_string_lossy(), "sessionId": session_id}
    }));
    let loaded = plain.wait_response(2, Duration::from_secs(20));
    assert_eq!(
        effort_current(&loaded),
        json!("unset"),
        "the cleared override must render `unset` without a process default: {loaded}"
    );
    prompt(&mut plain, 3, &session_id);
    assert_eq!(
        efforts.lock().unwrap().last(),
        Some(&None),
        "`unset` with no process effort must send no reasoning_effort at all"
    );
}
