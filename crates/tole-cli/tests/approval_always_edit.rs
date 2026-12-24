//! "Always allow this tool" (#1490): the edit of the user config.

mod common;
use common::TestDir;
use serde_json::Value;
use tole_cli::approval_grant::{add_allow, Saved, UserConfigGrants};
use tole_cli::approver::GrantSink;
use tole_core::approval::ToolRequest;
use tole_core::tool::Risk;

fn req<'a>(tool: &'a str, risk: Risk, input: &'a Value) -> ToolRequest<'a> {
    ToolRequest {
        tool,
        risk,
        input,
        description: "d".into(),
        target: None,
        summary: None,
    }
}

fn dir() -> TestDir {
    TestDir::new("approval-always")
}

fn read(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn parsed(p: &std::path::Path) -> tole_cli::config::Config {
    tole_cli::config::parse(&read(p), p).unwrap()
}

#[test]
fn a_missing_config_and_profile_are_created() {
    let d = dir();
    let p = d.path().join("tole/config.toml");
    assert_eq!(add_allow(&p, None, "todo_write").unwrap(), Saved::Added);
    assert_eq!(parsed(&p).allow, Some(vec!["todo_write".into()]));
    let q = d.path().join("other/config.toml");
    add_allow(&q, Some("dev"), "run_command:cargo test *").unwrap();
    assert_eq!(
        parsed(&q).profiles.unwrap()["dev"].allow,
        Some(vec!["run_command:cargo test *".into()])
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&q).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn comments_mode_and_other_keys_survive_and_it_dedupes() {
    let d = dir();
    let p = d.path().join("config.toml");
    let text = "# my config\nmodel = \"m\"\nallow = [\n  \"a\", # first\n  \"b\"\n]\n\n# profile\n[profiles.dev]\nmemory_room = \"r\"\nallow = [\"x\"]\n\n[sandbox.consumers]\nverify = \"off\"\n";
    std::fs::write(&p, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    }
    add_allow(&p, None, "c").unwrap();
    add_allow(&p, Some("dev"), "y").unwrap();
    assert_eq!(
        add_allow(&p, Some("dev"), "y").unwrap(),
        Saved::AlreadyThere
    );
    let out = read(&p);
    for kept in [
        "# my config",
        "# first",
        "# profile",
        "memory_room",
        "verify = \"off\"",
    ] {
        assert!(out.contains(kept), "{out}");
    }
    let c = parsed(&p);
    assert_eq!(c.allow, Some(vec!["a".into(), "b".into(), "c".into()]));
    assert_eq!(
        c.profiles.unwrap()["dev"].allow,
        Some(vec!["x".into(), "y".into()])
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}

#[test]
fn a_new_profile_allow_is_seeded_from_the_top_level_list() {
    let d = dir();
    let p = d.path().join("config.toml");
    std::fs::write(
        &p,
        "allow = [\"a\", \"b\"]\n\n[profiles.dev]\nmemory_room = \"r\"\n",
    )
    .unwrap();
    add_allow(&p, Some("dev"), "c").unwrap();
    let c = parsed(&p);
    assert_eq!(
        c.profiles.unwrap()["dev"].allow,
        Some(vec!["a".into(), "b".into(), "c".into()])
    );
    assert_eq!(c.allow, Some(vec!["a".into(), "b".into()]));
    // an empty array and an absent profile are handled the same way
    std::fs::write(&p, "allow = [\"a\"]\n[profiles.dev]\nallow = []\n").unwrap();
    add_allow(&p, Some("dev"), "c").unwrap();
    assert_eq!(
        parsed(&p).profiles.unwrap()["dev"].allow,
        Some(vec!["a".into(), "c".into()])
    );
    std::fs::write(&p, "allow = [\"a\"]\n").unwrap();
    add_allow(&p, Some("new"), "c").unwrap();
    assert_eq!(
        parsed(&p).profiles.unwrap()["new"].allow,
        Some(vec!["a".into(), "c".into()])
    );
}

#[test]
fn top_level_key_goes_before_the_first_table() {
    let d = dir();
    let p = d.path().join("config.toml");
    std::fs::write(
        &p,
        "model = \"m\"\n# the sandbox\n[sandbox.consumers]\nverify = \"off\"",
    )
    .unwrap();
    add_allow(&p, None, "a").unwrap();
    let out = read(&p);
    assert!(
        out.find("allow").unwrap() < out.find("# the sandbox").unwrap(),
        "{out}"
    );
    assert_eq!(parsed(&p).allow, Some(vec!["a".into()]));
}

#[test]
fn an_edit_it_cannot_prove_is_refused_and_writes_nothing() {
    let d = dir();
    let p = d.path().join("config.toml");
    for text in [
        "profiles = { dev = { allow = [\"x\"] } }\n",
        "[profiles]\ndev = { memory_room = \"r\" }\n",
        "allow = [\"\"\"a\nb\"\"\"]\n",
        "not toml [",
    ] {
        std::fs::write(&p, text).unwrap();
        let profile = (!text.starts_with("allow")).then_some("dev");
        let r = add_allow(&p, profile, "y");
        assert!(r.is_err(), "{text}");
        assert_eq!(read(&p), text);
    }
    // a pattern that is not plain text is refused up front
    assert!(add_allow(&p, None, "a\"b\nc").is_err());
    assert!(add_allow(&p, None, "").is_err());
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_is_not_followed() {
    let d = dir();
    let target = d.path().join("elsewhere.toml");
    std::fs::write(&target, "").unwrap();
    let p = d.path().join("config.toml");
    std::os::unix::fs::symlink(&target, &p).unwrap();
    assert!(add_allow(&p, None, "a").is_err());
    assert_eq!(read(&target), "");
}

#[test]
fn the_sink_offers_the_derived_pattern_and_names_where_it_goes() {
    let d = dir();
    let p = d.path().join("config.toml");
    let sink = UserConfigGrants::at(p.clone(), Some("dev".into()));
    let v = Value::Null;
    let o = sink.offer(&req("todo_write", Risk::Write, &v)).unwrap();
    assert_eq!(o.pattern, "todo_write");
    assert!(o.saves_to.contains("profile `dev`"));
    assert!(sink
        .offer(&req("delete_file", Risk::Destructive, &v))
        .is_none());
    assert!(sink.persist("todo_write").unwrap().contains("saved"));
    assert!(sink.persist("todo_write").unwrap().contains("already"));
}

/// `write_file` and `todo_write` exist in every build, so their offer does too;
/// a command pattern needs the build's `run_command` (#1516).
#[test]
fn the_offer_does_not_need_shell_tools_but_a_command_pattern_does() {
    let d = dir();
    let sink = UserConfigGrants::at(d.path().join("config.toml"), None);
    let v = Value::Null;
    let mut w = req("write_file", Risk::Write, &v);
    w.target = Some("src/a.rs".into());
    assert_eq!(sink.offer(&w).unwrap().pattern, "write_file@workspace");
    w.target = Some("Makefile".into());
    assert!(sink.offer(&w).is_none());
    let c = serde_json::json!({ "command": "cargo test" });
    let o = sink.offer(&req("run_command", Risk::Write, &c));
    let want = cfg!(feature = "shell-tools").then_some("run_command:cargo test");
    assert_eq!(o.as_ref().map(|o| o.pattern.as_str()), want);
}
