//! Unit tests of the `--no-config` guard (#867), moved from `src/no_config_guard.rs`
//! (they use only its public API) to keep the size guard's crate total down.

mod common;

use tole_cli::no_config_guard::{check, protected_keys, user_config_protects, Context};

fn ctx() -> Context {
    Context {
        under_session: false,
        unattended_command: false,
        tty: true,
        user_protects: None,
    }
}

fn protected() -> Option<String> {
    Some("[sandbox]".into())
}

#[test]
fn no_flag_is_never_refused() {
    for (s, u) in [(false, false), (true, false), (false, true), (true, true)] {
        let c = Context {
            under_session: s,
            unattended_command: u,
            tty: false,
            user_protects: protected(),
        };
        assert_eq!(check(false, &c), Ok(()));
    }
}

#[test]
fn an_attended_owner_keeps_the_flag() {
    assert_eq!(check(true, &ctx()), Ok(()));
    // At a terminal even a protected user config does not stop it.
    assert_eq!(
        check(
            true,
            &Context {
                user_protects: protected(),
                ..ctx()
            }
        ),
        Ok(())
    );
}

/// #867: without a terminal the flag is refused when the user config sets a
/// protected key (no marker needed), and works when it sets none.
#[test]
fn without_a_terminal_it_is_refused_only_when_the_user_config_protects_something() {
    let no_tty = Context {
        tty: false,
        ..ctx()
    };
    assert_eq!(check(true, &no_tty), Ok(()));
    let e = check(
        true,
        &Context {
            user_protects: Some("[sandbox] and [secrets]".into()),
            ..no_tty.clone()
        },
    )
    .unwrap_err();
    assert!(
        e.contains("--no-config needs a terminal")
            && e.contains("[sandbox] and [secrets]")
            && e.contains("run it yourself from a terminal")
            && e.ends_with("(issue #867)"),
        "{e}"
    );
}

#[test]
fn the_protected_keys_are_sandbox_and_a_non_empty_secrets_table() {
    let parse = |s: &str| tole_cli::config::parse(s, std::path::Path::new("u.toml")).unwrap();
    assert_eq!(protected_keys(&parse("model = \"m\"\n")), None);
    assert_eq!(
        protected_keys(&parse("[sandbox]\nmode = \"off\"\n")).as_deref(),
        Some("[sandbox]")
    );
    assert_eq!(
        protected_keys(&parse("[sandbox.consumers]\nrun_command = \"required\"\n")).as_deref(),
        Some("[sandbox]")
    );
    assert_eq!(
        protected_keys(&parse(
            "[sandbox]\nmode = \"required\"\n[secrets]\nGITHUB_TOKEN = { tools = [\"gh\"] }\n"
        ))
        .as_deref(),
        Some("[sandbox] and [secrets]")
    );
}

/// Fail closed: a file that cannot be inspected or parsed keeps the strict
/// behaviour, a missing one protects nothing.
#[test]
fn the_user_config_is_read_fail_closed() {
    let d = common::TestDir::new("tole-nocfg-read");
    assert_eq!(user_config_protects(None), None);
    assert_eq!(user_config_protects(Some(&d.join("absent.toml"))), None);
    let bad = d.join("bad.toml");
    std::fs::write(&bad, "this is [not toml\n").unwrap();
    assert!(user_config_protects(Some(&bad))
        .unwrap()
        .contains("cannot be read or parsed"));
    let file = d.join("a-file");
    std::fs::write(&file, "x").unwrap();
    assert!(user_config_protects(Some(&file.join("config.toml")))
        .unwrap()
        .contains("cannot be inspected"));
    let ok = d.join("ok.toml");
    std::fs::write(&ok, "[sandbox]\nmode = \"required\"\n").unwrap();
    assert_eq!(
        user_config_protects(Some(&ok)).as_deref(),
        Some("[sandbox]")
    );
    let plain = d.join("plain.toml");
    std::fs::write(&plain, "model = \"m\"\n").unwrap();
    assert_eq!(user_config_protects(Some(&plain)), None);
}

#[test]
fn it_is_refused_under_an_agent_session_and_names_the_marker() {
    let e = check(
        true,
        &Context {
            under_session: true,
            ..ctx()
        },
    )
    .unwrap_err();
    assert!(
        e.contains("agent session") && e.contains("TOLE_UNDER_SESSION"),
        "{e}"
    );
    assert!(e.contains("TOLE_AGENT_DEPTH"), "{e}");
}

#[test]
fn it_is_refused_for_the_unattended_faces() {
    let e = check(
        true,
        &Context {
            unattended_command: true,
            ..ctx()
        },
    )
    .unwrap_err();
    assert!(e.contains("serve") && e.contains("without a human"), "{e}");
}
