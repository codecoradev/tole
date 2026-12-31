//! `plugin_launcher` (a child module, kept in `tests/unit` for the size guard).

use super::*;

fn w(command: &str, args: &[&str]) -> Option<String> {
    let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    unpinned_launcher(command, &a)
}

#[test]
fn unpinned_launchers_are_reported() {
    for (c, a) in [
        ("npx", vec!["-y", "some-mcp"]),
        ("npx", vec!["-y", "@scope/some-mcp"]),
        ("npx", vec!["some-mcp@latest"]),
        ("npx", vec!["some-mcp@^1.2.0"]),
        ("/usr/bin/npx", vec!["some-mcp"]),
        ("bunx", vec!["some-mcp"]),
        ("pnpm", vec!["dlx", "some-mcp"]),
        ("uvx", vec!["some-mcp"]),
        ("uvx", vec!["--from", "x", "some-mcp"]),
        ("pipx", vec!["run", "some-mcp"]),
        ("docker", vec!["run", "-i", "--rm", "ghcr.io/x/mcp"]),
        ("docker", vec!["run", "-i", "--rm", "ghcr.io/x/mcp:latest"]),
        ("podman", vec!["run", "-e", "K=V", "img"]),
        ("npx.cmd", vec!["some-mcp"]),
    ] {
        assert!(w(c, &a).is_some(), "not reported: {c} {a:?}");
    }
}

#[test]
fn pinned_and_other_commands_are_not() {
    for (c, a) in [
        ("npx", vec!["-y", "some-mcp@1.2.3"]),
        ("npx", vec!["-y", "@scope/some-mcp@1.2.3-beta.1"]),
        ("pnpm", vec!["dlx", "some-mcp@2.0.0"]),
        ("uvx", vec!["some-mcp==1.2.3"]),
        ("uvx", vec!["some-mcp@1.2.3"]),
        ("pipx", vec!["run", "some-mcp==1.2.3"]),
        ("docker", vec!["run", "-i", "--rm", "ghcr.io/x/mcp:1.2.3"]),
        ("docker", vec!["run", "ghcr.io/x/mcp@sha256:abcd"]),
        ("docker", vec!["run", "localhost:5000/x/mcp:v2"]),
        ("docker", vec!["ps"]),
        ("./server", vec!["--stdio"]),
        ("python3", vec!["server.py"]),
        ("node", vec!["server.js"]),
        ("npx", vec![]),
    ] {
        assert!(
            w(c, &a).is_none(),
            "wrongly reported: {c} {a:?}: {:?}",
            w(c, &a)
        );
    }
}

#[test]
fn an_unknown_docker_flag_is_not_guessed_at() {
    assert!(w("docker", &["run", "--weird", "img"]).is_none());
    assert!(w("docker", &["run", "--rm", "-v", "/a:/b", "img"]).is_some());
}
