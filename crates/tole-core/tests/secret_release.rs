//! Which consumers may hold a named secret (`secrets::release`): the defaults,
//! the replacement rule and the guarantee that release never narrows redaction
//! (moved out of `src/secrets/release.rs` so the crate's source only goes down,
//! #1251).

use tole_core::secrets::release::{Release, TURNEND, VERIFY};
use tole_core::secrets::SecretSet;

#[test]
fn by_default_only_the_gh_and_git_tools_and_owner_processes_get_the_github_token() {
    let r = Release::default();
    for c in ["gh", "git", "hook", "mcp"] {
        assert!(r.allows("GITHUB_TOKEN", c), "{c}");
    }
    for c in [
        "run_command",
        "job_start",
        "cron",
        "uteke",
        "memory",
        "cora",
        "skills",
        VERIFY,
        TURNEND,
    ] {
        assert!(!r.allows("GITHUB_TOKEN", c), "{c}");
    }
    assert!(
        !r.allows("NGINJEN_API_KEY", "web_search"),
        "unbound: nobody"
    );
}

#[test]
fn an_entry_replaces_the_binding_of_its_name_only() {
    let r = Release::default()
        .with(
            "github_token",
            ["gh".to_string(), "run_command".to_string()],
        )
        .with("NPM_TOKEN", Vec::new());
    assert!(r.allows("GITHUB_TOKEN", "run_command"));
    assert!(!r.allows("GITHUB_TOKEN", "git"), "replaced, not merged");
    assert!(!r.allows("NPM_TOKEN", "run_command"));
    assert_eq!(r.granted_names().collect::<Vec<_>>(), vec!["GITHUB_TOKEN"]);
}

#[test]
fn release_never_narrows_redaction() {
    // Bound to nothing, so it never enters a child; still redacted on egress.
    let set = SecretSet::collect(
        [("NPM_TOKEN".to_string(), "npm-secret-value-123".to_string())],
        [],
    );
    assert!(Release::default().tools("NPM_TOKEN").is_none());
    assert_eq!(set.redact("got npm-secret-value-123"), "got «NPM_TOKEN»");
}
