//! The pure precedence matrix and the per-key settings matrix of the
//! config application tests (#208 part 3a).
#![allow(unused_imports)]
use super::support::*;
use tole_cli::config_apply::{
    resolve, resolve_or, resolve_provider, resolve_string, resolve_string_or, Flags, Settings,
    Source, DEFAULT_SESSIONS_DIR,
};

// ------------------------------------------------- pure precedence matrix

#[test]
fn flag_beats_env_beats_config_beats_default() {
    let r = |f, e, c| resolve_string_or(f, e, c, "dflt");
    assert_eq!(r(s("f"), s("e"), s("c")), ("f".into(), Source::Flag));
    assert_eq!(r(None, s("e"), s("c")), ("e".into(), Source::Env));
    assert_eq!(r(None, None, s("c")), ("c".into(), Source::Config));
    assert_eq!(r(None, None, None), ("dflt".into(), Source::Default));
    // Flag beats config even with no env; env beats config even with no flag.
    assert_eq!(r(s("f"), None, s("c")).1, Source::Flag);
}

#[test]
fn empty_or_blank_env_and_config_count_as_unset() {
    let r = |f, e, c| resolve_string(f, e, c);
    assert_eq!(r(None, s(""), s("c")), Some(("c".into(), Source::Config)));
    assert_eq!(r(None, s("  "), s("c")), Some(("c".into(), Source::Config)));
    assert_eq!(r(None, s(""), s("")), None);
    assert_eq!(r(None, None, s(" ")), None);
}

#[test]
fn generic_resolve_works_for_numbers() {
    assert_eq!(
        resolve(Some(1u64), Some(2), Some(3)),
        Some((1, Source::Flag))
    );
    assert_eq!(resolve(None, Some(2u64), Some(3)), Some((2, Source::Env)));
    assert_eq!(resolve(None, None, Some(3u64)), Some((3, Source::Config)));
    assert_eq!(resolve_or::<u64>(None, None, None, 9), (9, Source::Default));
}

#[test]
fn source_display() {
    assert_eq!(Source::Flag.to_string(), "flag");
    assert_eq!(Source::Profile.to_string(), "profile");
    assert_eq!(Source::Env.to_string(), "env");
    assert_eq!(Source::Config.to_string(), "config");
    assert_eq!(Source::Default.to_string(), "default");
}

// ------------------------------------------------- per-key settings matrix

#[test]
fn sessions_dir_precedence_and_default() {
    let c = cfg("sessions_dir = \"cfg-s\"\n");
    let none = env_of(&[]);
    let st = Settings::resolve(&Flags::default(), &c, &none);
    assert_eq!(st.sessions_dir.value, "cfg-s");
    assert_eq!(st.sessions_dir.source, Source::Config);
    let f = Flags {
        sessions_dir: s("flag-s"),
        ..Default::default()
    };
    let st = Settings::resolve(&f, &c, &none);
    assert_eq!(
        (st.sessions_dir.value.as_str(), st.sessions_dir.source),
        ("flag-s", Source::Flag)
    );
    let st = Settings::resolve(&Flags::default(), &Config::default(), &none);
    assert_eq!(
        (st.sessions_dir.value.as_str(), st.sessions_dir.source),
        (DEFAULT_SESSIONS_DIR, Source::Default)
    );
}

#[test]
fn workspace_precedence_has_no_env() {
    let c = cfg("workspace = \"cfg-w\"\n");
    // An env var of any plausible name must not matter.
    let env = env_of(&[("TOLE_WORKSPACE", "env-w")]);
    let st = Settings::resolve(&Flags::default(), &c, &env);
    assert_eq!(st.workspace.unwrap().source, Source::Config);
    let f = Flags {
        workspace: s("flag-w"),
        ..Default::default()
    };
    let st = Settings::resolve(&f, &c, &env);
    assert_eq!(st.workspace.unwrap().value, "flag-w");
    assert!(
        Settings::resolve(&Flags::default(), &Config::default(), &env)
            .workspace
            .is_none()
    );
}

#[test]
fn memory_precedence_flag_env_config() {
    let c = cfg("memory = \"uteke-cfg\"\n");
    let env = env_of(&[("TOLE_MEMORY", "uteke-env")]);
    let f = Flags {
        memory: s("uteke-flag"),
        ..Default::default()
    };
    assert_eq!(
        Settings::resolve(&f, &c, &env).memory.unwrap().value,
        "uteke-flag"
    );
    let m = Settings::resolve(&Flags::default(), &c, &env)
        .memory
        .unwrap();
    assert_eq!((m.value.as_str(), m.source), ("uteke-env", Source::Env));
    assert_eq!(m.env, Some("TOLE_MEMORY"));
    // Empty env is ignored; the config applies.
    let m = Settings::resolve(&Flags::default(), &c, &env_of(&[("TOLE_MEMORY", "")]))
        .memory
        .unwrap();
    assert_eq!((m.value.as_str(), m.source), ("uteke-cfg", Source::Config));
    // A blank flag does not shadow env (existing `--memory ""` rule).
    let f = Flags {
        memory: s("  "),
        ..Default::default()
    };
    assert_eq!(
        Settings::resolve(&f, &c, &env).memory.unwrap().value,
        "uteke-env"
    );
}

#[test]
fn system_prompt_precedence_flag_env_config() {
    let c = cfg("system_prompt = \"cfg\"\n");
    let env = env_of(&[("TOLE_SYSTEM_PROMPT", "env")]);
    let f = Flags {
        system: s("flag"),
        ..Default::default()
    };
    assert_eq!(
        Settings::resolve(&f, &c, &env).system_prompt.unwrap().value,
        "flag"
    );
    assert_eq!(
        Settings::resolve(&Flags::default(), &c, &env)
            .system_prompt
            .unwrap()
            .value,
        "env"
    );
    let e = env_of(&[("TOLE_SYSTEM_PROMPT", " ")]);
    let p = Settings::resolve(&Flags::default(), &c, &e)
        .system_prompt
        .unwrap();
    assert_eq!((p.value.as_str(), p.source), ("cfg", Source::Config));
    // An explicit empty --system stays an explicit (empty) prompt.
    let f = Flags {
        system: s(""),
        ..Default::default()
    };
    let p = Settings::resolve(&f, &c, &env).system_prompt.unwrap();
    assert_eq!((p.value.as_str(), p.source), ("", Source::Flag));
}

#[test]
fn mission_budgets_flag_then_config_no_env() {
    let c = cfg("[mission]\nmax_steps = 10\nmax_minutes = 20\nmax_tokens = 30\n");
    let env = env_of(&[("TOLE_MAX_STEPS", "99")]);
    let st = Settings::resolve(&Flags::default(), &c, &env);
    assert_eq!(st.max_steps.unwrap().value, 10);
    assert_eq!(st.max_minutes.unwrap().value, 20);
    assert_eq!(st.max_tokens.as_ref().unwrap().source, Source::Config);
    let f = Flags {
        max_steps: Some(1),
        max_tokens: Some(3),
        ..Default::default()
    };
    let st = Settings::resolve(&f, &c, &env);
    assert_eq!(
        (
            st.max_steps.as_ref().unwrap().value,
            st.max_steps.unwrap().source
        ),
        (1, Source::Flag)
    );
    assert_eq!(st.max_minutes.unwrap().value, 20);
    assert_eq!(st.max_tokens.unwrap().value, 3);
    // Nothing anywhere: no value (the budget tier default applies later).
    let st = Settings::resolve(&Flags::default(), &Config::default(), &env);
    assert!(st.max_steps.is_none() && st.max_minutes.is_none() && st.max_tokens.is_none());
}

// ------------------------------------------------------------- provider

const FULL_TOLE: [(&str, &str); 3] = [
    ("TOLE_BASE_URL", "https://env"),
    ("TOLE_MODEL", "env-model"),
    ("TOLE_API_KEY", "k"),
];

#[test]
fn provider_without_config_equals_from_env_semantics() {
    let none = resolve_provider(None, None, &env_of(&FULL_TOLE));
    let c = none.config.unwrap();
    assert_eq!(
        (c.base_url.as_str(), c.model.as_str()),
        ("https://env", "env-model")
    );
    // Incomplete env + no config = unusable, exactly like from_env().
    let r = resolve_provider(None, None, &env_of(&[("TOLE_API_KEY", "k")]));
    assert!(r.config.is_none());
    // OPENAI_* fallback when TOLE_* is incomplete.
    let r = resolve_provider(
        None,
        None,
        &env_of(&[
            ("TOLE_MODEL", "x"),
            ("OPENAI_BASE_URL", "https://o"),
            ("OPENAI_MODEL", "om"),
            ("OPENAI_API_KEY", "k"),
        ]),
    );
    assert_eq!(r.config.unwrap().model, "om");
}

#[test]
fn provider_env_beats_config() {
    let r = resolve_provider(Some("https://cfg"), Some("cfg-model"), &env_of(&FULL_TOLE));
    let (b, m) = (r.base_url.unwrap(), r.model.unwrap());
    assert_eq!(
        (b.value.as_str(), b.source, b.env),
        ("https://env", Source::Env, Some("TOLE_BASE_URL"))
    );
    assert_eq!(
        (m.value.as_str(), m.source, m.env),
        ("env-model", Source::Env, Some("TOLE_MODEL"))
    );
}

#[test]
fn provider_config_fills_missing_env_values() {
    // Key + base in env, model only in config.
    let r = resolve_provider(
        None,
        Some("cfg-model"),
        &env_of(&[("TOLE_BASE_URL", "https://env"), ("TOLE_API_KEY", "k")]),
    );
    let m = r.model.clone().unwrap();
    assert_eq!((m.value.as_str(), m.source), ("cfg-model", Source::Config));
    assert_eq!(r.base_url.unwrap().source, Source::Env);
    assert_eq!(r.config.unwrap().model, "cfg-model");
    // Key only in env; base + model from config.
    let r = resolve_provider(
        Some("https://cfg"),
        Some("cfg-model"),
        &env_of(&[("TOLE_API_KEY", "k")]),
    );
    let c = r.config.unwrap();
    assert_eq!(
        (c.base_url.as_str(), c.model.as_str()),
        ("https://cfg", "cfg-model")
    );
    // The API key never comes from the config: no key = unusable.
    let r = resolve_provider(Some("https://cfg"), Some("cfg-model"), &env_of(&[]));
    assert!(r.config.is_none());
    assert_eq!(r.model.unwrap().source, Source::Config);
}

#[test]
fn provider_complete_env_prefix_wins_over_config_filled_one() {
    // TOLE has only a key (config could fill it) but OPENAI is complete:
    // today's behavior (OPENAI) is kept.
    let r = resolve_provider(
        Some("https://cfg"),
        Some("cfg-model"),
        &env_of(&[
            ("TOLE_API_KEY", "k1"),
            ("OPENAI_BASE_URL", "https://o"),
            ("OPENAI_MODEL", "om"),
            ("OPENAI_API_KEY", "k2"),
        ]),
    );
    assert_eq!(r.config.unwrap().model, "om");
}

#[test]
fn provider_env_prefix_table_matches_core() {
    assert_eq!(tole_core::openai::ENV_PREFIXES, ["TOLE", "OPENAI"]);
    // The apply tables are private now (the tests sit outside `src/`);
    // `resolve_provider` reading each prefix's three variables is the contract.
    for p in tole_core::openai::ENV_PREFIXES {
        let env = |name: &str| match name {
            n if n == format!("{p}_BASE_URL") => Some("b".to_string()),
            n if n == format!("{p}_MODEL") => Some("m".to_string()),
            n if n == format!("{p}_API_KEY") => Some("k".to_string()),
            _ => None,
        };
        let r = resolve_provider(None, None, &env);
        let cfg = r.config.unwrap();
        assert_eq!(
            (
                cfg.base_url.as_str(),
                cfg.model.as_str(),
                cfg.api_key.as_str()
            ),
            ("b", "m", "k")
        );
    }
}
