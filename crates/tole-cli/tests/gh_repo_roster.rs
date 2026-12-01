//! The `gh` tool's repo detection (#293, #352), moved from
//! `src/registry/tests.rs` so the crate's source stays under its size
//! guard: public API only. The directories are git probes, so they sit in
//! the system temp dir, never in this repository's checkout (cargo's target
//! dir is inside it on CI, and `git config` would find that checkout's origin).

#![cfg(feature = "shell-tools")]

mod common;
use common::TestDir;
use tole_cli::tool_roster;

#[test]
fn parses_https_ssh_and_git_suffix() {
    assert_eq!(
        tole_cli::tool_roster::github_repo_from_remote_url("https://github.com/foo/bar.git")
            .as_deref(),
        Some("foo/bar")
    );
    assert_eq!(
        tole_cli::tool_roster::github_repo_from_remote_url("https://github.com/foo/bar").as_deref(),
        Some("foo/bar")
    );
    assert_eq!(
        tole_cli::tool_roster::github_repo_from_remote_url("git@github.com:foo/bar.git").as_deref(),
        Some("foo/bar")
    );
    assert_eq!(
        tole_cli::tool_roster::github_repo_from_remote_url(
            "https://user:token@github.com/Foo/Bar.git"
        )
        .as_deref(),
        Some("Foo/Bar")
    );
}

#[test]
fn rejects_non_github_and_garbage() {
    assert!(
        tole_cli::tool_roster::github_repo_from_remote_url("https://gitlab.com/foo/bar.git")
            .is_none()
    );
    assert!(
        tole_cli::tool_roster::github_repo_from_remote_url("https://github.com/only-owner")
            .is_none()
    );
    assert!(tole_cli::tool_roster::github_repo_from_remote_url("not a url").is_none());
    assert!(
        tole_cli::tool_roster::github_repo_from_remote_url("https://github.com/-bad/name")
            .is_none()
    );
}

/// #352: only a host that is EXACTLY github.com counts; the string
/// "github.com" inside a longer hostname, userinfo or the path must not
/// redirect the gh tool to an attacker-named repo.
#[test]
fn host_must_be_exactly_github_com() {
    let parse = tole_cli::tool_roster::github_repo_from_remote_url;
    for bad in [
        "https://notgithub.com/owner/name",
        "https://github.com.evil.io/owner/name",
        "ssh://git@github.com.evil.io/o/r",
        "https://evil.io/github.com/owner/name",
        "https://gitea.example/github.com/owner/name.git",
        "https://github.com@evil.io/owner/name",
        "https://user:github.com@evil.io/owner/name",
        "ssh://git@evil.io:github.com/o/r",
        "git@evil.io:github.com/o/r",
        "git@github.com.evil.io:o/r",
        "evil.io:github.com:o/r",
        "https://githubxcom/owner/name",
        "https://gist.github.com/owner/name",
        "github.com/owner/name",
    ] {
        assert!(parse(bad).is_none(), "{bad} must not resolve to a repo");
    }
}

#[test]
fn accepts_the_real_github_forms() {
    let parse = tole_cli::tool_roster::github_repo_from_remote_url;
    for (url, want) in [
        ("https://github.com/o/r", "o/r"),
        ("https://github.com/o/r/", "o/r"),
        ("https://GitHub.COM/o/r.git", "o/r"),
        ("https://github.com:443/o/r.git", "o/r"),
        ("https://user:tok@github.com/o/r.git", "o/r"),
        ("ssh://git@github.com/o/r.git", "o/r"),
        ("ssh://git@github.com:22/o/r.git", "o/r"),
        ("git@github.com:o/r.git", "o/r"),
        ("github.com:o/r", "o/r"),
        ("git://github.com/o/r.git", "o/r"),
    ] {
        assert_eq!(parse(url).as_deref(), Some(want), "{url}");
    }
}

#[test]
fn gh_tool_not_registered_without_detected_repo() {
    // Issue #293: a non-GitHub cwd must yield NO gh tool (no
    // hardcoded fallback repo).
    let dir = TestDir::in_system_temp("tole-gh-none");
    let reg = tool_roster::build(
        tole_core::approval::AllowlistApprover::allow_only(vec![]),
        tool_roster::Roster::new(dir.to_path_buf()),
    )
    .unwrap();
    assert!(reg.get("gh").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn detects_repo_from_checkout() {
    // A real checkout: init + remote origin, then detect.
    let dir = TestDir::in_system_temp("tole-gh-detect");
    let run = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    run(&["init", "-q"]);
    run(&[
        "remote",
        "add",
        "origin",
        "https://github.com/detected/owner-name.git",
    ]);
    let detected = tole_cli::tool_roster::detect_github_repo(&dir);
    assert_eq!(detected.as_deref(), Some("detected/owner-name"));
    let _ = std::fs::remove_dir_all(&dir);
}
