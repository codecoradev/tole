use super::*;

#[test]
fn name_validation_rejects_injection_shapes() {
    assert!(validate_name("serde").is_ok());
    assert!(validate_name("@scope/pkg").is_ok());
    assert!(validate_name("left-pad").is_ok());
    assert!(validate_name("").is_err());
    assert!(validate_name("-x").is_err());
    assert!(validate_name("..").is_err());
    assert!(validate_name("a/../b").is_err());
    assert!(validate_name("has space").is_err());
    assert!(validate_name("a/b").is_err(), "slash only legal scoped");
    assert!(validate_name("@s").is_err(), "unscoped @ is invalid");
}

#[test]
fn url_encoding_is_segment_safe() {
    assert_eq!(url_encode("left-pad"), "left-pad");
    assert_eq!(url_encode("@scope/pkg"), "@scope/pkg");
    assert_eq!(url_encode("a~b"), "a%7Eb");
}

#[test]
fn edit_distance_flags_single_char() {
    assert_eq!(edit_distance_capped("react", "react"), 0);
    assert_eq!(edit_distance_capped("reaat", "react"), 1);
    assert!(edit_distance_capped("completely-different", "react") >= 2);
}

/// Issue #235: boundary cases the old row-min early exit left
/// untested. The behavior contract: distance values are EXACT up to
/// the cap — equal length never false-caps, ±1 length is computed,
/// >1 length is an immediate (provably sound) cap.
#[test]
fn edit_distance_boundary_cases() {
    // Multi-star / adversarial DP shapes: equal-length strings whose
    // every position differs. Values are EXACT up to the cap, 2 above.
    assert_eq!(edit_distance_capped("aaaa", "bbbb"), 2); // true 4, capped
    assert_eq!(edit_distance_capped("aaa", "aab"), 1);
    assert_eq!(edit_distance_capped("abc", "acb"), 2);
    assert_eq!(edit_distance_capped("kitten", "sitten"), 1);
    assert_eq!(edit_distance_capped("kitten", "sitting"), 2); // true 3, capped
                                                              // Length ±1 boundaries: insertion/deletion cases.
    assert_eq!(edit_distance_capped("abc", "ab"), 1);
    assert_eq!(edit_distance_capped("ab", "abc"), 1);
    assert_eq!(edit_distance_capped("abc", "x"), 2); // true 2 (capped)
                                                     // Length diff > 1: cap BEFORE the DP — but the RESULT must equal
                                                     // the true capped distance (regression guard for the old
                                                     // combined guard ordering).
    assert_eq!(edit_distance_capped("abc", "x"), 2);
    assert_eq!(edit_distance_capped("abcdefgh", "xy"), 2);
    // Unicode: distance is over chars, not bytes.
    assert_eq!(edit_distance_capped("héllo", "hallo"), 1);
}

/// Issue #235: the typosquat comparison uses the BARE name — a
/// scoped query `@scope/reaat` must flag the bare candidate `react`
/// (distance 1), which the old `trim_start_matches('@')` comparison
/// missed ("scope/reaat" vs "react" = far over the cap).
#[test]
fn comparable_name_bares_scoped_queries() {
    assert_eq!(comparable_name("@scope/react"), "react");
    assert_eq!(comparable_name("react"), "react");
    assert_eq!(comparable_name("@a/b/c"), "c");
}

#[test]
fn endpoints_reject_bad_ecosystem() {
    assert!(endpoints("pypi", "requests", None).is_err());
    let (a, _) = endpoints("crates", "serde", None).unwrap();
    assert!(a.starts_with("https://crates.io/api/v1/crates/serde"));
    let (a2, _) = endpoints(
        "npm",
        "serde",
        Some(("http://127.0.0.1:1/c", "http://127.0.0.1:1/n")),
    )
    .unwrap();
    assert!(a2.starts_with("http://127.0.0.1:1/n/serde"));
}

#[test]
fn spec_advertises_exactly_what_execute_reads() {
    let spec = VerifyPackageTool::new().spec().unwrap();
    let props = spec.get("properties").unwrap();
    for k in ["ecosystem", "name", "exact"] {
        assert!(props.get(k).is_some(), "spec missing {k}");
    }
    assert_eq!(props.as_object().unwrap().len(), 3, "spec overstates");
}

#[test]
fn execute_rejects_malformed_names_loudly() {
    let t = VerifyPackageTool::new();
    let err = t
        .execute(json!({"ecosystem": "crates", "name": "-flag"}))
        .unwrap_err();
    assert!(
        err.contains("-"),
        "must fail loudly, not 'not found': {err}"
    );
}

#[test]
fn risk_is_read_only() {
    assert_eq!(VerifyPackageTool::new().risk(), Risk::ReadOnly);
}
