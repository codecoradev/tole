//! The shapes a second review found, each pinned: what must be hidden and the
//! plain text that must stay readable. The check is a heuristic; its accepted
//! limits are in the docs of [`looks_secret`].

use super::*;

fn hidden(texts: &[&str]) {
    for t in texts {
        assert!(looks_secret(t), "should be hidden: {t}");
        assert_eq!(Shown::of(t, 200), Shown::Secret, "{t}");
    }
}

fn shown(texts: &[&str]) {
    for t in texts {
        assert!(!looks_secret(t), "should be shown: {t}");
        assert_eq!(Shown::of(t, 200), Shown::Text((*t).to_owned()), "{t}");
    }
}

#[test]
fn a_compound_name_with_a_colon_and_no_space_is_hidden() {
    hidden(&[
        "client_secret:abc123",
        "x-api-key:abc123",
        "X-Auth-Token:abc123",
        "db_password:hunter2",
        "secret_key:abc123",
        "openai_api_key:abc123",
        "apiKey:abc123",
        "ClientSecret:abc123",
        "clientsecret:abc123",
        "dbpassword:hunter2",
        "openaiapikey:abc123",
        "xauthtoken:abc123",
        "access.key:abc123",
        "token:abc123",
        "password:hunter2",
    ]);
    // The same names with a space or an equals sign were already hidden.
    hidden(&[
        "client_secret: abc123",
        "x-api-key = abc123",
        "db_password=hunter2",
    ]);
}

#[test]
fn an_allow_pattern_with_a_service_name_is_shown_but_a_credential_word_is_not() {
    shown(&[
        "mcp:oauth:*",
        "mcp:keycloak:read",
        "mcp:authzed:*",
        "mcp:github:*",
    ]);
    // Decision: a bare credential word before a colon is hidden even in an
    // allow pattern. Hiding it costs a review line; drawing a key costs more.
    hidden(&["mcp:token:*", "mcp:credentials:*", "mcp:secrets:read"]);
}

#[test]
fn escaped_json_is_read_like_json() {
    hidden(&[
        r#"\"password\": \"hunter2\""#,
        r#"{\"api_key\":\"abc\"}"#,
        r#"{\"client_secret\" : \"abc\"}"#,
        r#"cannot parse {"password": "hunter2"} here"#,
        r#"body was {\"token\":\"abc\"}"#,
    ]);
    shown(&[r#"{\"name\":\"reviewer\"}"#, r#"\"mode\": \"fast\""#]);
}

#[test]
fn paths_urls_and_identifiers_are_not_base64_keys() {
    shown(&[
        "write_file:/Users/Alice/Documents/Projects2026/tole/src/**",
        "read_file:/home/Alice/work2/tole/crates/tole-core/src/lib.rs",
        "/Users/Alice/.config/tole/profiles/reviewer-v2.toml",
        "Quarterly-Planning-Notes-Alice-2026-final-version.md",
        "https://docs.example.com/Guides/v2/getting-started",
        "reviewed at commit 3b199a6a2c7d1f0e9a8b7c6d5e4f3a2b1c0d9e8f by Alice",
        "https://github.com/org/repo/commit/3b199a6a2c7d1f0e9a8b7c6d5e4f3a2b1c0d9e8f",
        "/repo/.git/objects/3b/199a6a2c7d1f0e9a8b7c6d5e4f3a2b1c0d9e8f",
    ]);
}

#[test]
fn a_lone_hex_value_and_a_long_base64_run_stay_hidden() {
    // Decision: a value that is nothing but 32 or more hex digits is hidden
    // (a SHA-256, a dashless id and a key look the same); hex inside a
    // sentence, a path or a URL is shown (see the test above).
    hidden(&[
        "0123456789abcdef0123456789abcdef",
        "3b199a6a2c7d1f0e9a8b7c6d5e4f3a2b1c0d9e8f",
        "`3b199a6a2c7d1f0e9a8b7c6d5e4f3a2b1c0d9e8f0123456789abcdef01234567`",
        "Zm9vYmFyQmF6MTIzNDU2Nzg5MEFiQ2RlRmdIaUprTG1O",
        "abcDEF123+/xyzABC456abcDEF123+/xyzABC456abcD=",
        "key-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEf",
        "use AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEf please",
    ]);
}

#[test]
fn an_assignment_name_is_matched_by_whole_segments() {
    shown(&[
        "Keywords: rust, tui",
        "Author: Bob",
        "Monkey=1",
        "auth=oauth",
        "Unauthorized: invalid credentials",
        "keychain: locked",
        "api key: missing",
        "key: value",
    ]);
    hidden(&[
        "api_key = abc",
        "apiKey=abc",
        "x-auth-token: abc",
        "client_secret=abc",
        "ClientSecret = abc",
        "APIKey: abc",
        "token_count=abc",
        "my.password.hint=abc",
    ]);
    // A config key keeps the wide check.
    assert_eq!(Shown::named("keychain", "locked", 80), Shown::Secret);
    assert_eq!(Shown::named("author", "Bob", 80), Shown::Secret);
}

#[test]
fn more_shapes_are_found() {
    hidden(&[
        "xapp-1-A0123456789-abcdefgh",
        "xoxe-1-abcdefghijkl",
        "xoxr-abcdefghijkl123",
        "SG.abcdefghijklmnop.qrstuvwxyz0123",
        concat!(
            "dop_v1",
            "_",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ),
        "https://0123456789abcdef0123456789abcdef@example.com/repo",
        "https://ghp_0123456789abcdef0123@github.com/org/repo",
        "https://example.com/cb?sig=abc123",
        "https://example.com/cb?a=1&code=abc123",
        "https://s3.example.com/f?X-Amz-Signature=abc123",
        "password%3Dhunter2",
        "api_key%3Aabc123",
        "https://example.com/?x=1&token%3Dabc",
    ]);
    shown(&[
        "ssh://git@github.com/org/repo",
        "https://example.com/docs?page=2&sort=asc",
        "error code: 5",
        "status code=404",
        "100%25 sure",
        "50% done",
    ]);
}

#[test]
fn the_accepted_limits_stay_limits() {
    // Free text and a bare Basic header are not found by this heuristic; this
    // pins that they are not, so a change that finds them is a decision.
    shown(&[
        "the password is hunter2",
        "Authorization Basic dXNlcjpwYXNzd29yZA",
    ]);
}
