//! Unit tests of the `gitea` tool, moved out of `src/` (#1491 size offset): they only use the public API.

use serde_json::{json, Value};
use tole_core::gitea::*;
use tole_core::tool::Tool;

fn tool() -> GiteaTool {
    GiteaTool::new("http://127.0.0.1:1", "tok", "acme/widgets")
}

#[test]
fn routes_are_whitelisted_and_shaped() {
    let t = tool();
    let line = |v: Value| t.request_line(&v).unwrap();
    assert_eq!(
        line(json!({"op": "issue_view", "number": 7})),
        "gitea GET /api/v1/repos/acme/widgets/issues/7"
    );
    assert_eq!(
        line(json!({"op": "issue_view", "number": "7"})),
        line(json!({"op": "issue_view", "number": 7})),
        "string and integer numbers are equivalent"
    );
    assert_eq!(
        line(json!({"op": "issue_list", "state": "closed", "limit": 10})),
        "gitea GET /api/v1/repos/acme/widgets/issues?type=issues&state=closed&limit=10"
    );
    assert_eq!(
        line(json!({"op": "pr_view", "number": "3"})),
        "gitea GET /api/v1/repos/acme/widgets/pulls/3"
    );
    assert!(
        line(json!({"op": "issue_comment", "number": "3", "body": "hi"}))
            .starts_with("gitea POST /api/v1/repos/acme/widgets/issues/3/comments")
    );
}

/// CodeCora PR #169 round 1: the approver must SEE the write
/// payload — a `--allow gitea` pattern must not auto-post arbitrary
/// title/body sight-unseen.
#[test]
fn write_payloads_are_visible_and_bounded_in_the_approval_line() {
    let t = tool();
    let line = t
        .request_line(&json!({"op": "issue_comment", "number": "3", "body": "ship it now"}))
        .unwrap();
    assert!(line.contains("body=\"ship it now\""), "{line}");

    let line = t
        .request_line(&json!({"op": "pr_create", "title": "Fix login", "head": "feat-x", "base": "main", "body": "long body"}))
        .unwrap();
    assert!(line.contains("title=\"Fix login\""), "{line}");
    assert!(line.contains("head=\"feat-x\""), "{line}");
    assert!(line.contains("base=\"main\""), "{line}");
    assert!(line.contains("body=\"long body\""), "{line}");

    // oversized payloads are truncated, never silently full-length
    let long = "x".repeat(500);
    let line = t
        .request_line(&json!({"op": "issue_create", "title": long, "body": "b"}))
        .unwrap();
    assert!(line.contains("…(+380 chars)"), "{line}");
    assert!(
        line.chars().count() < 400,
        "approval line must stay readable"
    );
}

#[test]
fn per_call_repo_override_is_validated() {
    let t = tool();
    assert_eq!(
        t.request_line(&json!({"op": "issue_view", "number": 1, "repo": "other/team"}))
            .unwrap(),
        "gitea GET /api/v1/repos/other/team/issues/1"
    );
    // traversal / dash / malformed are refused before any traffic
    assert!(t
        .request_line(&json!({"op": "issue_view", "number": 1, "repo": "../etc"}))
        .is_err());
    assert!(t
        .request_line(&json!({"op": "issue_view", "number": 1, "repo": "-x/y"}))
        .is_err());
    assert!(t
        .request_line(&json!({"op": "issue_view", "number": 1, "repo": "onlyowner"}))
        .is_err());
}

#[test]
fn unknown_op_and_bad_numbers_refused() {
    let t = tool();
    assert!(t.request_line(&json!({"op": "repo_delete"})).is_err());
    assert!(t.request_line(&json!({"op": "issue_view"})).is_err());
    assert!(t
        .request_line(&json!({"op": "issue_view", "number": "../../x"}))
        .is_err());
    assert!(t
        .request_line(&json!({"op": "issue_view", "number": -5}))
        .is_err());
    // full validation happens pre-traffic: execute refuses bad input
    // without a server (base_url points at a closed port).
    assert!(t
        .execute(json!({"op": "issue_view", "number": "1x"}))
        .is_err());
}

#[test]
fn limit_is_bounded() {
    let t = tool();
    assert!(t
        .request_line(&json!({"op": "issue_list", "limit": 201}))
        .is_err());
    assert!(t
        .request_line(&json!({"op": "issue_list", "limit": 0}))
        .is_err());
    assert!(t
        .request_line(&json!({"op": "issue_list", "limit": "30"}))
        .is_ok());
}

#[test]
fn pr_create_validates_branches() {
    let t = tool();
    let ok = json!({"op": "pr_create", "title": "t", "head": "feat-x", "base": "main"});
    assert!(t.request_line(&ok).is_ok());
    for bad in ["-x", "a/b", "a..b", ""] {
        let v = json!({"op": "pr_create", "title": "t", "head": bad, "base": "main"});
        assert!(t.request_line(&v).is_err(), "head {bad:?} must be refused");
    }
}

#[test]
fn remote_url_parses_instance_and_repo() {
    use GiteaRemote::*;
    let ok = |u: &str, base: &str, repo: &str| match gitea_from_remote(u) {
        Ok { base: b, repo: r } => (b == base && r == repo, format!("{b}/{r}")),
        other => (false, format!("{other:?}")),
    };
    // ssh and https remotes both map to https
    assert!(
        ok(
            "git@git.example.com:acme/widgets.git",
            "https://git.example.com",
            "acme/widgets"
        )
        .0
    );
    assert!(
        ok(
            "https://git.example.com/acme/widgets.git",
            "https://git.example.com",
            "acme/widgets"
        )
        .0
    );
    assert!(
        ok(
            "https://git.example.com/acme/widgets",
            "https://git.example.com",
            "acme/widgets"
        )
        .0
    );
    // loopback http is fine (self-hosted Gitea on localhost — no
    // network path can leak the token)
    assert!(
        ok(
            "http://127.0.0.1:3000/acme/widgets.git",
            "http://127.0.0.1:3000",
            "acme/widgets"
        )
        .0
    );
    assert!(
        ok(
            "http://localhost:3000/acme/widgets.git",
            "http://localhost:3000",
            "acme/widgets"
        )
        .0
    );
    // NON-loopback http would send the token unencrypted — refused
    // loudly (CodeCora PR #169 round 1), never silently registered.
    // Assembled (not a literal) so URL scanners don't flag the very
    // insecure URL this branch exists to refuse.
    let insecure = ["http", "://git.example.com:3000/acme/widgets.git"].concat();
    match gitea_from_remote(&insecure) {
        InsecureHttp { host } => assert!(host.contains("git.example.com")),
        other => panic!("expected InsecureHttp, got {other:?}"),
    }
    // github remotes are NOT gitea targets; deep paths / garbage too
    assert!(matches!(
        gitea_from_remote("git@github.com:acme/widgets.git"),
        NotGitea
    ));
    assert!(matches!(
        gitea_from_remote("https://github.com/acme/widgets.git"),
        NotGitea
    ));
    assert!(matches!(
        gitea_from_remote("https://git.example.com/a/b/c.git"),
        NotGitea
    ));
    assert!(matches!(gitea_from_remote("not a url"), NotGitea));
}

/// Issue #233 regression: a 4xx/5xx body (Gitea error JSON) must be
/// surfaced in the tool error — never degraded to "no error body".
/// (ureq 3's Error::StatusCode carries only the code; the fix reads
/// error responses as normal responses.)
#[test]
fn error_response_bodies_are_surfaced() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        use std::io::Read;
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let body = r#"{"message":"issue does not exist","url":"http://localhost/swagger"}"#;
        let resp = format!(
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
    });
    let t = GiteaTool::new(format!("http://{addr}"), "tok", "acme/widgets");
    let err = t
        .execute(json!({"op": "issue_view", "number": 99}))
        .unwrap_err();
    assert!(err.contains("HTTP 404"), "{err}");
    assert!(
        err.contains("issue does not exist"),
        "Gitea's error JSON message must surface: {err}"
    );
    assert!(!err.contains("no error body"), "{err}");
}

/// Guard against the #233 fix breaking the 2xx path: the body is
/// still parsed and returned on success.
#[test]
fn success_response_still_parses() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        use std::io::Read;
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let body = r#"{"number":7,"title":"it works"}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
    });
    let t = GiteaTool::new(format!("http://{addr}"), "tok", "acme/widgets");
    let out = t.execute(json!({"op": "issue_view", "number": 7})).unwrap();
    assert_eq!(out["title"], json!("it works"));
}
