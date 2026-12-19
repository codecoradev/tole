//! The narrow guard's decisions (#865, #867), moved verbatim out of `src/narrow_guard.rs` so the
//! crate's source only goes down (#1251). Everything here is the module's public API.

use tole_cli::config::Config;
use tole_cli::narrow_guard::{check, Context, Inputs};

fn session() -> Context {
    Context {
        session_marker: true,
        exempt_face: false,
        tty: false,
        child_variables: false,
    }
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

fn user(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::default();
    f(&mut c);
    c
}

#[test]
fn it_applies_only_to_a_session_marked_process_off_the_faces() {
    let wide = Inputs {
        allow: v(&["*"]),
        ..Inputs::default()
    };
    let u = user(|c| c.allow = Some(v(&["read_*"])));
    assert!(check(Some(&u), &wide, &session()).is_err());
    for ctx in [
        // An attended owner, or a child tole itself started (neither has
        // the marker, which only run_command and job_start set).
        Context {
            session_marker: false,
            ..session()
        },
        // serve, acp, mcp.
        Context {
            exempt_face: true,
            ..session()
        },
    ] {
        assert_eq!(check(Some(&u), &wide, &ctx), Ok(()), "{ctx:?}");
    }
    // No user config at all: nothing to narrow.
    assert_eq!(check(None, &wide, &session()), Ok(()));
}

#[test]
fn the_session_marker_is_read_from_the_environment_and_child_variables_do_not_exempt() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert!(Context::from_env(&env(&[("TOLE_UNDER_SESSION", "1")]), false, false).session_marker);
    // A blank marker is no marker; child variables alone are not the marker.
    assert!(!Context::from_env(&env(&[("TOLE_UNDER_SESSION", " ")]), false, false).session_marker);
    assert!(!Context::from_env(&env(&[("TOLE_AGENT_DEPTH", "1")]), false, false).session_marker);
    // A script a child agent's run_command started carries BOTH, and is
    // guarded: the child variables it inherited do not exempt it.
    let both = Context::from_env(
        &env(&[("TOLE_UNDER_SESSION", "1"), ("TOLE_AGENT_DEPTH", "1")]),
        false,
        false,
    );
    assert!(both.child_variables, "child variables are noted");
    let u = user(|c| c.allow = Some(v(&["read_*"])));
    let wide = Inputs {
        allow: v(&["*"]),
        ..Inputs::default()
    };
    assert!(check(Some(&u), &wide, &both).is_err());
}

/// #867: without the marker the guard also applies when there is no
/// terminal and the user config sets `[sandbox]` or `[secrets]`; a tole
/// that tole itself started (child variables), an owner at a terminal, the
/// faces, and a user config that protects nothing are unchanged.
#[test]
fn without_the_marker_it_applies_to_a_no_terminal_run_under_a_protected_user_config() {
    let protected = user(|c| {
        c.allow = Some(v(&["read_*"]));
        c.sandbox = Some(Default::default());
    });
    let plain = user(|c| c.allow = Some(v(&["read_*"])));
    let wide = Inputs {
        allow: v(&["*"]),
        ..Inputs::default()
    };
    let script = Context {
        session_marker: false,
        exempt_face: false,
        tty: false,
        child_variables: false,
    };
    // No marker, no terminal, protected: refused.
    let e = check(Some(&protected), &wide, &script).unwrap_err();
    assert!(e.contains("--allow") && e.contains("#865"), "{e}");
    // A user config that protects nothing: unchanged.
    assert_eq!(check(Some(&plain), &wide, &script), Ok(()));
    // At a terminal, a child tole itself started, the faces: unchanged.
    for ctx in [
        Context {
            tty: true,
            ..script
        },
        Context {
            child_variables: true,
            ..script
        },
        Context {
            exempt_face: true,
            ..script
        },
    ] {
        assert_eq!(check(Some(&protected), &wide, &ctx), Ok(()), "{ctx:?}");
    }
    // Child variables never exempt a MARKED process.
    let marked = Context {
        session_marker: true,
        child_variables: true,
        ..script
    };
    assert!(check(Some(&protected), &wide, &marked).is_err());
}

#[test]
fn allow_must_be_an_exact_subset_and_keep_the_users_denies() {
    let u = user(|c| c.allow = Some(v(&["read_*", "write_*", "!write_secret"])));
    let ok = |allow: &[&str]| {
        check(
            Some(&u),
            &Inputs {
                allow: v(allow),
                ..Inputs::default()
            },
            &session(),
        )
    };
    // Equal, narrower (keeping the deny), adding a deny of its own, nothing given.
    assert_eq!(ok(&["read_*", "write_*", "!write_secret"]), Ok(()));
    assert_eq!(ok(&["read_*", "!write_secret"]), Ok(()));
    assert_eq!(ok(&["read_*", "!write_secret", "!read_env"]), Ok(()));
    assert_eq!(ok(&[]), Ok(()));
    // A wider entry, a narrower-looking glob that is not listed, dropping a deny.
    let e = ok(&["read_*", "edit_*", "!write_secret"]).unwrap_err();
    assert!(
        e.contains("edit_*") && e.contains("read_*, write_*") && e.contains("#865"),
        "{e}"
    );
    assert!(ok(&["read_a", "!write_secret"]).is_err());
    let e = ok(&["read_*"]).unwrap_err();
    assert!(
        e.contains("drops its deny") && e.contains("!write_secret"),
        "{e}"
    );
    // An empty user list: any entry is wider.
    let u = user(|c| c.allow = Some(vec![]));
    assert!(check(
        Some(&u),
        &Inputs {
            allow: v(&["read_*"]),
            ..Inputs::default()
        },
        &session()
    )
    .is_err());
}

#[test]
fn trust_presets_must_be_a_subset_flag_first_then_env() {
    let u = user(|c| c.trust = Some(v(&["read_only"])));
    let chk = |t: &[&str]| {
        check(
            Some(&u),
            &Inputs {
                trust: v(t),
                ..Inputs::default()
            },
            &session(),
        )
    };
    assert_eq!(chk(&["read_only"]), Ok(()));
    assert_eq!(chk(&[]), Ok(()));
    let e = chk(&["workspace"]).unwrap_err();
    assert!(e.contains("workspace") && e.contains("[read_only]"), "{e}");
    // The effective input: the flag when given, else the environment.
    let flags = tole_cli::config_apply::Flags {
        trust: v(&["read_only"]),
        ..Default::default()
    };
    let env = |k: &str| (k == "TOLE_TRUST").then(|| "workspace".to_string());
    assert_eq!(Inputs::from_flags(&flags, &env).trust, v(&["read_only"]));
    let none = tole_cli::config_apply::Flags::default();
    assert_eq!(Inputs::from_flags(&none, &env).trust, v(&["workspace"]));
}

#[test]
fn hook_lists_must_keep_every_user_hook() {
    let u = user(|c| {
        c.on_pretool = Some(v(&["a.sh", "b.sh"]));
        c.on_turnend = Some(v(&["gate.sh"]));
    });
    let chk = |i: Inputs| check(Some(&u), &i, &session());
    // A superset is fine, and so is not giving the flag at all.
    assert_eq!(
        chk(Inputs {
            on_pretool: v(&["a.sh", "b.sh", "c.sh"]),
            ..Inputs::default()
        }),
        Ok(())
    );
    assert_eq!(chk(Inputs::default()), Ok(()));
    // Fewer hooks, or a replacement.
    let e = chk(Inputs {
        on_pretool: v(&["a.sh"]),
        ..Inputs::default()
    })
    .unwrap_err();
    assert!(
        e.contains("--on-pretool") && e.contains("b.sh") && e.contains("[a.sh, b.sh]"),
        "{e}"
    );
    let e = chk(Inputs {
        on_turnend: v(&["other.sh"]),
        ..Inputs::default()
    })
    .unwrap_err();
    assert!(e.contains("--on-turnend") && e.contains("gate.sh"), "{e}");
    // A key the user config does not set is not constrained.
    assert_eq!(
        chk(Inputs {
            on_posttool: v(&["x.sh"]),
            ..Inputs::default()
        }),
        Ok(())
    );
}

/// `plan_mode` has no off switch on the command line or in the environment:
/// whatever the flags say, a user `plan_mode = true` stays on, so the guard
/// has nothing to refuse for it.
#[test]
fn plan_mode_cannot_be_turned_off_by_a_flag() {
    let cfg =
        tole_cli::config::parse("plan_mode = true\n", std::path::Path::new("u.toml")).unwrap();
    for given in [false, true] {
        let s = tole_cli::config_apply::Settings::resolve(
            &tole_cli::config_apply::Flags {
                plan_mode: given,
                ..Default::default()
            },
            &cfg,
            &|_| None,
        );
        assert!(s.plan_mode.value, "flag {given}");
    }
}
