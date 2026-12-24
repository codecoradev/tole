//! Unit tests of `serve/pct.rs`, included by `#[path]`.

use super::*;

fn ok(raw: &str) -> String {
    decode(raw).unwrap().into_owned()
}

#[test]
fn a_value_without_a_percent_is_returned_untouched() {
    for raw in [
        "",
        "srv-1_a.b~",
        "a+b",
        "a b",
        "a/b",
        "a\u{0}b",
        "wëekly",
        "..",
    ] {
        assert!(
            matches!(decode(raw), Ok(Cow::Borrowed(s)) if s == raw),
            "{raw:?}"
        );
    }
}

#[test]
fn a_valid_escape_decodes_in_either_case() {
    assert_eq!(ok("weekly%20report"), "weekly report");
    assert_eq!(ok("%73rv-1"), "srv-1");
    assert_eq!(ok("%7e%7E"), "~~");
    assert_eq!(ok("a%2Bb"), "a+b");
    // Multi-byte UTF-8, upper and lower case hex.
    assert_eq!(ok("%E2%9C%93%e2%9c%93"), "\u{2713}\u{2713}");
    assert_eq!(ok("%D0%BE%D1%82%D1%87%D0%B5%D1%82"), "отчет");
    // The characters that structure a target are data once decoded.
    assert_eq!(ok("a%3Fb%26c%3Dd%23e"), "a?b&c=d#e");
}

#[test]
fn a_plus_is_a_plus() {
    assert_eq!(ok("a+b%20c"), "a+b c");
    assert_eq!(ok("%2B"), "+");
    assert_eq!(ok("++"), "++");
}

#[test]
fn a_malformed_escape_is_refused() {
    for raw in [
        "%", "a%", "%2", "a%2", "%zz", "%2z", "%z2", "%%20", "%-1", "%2%20",
    ] {
        assert_eq!(decode(raw), Err(DecodeError::BadEscape), "{raw:?}");
    }
}

#[test]
fn invalid_utf8_is_refused_never_replaced() {
    for raw in [
        "%ff",
        "%C3",          // truncated two-byte sequence
        "%E2%9C",       // truncated three-byte sequence
        "%80",          // a lone continuation byte
        "%C0%AF",       // overlong `/`
        "%C0%80",       // overlong NUL
        "%E0%80%AF",    // overlong three-byte `/`
        "%F0%80%80%AF", // overlong four-byte `/`
        "%ED%A0%80",    // a UTF-16 surrogate
        "%F4%90%80%80", // above U+10FFFF
        "ok%FEok",
    ] {
        assert_eq!(decode(raw), Err(DecodeError::NotUtf8), "{raw:?}");
    }
}

#[test]
fn a_decoded_slash_nul_or_control_is_refused() {
    for raw in [
        "%2F",
        "%2f",
        "a%2Fb",
        "%2e%2e%2f",
        "..%2F..%2Fetc",
        "%00",
        "a%00b",
        "%0A",
        "%0d%0a",
        "%09",
        "%7F",
        "%C2%80", // a C1 control character
        "%C2%85",
    ] {
        assert_eq!(decode(raw), Err(DecodeError::Forbidden), "{raw:?}");
    }
    // The dots alone are an ordinary value; the route's own check refuses them.
    assert_eq!(ok("%2e%2e"), "..");
}

#[test]
fn it_decodes_once() {
    assert_eq!(ok("%252F"), "%2F");
    assert_eq!(ok("%2525"), "%25");
    assert_eq!(ok("%25"), "%");
    assert_eq!(ok("%2500"), "%00");
}

#[test]
fn a_huge_value_is_linear_and_bounded_by_its_input() {
    let raw = "%41".repeat(400_000);
    assert_eq!(ok(&raw).len(), 400_000);
    let bad = format!("{raw}%");
    assert_eq!(decode(&bad), Err(DecodeError::BadEscape));
    let plain = "a".repeat(1 << 20);
    assert!(matches!(decode(&plain), Ok(Cow::Borrowed(_))));
}

#[test]
fn the_encoder_of_the_client_round_trips() {
    // The client leaves `[A-Za-z0-9-_.~]` and writes every other byte as `%XX`.
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    };
    for s in ["weekly report", "ünï-çode ✓", "a+b&c=d?e#f", "100%"] {
        assert_eq!(
            decode(&enc(s)).map(Cow::into_owned),
            Ok(s.to_string()),
            "{s}"
        );
    }
    // Only the slash and the controls are refused, by design.
    assert_eq!(decode(&enc("a/b")), Err(DecodeError::Forbidden));
    assert_eq!(decode(&enc("a\nb")), Err(DecodeError::Forbidden));
}

#[test]
fn a_query_value_is_read_raw_then_decoded_alone() {
    assert_eq!(
        raw_param("job=a%26limit%3D5&limit=2", "job"),
        Some("a%26limit%3D5")
    );
    // The decoded `&` and `=` stay inside the value; `limit` is the real one.
    assert_eq!(
        param("job=a%26limit%3D5&limit=2", "job")
            .unwrap()
            .as_deref(),
        Some("a&limit=5")
    );
    assert_eq!(
        param("job=a&limit=2", "limit").unwrap().as_deref(),
        Some("2")
    );
    assert_eq!(param("limit=2", "job").unwrap(), None);
    assert_eq!(param("", "job").unwrap(), None);
    assert_eq!(param("job=%zz", "job").unwrap_err().0, 400);
    assert_eq!(param("session=%ff", "session").unwrap_err().0, 400);
    // A key that merely starts with the name is not the name.
    assert_eq!(param("jobs=x", "job").unwrap(), None);
}

#[test]
fn a_slash_nul_or_control_names_nothing_and_stays_raw() {
    for raw in ["%2e%2e%2f", "a%2Fb", "%00", "a%0Ab", "%7F", "%C2%85"] {
        assert_eq!(id(raw).unwrap(), raw, "{raw}");
    }
    assert_eq!(id("%20").unwrap(), " ");
    assert_eq!(
        param("job=a%2Fb&limit=1", "job").unwrap().as_deref(),
        Some("a%2Fb")
    );
}

#[test]
fn a_refusal_is_a_400_with_a_message() {
    let (status, body) = id("%zz").unwrap_err();
    assert_eq!(
        (
            status,
            body["error"].as_str().unwrap().contains("malformed")
        ),
        (400, true)
    );
}
