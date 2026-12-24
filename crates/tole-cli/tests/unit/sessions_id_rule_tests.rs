/// Issue #295: the CLI (`--resume`/`status`) and serve/ACP must agree
/// on every id, including uppercase and `_`.
#[test]
fn cli_and_serve_acp_session_id_rules_agree() {
    let long = "a".repeat(65);
    let cases = [
        ("s-abc123", true),
        ("Session_ID-1", true),
        ("UPPER", true),
        ("under_score", true),
        ("", false),
        ("..", false),
        ("../evil", false),
        ("a/b", false),
        ("a\\b", false),
        (long.as_str(), false),
    ];
    for (id, ok) in cases {
        assert_eq!(super::valid_session_id(id), ok, "valid_session_id({id:?})");
        assert_eq!(
            tole_cli::session_host::validate_session_id(id).is_some(),
            ok,
            "validate_session_id({id:?})"
        );
    }
}
