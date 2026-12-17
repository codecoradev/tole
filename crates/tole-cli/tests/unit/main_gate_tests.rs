use super::*;

fn parse(args: &[&str]) -> Cli {
    let mut v = vec!["tole"];
    v.extend_from_slice(args);
    Cli::try_parse_from(v).unwrap()
}

fn policy(args: &[&str]) -> GatePolicy {
    gate_policy(&parse(args).command)
}

#[test]
fn skip_list_is_config_upgrade_approvals() {
    assert_eq!(policy(&["config", "check"]), GatePolicy::Skip);
    assert_eq!(policy(&["upgrade", "--check"]), GatePolicy::Skip);
    assert_eq!(policy(&["setup", "cora", "--check"]), GatePolicy::Skip);
    assert_eq!(policy(&["approvals", "list"]), GatePolicy::Skip);
}

/// #863: only the cron subcommands that execute jobs read the user config;
/// the config gate still skips the project config for all of `cron`.
#[cfg(feature = "shell-tools")]
#[test]
fn only_cron_run_and_tick_load_the_user_config_among_the_skip_list() {
    let loads = |a: &[&str]| runs_cron_jobs(&parse(a).command);
    // EVERY `CronAction` variant is listed (`runs_cron_jobs` has no wildcard
    // arm, so a new variant does not compile until it is classified there;
    // this list is the matching decision record): the two that execute jobs...
    for a in [&["cron", "run", "j"][..], &["cron", "tick"]] {
        assert!(loads(a), "{a:?} executes jobs");
    }
    // ...and the nine that only edit or read files.
    for a in [
        &["cron", "create", "@daily", "x"][..],
        &["cron", "edit", "j"],
        &["cron", "list"],
        &["cron", "status"],
        &["cron", "cancel", "j"],
        &["cron", "pause", "j"],
        &["cron", "resume", "j"],
        &["cron", "remove", "j"],
        &["cron", "runs"],
    ] {
        assert!(!loads(a), "{a:?} only edits files");
    }
    // Other skip-list commands and the normal ones never load it here.
    for a in [
        &["config", "check"][..],
        &["hook", "list"],
        &["sandbox", "list"],
        &["approvals", "list"],
        &["run", "hi"],
    ] {
        assert!(!loads(a), "{a:?}");
    }
    // The gate itself is unchanged: all of `cron` is still on the skip list,
    // so no PROJECT config is ever loaded for it.
    assert_eq!(policy(&["cron", "run", "j"]), GatePolicy::Skip);
    assert_eq!(policy(&["cron", "tick"]), GatePolicy::Skip);
}

/// #1394: `tole pack` edits owner files only: no project config is demanded
/// or loaded for it, it executes no job and starts no server.
#[cfg(feature = "shell-tools")]
#[test]
fn pack_skips_the_project_config_gate_and_starts_no_server() {
    let apply = &["pack", "apply", "--example", "x"][..];
    for a in [&["pack", "list"][..], &["pack", "apply", "f.toml"], apply] {
        assert_eq!(policy(a), GatePolicy::Skip, "{a:?}");
        assert_eq!(
            sandbox_flag_class(&parse(a).command),
            (false, true),
            "{a:?}"
        );
        assert!(!runs_cron_jobs(&parse(a).command), "{a:?}");
    }
}

/// #1320: `tole serve token ...` only edits the token file, so it skips the
/// project config; the server itself is still a protocol face that never asks.
#[cfg(feature = "shell-tools")]
#[test]
fn serve_token_skips_the_gate_and_the_server_does_not() {
    assert_eq!(policy(&["serve", "token", "list"]), GatePolicy::Skip);
    assert_eq!(policy(&["serve", "token", "revoke", "x"]), GatePolicy::Skip);
    assert_eq!(policy(&["serve"]), GatePolicy::NoPrompt);
    assert_eq!(policy(&["serve", "--port", "1"]), GatePolicy::NoPrompt);
}

#[test]
fn only_interactive_cli_commands_may_prompt() {
    assert_eq!(policy(&["run", "hi"]), GatePolicy::MayPrompt);
    assert_eq!(policy(&["chat"]), GatePolicy::MayPrompt);
    assert_eq!(policy(&["resume", "id"]), GatePolicy::MayPrompt);
    assert_eq!(policy(&["mission", "goal"]), GatePolicy::MayPrompt);
}

#[test]
fn stdin_as_prompt_and_non_interactive_commands_never_prompt() {
    assert_eq!(policy(&["run", "--prompt-file", "-"]), GatePolicy::NoPrompt);
    assert_eq!(
        policy(&["run", "--prompt-file", "p.txt"]),
        GatePolicy::MayPrompt
    );
    assert_eq!(policy(&["sessions"]), GatePolicy::NoPrompt);
    assert_eq!(policy(&["status", "x"]), GatePolicy::NoPrompt);
    #[cfg(feature = "shell-tools")]
    {
        assert_eq!(policy(&["serve"]), GatePolicy::NoPrompt);
        assert_eq!(policy(&["acp"]), GatePolicy::NoPrompt);
    }
    #[cfg(all(feature = "mcp", feature = "shell-tools"))]
    assert_eq!(policy(&["mcp"]), GatePolicy::NoPrompt);
}

#[test]
fn config_flags_collects_the_command_specific_values() {
    let f = |a: &[&str]| config_flags(&parse(a));
    assert_eq!(
        f(&["run", "--system", "S", "hi"]).system.as_deref(),
        Some("S")
    );
    let m = f(&["mission", "g", "--max-steps", "4", "--max-tokens", "9"]);
    assert_eq!(
        (m.max_steps, m.max_minutes, m.max_tokens),
        (Some(4), None, Some(9))
    );
    assert_eq!(
        f(&["--sessions-dir", "d", "sessions"])
            .sessions_dir
            .as_deref(),
        Some("d")
    );
    assert_eq!(f(&["sessions"]).system, None);
}

#[test]
fn config_flag_is_global_and_conflicts_with_no_config() {
    let c = parse(&["config", "check", "--config", "p.toml"]);
    assert_eq!(c.config.as_deref(), Some(Path::new("p.toml")));
    let c = parse(&["--config", "p.toml", "config", "check"]);
    assert_eq!(c.config.as_deref(), Some(Path::new("p.toml")));
    assert!(Cli::try_parse_from(["tole", "--no-config", "--config", "x", "sessions"]).is_err());
}

#[test]
fn config_flags_collects_the_security_flags_and_the_subcommands_own_allow() {
    let f = |a: &[&str]| config_flags(&parse(a));
    let r = f(&[
        "--trust",
        "internal",
        "--on-pretool",
        "p",
        "--on-posttool",
        "q",
        "--on-turnend",
        "r",
        "--skill",
        "s/SKILL.md",
        "--plan-mode",
        "--no-skills",
        "run",
        "--allow",
        "write_*",
        "hi",
    ]);
    assert_eq!(r.trust, ["internal"]);
    assert_eq!(r.allow, ["write_*"]);
    assert_eq!(r.on_pretool, ["p"]);
    assert_eq!(r.on_posttool, ["q"]);
    assert_eq!(r.on_turnend, ["r"]);
    assert_eq!(r.skill, [PathBuf::from("s/SKILL.md")]);
    assert!(r.plan_mode && r.no_skills && !r.no_auto_mcp);
    // Each subcommand feeds ITS OWN --allow.
    assert_eq!(f(&["resume", "id", "--allow", "a"]).allow, ["a"]);
    assert_eq!(f(&["chat", "--allow", "c"]).allow, ["c"]);
    let m = f(&[
        "mission",
        "g",
        "--allow",
        "m",
        "--verify",
        "v",
        "--verify-timeout",
        "9",
    ]);
    assert_eq!(
        (m.allow, m.verify.as_deref(), m.verify_timeout),
        (vec!["m".to_string()], Some("v"), Some(9))
    );
    // Not given != the clap default: the timeout stays None.
    assert_eq!(f(&["mission", "g"]).verify_timeout, None);
    assert!(f(&["sessions"]).allow.is_empty());
    #[cfg(feature = "shell-tools")]
    assert_eq!(f(&["serve", "--allow", "s"]).allow, ["s"]);
    #[cfg(feature = "mcp")]
    {
        let r = f(&["--mcp-server", "a=b", "--no-auto-mcp", "sessions"]);
        assert_eq!(
            (r.mcp_server, r.no_auto_mcp),
            (vec!["a=b".to_string()], true)
        );
    }
}

#[test]
#[cfg(feature = "shell-tools")]
fn the_unattended_faces_do_not_point_at_a_flag_they_refuse() {
    use tole_cli::config_apply::Source;
    let e = refuse_unattended(
        "--skill is not supported by `tole serve`",
        Some(Source::UserConfig),
    )
    .to_string();
    assert!(e.contains("comes from the user config"), "{e}");
    assert!(e.contains("remove it from that config file"), "{e}");
    assert!(!e.contains("use --no-config"), "{e}");
    let plain = refuse_unattended("--skill is not supported by `tole serve`", None).to_string();
    assert_eq!(plain, "--skill is not supported by `tole serve`");
}

#[test]
fn refuse_adds_the_no_config_hint_only_for_config_values() {
    use tole_cli::config_apply::Source;
    let plain = refuse("--skill is not supported by `tole serve`", None).to_string();
    assert_eq!(plain, "--skill is not supported by `tole serve`");
    let hinted = refuse(
        "--skill is not supported by `tole serve`",
        Some(Source::Config),
    )
    .to_string();
    assert!(hinted.starts_with("--skill is not supported by `tole serve`"));
    assert!(hinted.contains("comes from the project config"));
    assert!(hinted.contains("use --no-config to ignore the config files"));
    // A user-config value (#433) names its own layer.
    let user = refuse(
        "--skill is not supported by `tole serve`",
        Some(Source::UserConfig),
    )
    .to_string();
    assert!(user.contains("comes from the user config"), "{user}");
    assert_eq!(config_layer(Source::Flag), None);
    assert_eq!(config_layer(Source::Env), None);
    assert_eq!(config_layer(Source::UserConfig), Some(Source::UserConfig));
}

/// #1474: `tole mission` defaults to `"low"` reasoning effort when flag, env
/// and config are all unset; explicit settings always win, and other
/// subcommands stay unset.
#[test]
fn mission_defaults_to_low_effort_while_other_subcommands_stay_unset() {
    let resolve_for = |args: &[&str], env: &[(&str, &str)], cfg_toml: &str| {
        let cli = parse(args);
        let cfg = if cfg_toml.is_empty() {
            tole_cli::config::Config::default()
        } else {
            tole_cli::config::parse(cfg_toml, Path::new("config.toml")).unwrap()
        };
        let lookup = |k: &str| {
            env.iter()
                .find_map(|(ek, ev)| (*ek == k).then(|| (*ev).to_string()))
        };
        let settings =
            tole_cli::config_apply::Settings::resolve(&config_flags(&cli), &cfg, &lookup);
        gate::process_effort_with(&cli.command, &settings, &lookup)
    };

    // Unset top-level mission defaults to "low".
    assert_eq!(
        resolve_for(&["mission", "ship it"], &[], ""),
        Some("low".to_string())
    );
    // Explicit flag, env, and config all override the mission default.
    assert_eq!(
        resolve_for(&["--effort", "high", "mission", "ship it"], &[], ""),
        Some("high".to_string())
    );
    assert_eq!(
        resolve_for(
            &["mission", "ship it"],
            &[("TOLE_REASONING_EFFORT", "medium")],
            ""
        ),
        Some("medium".to_string())
    );
    assert_eq!(
        resolve_for(
            &["mission", "ship it"],
            &[],
            "reasoning_effort = \"high\"\n"
        ),
        Some("high".to_string())
    );
    // Discussion participants and delegated children launched as `tole mission`
    // keep the unset default (unless an explicit setting is given).
    assert_eq!(
        resolve_for(
            &["mission", "--plan-mode", "review"],
            &[("TOLE_DISCUSSION_PARTICIPANT", "1")],
            ""
        ),
        None
    );
    assert_eq!(
        resolve_for(
            &["mission", "subtask"],
            &[
                ("TOLE_DELEGATION_LOG", "/tmp/d.jsonl"),
                ("TOLE_DELEGATION_NODE", "n1"),
            ],
            ""
        ),
        None
    );
    assert_eq!(
        resolve_for(
            &["--effort", "high", "mission", "--plan-mode", "review"],
            &[("TOLE_DISCUSSION_PARTICIPANT", "1")],
            ""
        ),
        Some("high".to_string())
    );
    // Non-mission subcommands remain unset when no source specifies an effort.
    for args in [
        &["run", "hi"][..],
        &["chat"][..],
        &["resume", "id"][..],
        &["discuss", "list"][..],
    ] {
        assert_eq!(resolve_for(args, &[], ""), None, "{args:?}");
    }
    #[cfg(feature = "shell-tools")]
    assert_eq!(resolve_for(&["serve"], &[], ""), None);
}
