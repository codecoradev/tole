//! `tole serve` hook routes: loading, keys and filters (moved from the inline
//! tests of src/hooks.rs; public API only, every assertion kept).
mod common;
use common::TestDir;

use std::collections::BTreeMap;
use tole_cli::config::HookConfig;
use tole_cli::hooks::*;

const KEY: &str = "0123456789abcdef-route-key";

fn one(h: HookConfig) -> BTreeMap<String, HookConfig> {
    [("gh".to_string(), h)].into_iter().collect()
}

fn env(k: &str) -> Option<String> {
    (k == "HOOK_KEY").then(|| KEY.to_string())
}

fn tmp(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-hooks-unit-{tag}"))
}

#[test]
fn a_route_loads_with_a_key_and_shows_none_of_it() {
    let r = load(
        &one(HookConfig {
            hmac_key_env: Some("HOOK_KEY".into()),
            ..HookConfig::default()
        }),
        false,
        &env,
    )
    .unwrap();
    let route = &r["gh"];
    assert_eq!(route.key(), Some(KEY.as_bytes()));
    assert_eq!((route.rate_per_minute, route.max_body), (30, 256 * 1024));
    assert!(!format!("{route:?}").contains(KEY));
}

/// #682: a loaded key is a secret held by role, whatever variable or
/// file it came from: redacted, and known to the child scrub.
#[test]
fn hold_keys_makes_every_route_key_a_process_secret() {
    const ODD: &str = "odd-variable-route-key-0682";
    let odd_env = |k: &str| (k == "SOME_SETTING").then(|| ODD.to_string());
    let r = load(
        &one(HookConfig {
            hmac_key_env: Some("SOME_SETTING".into()),
            ..HookConfig::default()
        }),
        false,
        &odd_env,
    )
    .unwrap();
    hold_keys(&r);
    let set = tole_core::secrets::process_secrets();
    assert_eq!(set.redact(&format!("key={ODD}")), "key=«hooks.gh»");
    assert!(tole_core::secrets::is_secret_var("SOME_SETTING", ODD, &set));
}

#[test]
fn routes_that_cannot_load_name_the_route_and_never_the_key() {
    let d = tmp("bad");
    let short = d.join("short");
    std::fs::write(&short, "too-short\n").unwrap();
    let big = d.join("big");
    std::fs::write(&big, "k".repeat(5_000)).unwrap();
    #[cfg(unix)]
    let link = d.join("link");
    std::fs::write(d.join("real"), KEY).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(d.join("real"), &link).unwrap();
    let file = |p: &std::path::Path| HookConfig {
        hmac_key_file: Some(p.display().to_string()),
        ..HookConfig::default()
    };
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cases = vec![
        (HookConfig::default(), "no key"),
        (
            HookConfig {
                hmac_key_env: Some("HOOK_KEY".into()),
                hmac_key_file: Some("/x".into()),
                ..HookConfig::default()
            },
            "not both",
        ),
        (
            HookConfig {
                hmac_key_env: Some("UNSET_VAR".into()),
                ..HookConfig::default()
            },
            "not set",
        ),
        (file(&short), "shorter"),
        (file(&big), "larger"),
        (file(&d.join("missing")), "does not exist"),
        (
            HookConfig {
                insecure_loopback: Some(true),
                ..HookConfig::default()
            },
            "loopback",
        ),
        (
            HookConfig {
                hmac_key_env: Some("HOOK_KEY".into()),
                rate_per_minute: Some(601),
                ..HookConfig::default()
            },
            "rate_per_minute",
        ),
        (
            HookConfig {
                hmac_key_env: Some("HOOK_KEY".into()),
                max_body_bytes: Some(MAX_BODY + 1),
                ..HookConfig::default()
            },
            "max_body_bytes",
        ),
    ];
    #[cfg(unix)]
    cases.push((file(&link), "cannot be read"));
    for (h, want) in cases {
        let e = load(&one(h), false, &env).unwrap_err();
        assert!(e.contains("`gh`") && e.contains(want), "{want}: {e}");
        assert!(!e.contains(KEY), "{e}");
    }
    let bad_name: BTreeMap<String, HookConfig> = [("Bad/Name".to_string(), HookConfig::default())]
        .into_iter()
        .collect();
    assert!(load(&bad_name, true, &env).unwrap_err().contains("name"));
}

#[test]
fn an_insecure_route_loads_only_on_a_loopback_bind() {
    let open = one(HookConfig {
        insecure_loopback: Some(true),
        ..HookConfig::default()
    });
    assert!(load(&open, true, &env).unwrap()["gh"].key().is_none());
    assert!(load(&open, false, &env).is_err());
}

/// #582 part 2: the action keys are compiled with the route; a bad one
/// stops the server like a missing key. Writes are off by default.
#[test]
fn the_action_keys_load_or_name_the_route() {
    let base = || HookConfig {
        hmac_key_env: Some("HOOK_KEY".into()),
        ..HookConfig::default()
    };
    let ok = load(
        &one(HookConfig {
            cron_job: Some("pr-review".into()),
            events: Some(vec!["pull_request".into()]),
            template: Some("PR {number}".into()),
            filter: Some(tole_cli::hook_filter::FilterConfig {
                path: Some("action".into()),
                equals: Some("opened".into()),
                ..Default::default()
            }),
            ..base()
        }),
        false,
        &env,
    )
    .unwrap();
    let r = &ok["gh"];
    assert!(r.filter.is_some() && r.template.is_some() && !r.allow_writes);
    for (h, want) in [
        (
            HookConfig {
                cron_job: Some("bad job".into()),
                ..base()
            },
            "cron_job",
        ),
        (
            HookConfig {
                events: Some(vec!["a b".into()]),
                ..base()
            },
            "event",
        ),
        (
            HookConfig {
                template: Some("{".into()),
                ..base()
            },
            "template",
        ),
        (
            HookConfig {
                filter: Some(tole_cli::hook_filter::FilterConfig::default()),
                ..base()
            },
            "filter",
        ),
    ] {
        let e = load(&one(h), false, &env).unwrap_err();
        assert!(e.contains("`gh`") && e.contains(want), "{want}: {e}");
    }
}

#[test]
fn a_key_file_drops_one_trailing_newline() {
    let d = tmp("file");
    let p = d.join("key");
    std::fs::write(&p, format!("{KEY}\r\n")).unwrap();
    let r = load(
        &one(HookConfig {
            hmac_key_file: Some(p.display().to_string()),
            ..HookConfig::default()
        }),
        false,
        &env,
    )
    .unwrap();
    assert_eq!(r["gh"].key(), Some(KEY.as_bytes()));
}
