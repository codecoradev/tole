//! The settle record's optional fields.

use super::super::{Event, Line};

#[test]
fn the_charge_note_is_an_optional_field_old_ledgers_and_readers_agree_on() {
    let old = r#"{"seq":4,"t":1,"event":"settle","call":"c3","tokens":5}"#;
    let line: Line = serde_json::from_str(old).unwrap();
    assert!(matches!(line.event, Event::Settle { charged: None, .. }));
    let ev = |charged: Option<&str>| Event::Settle {
        call: "c3".into(),
        tokens: 5,
        charged: charged.map(str::to_string),
        unsent: false,
    };
    let plain = serde_json::to_string(&ev(None)).unwrap();
    assert!(!plain.contains("charged"), "{plain}");
    let noted = serde_json::to_string(&ev(Some("timeout"))).unwrap();
    assert!(noted.contains(r#""charged":"timeout""#), "{noted}");
}
