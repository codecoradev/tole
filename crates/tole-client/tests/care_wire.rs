//! The care request and its reply on the wire: the body carries the one key the
//! route takes, an answer decodes without loss, a status from a server that has no care
//! decodes too, and the route is a POST of its own.

use serde_json::json;
use tole_client::{
    CareReply, CareRequest, Route, SessionStatus, CARE_ASK_FIRST, CARE_CONFIGURED, CARE_LOOK_ONLY,
};

#[test]
fn the_body_is_one_key_and_the_words_are_the_serve_s() {
    assert_eq!(
        serde_json::to_value(CareRequest::new(CARE_ASK_FIRST)).unwrap(),
        json!({"care": "ask_first"})
    );
    assert_eq!(
        [CARE_CONFIGURED, CARE_ASK_FIRST, CARE_LOOK_ONLY],
        ["configured", "ask_first", "look_only"]
    );
}

#[test]
fn a_reply_decodes_and_serializes_back_to_what_the_serve_sent() {
    let wire = json!({"id": "s-1", "care": "ask_first", "changed": true});
    let reply: CareReply = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!((reply.care.as_str(), reply.changed), ("ask_first", true));
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
}

#[test]
fn a_status_with_and_without_care_decodes_and_round_trips() {
    let base = json!({
        "id": "s-1", "entries": 2, "busy": false, "usage_report": null, "model": null,
        "effort": null, "contextWindow": null, "windowAssumed": false, "contextUsed": null,
        "name": null, "snapshotAt": null, "stale": false
    });
    let old: SessionStatus = serde_json::from_value(base.clone()).unwrap();
    assert_eq!(old.care, None);
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        base,
        "no key invented for an old serve"
    );
    let mut with = base;
    with["care"] = json!("look_only");
    let new: SessionStatus = serde_json::from_value(with.clone()).unwrap();
    assert_eq!(new.care.as_deref(), Some("look_only"));
    assert_eq!(serde_json::to_value(&new).unwrap(), with);
}

#[test]
fn the_route_is_a_post_with_the_session_id_in_its_path() {
    assert_eq!(Route::Care.method(), "POST");
    assert_eq!(Route::Care.template(), "/sessions/{id}/care");
    assert!(Route::ALL.contains(&Route::Care));
}
