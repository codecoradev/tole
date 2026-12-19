//! The owner's AI service key in the supervisor: where it goes when a serve is
//! started, and where it must never go. The child is a shell script that
//! records what it was given, so the tests read the real arguments and the real
//! environment of a real process.

use std::sync::Arc;

use tole_desktop_model::{AiService, ServeFailure, ServeState};

use super::fake::{spawn_guard, FakeServe, TestDir};
use super::probe::EXPECTED_PROTOCOL;
use super::process::Serve;
use super::provider::{ProviderEnv, ENV_API_KEY, ENV_BASE_URL, ENV_MODEL};
use super::tests::{config, save_token, script, wait_for, TOKEN};
use super::token::Token;
use super::{Config, StopError, Supervisor};

const KEY: &str = "sk-provider-Zx9Qw7Er5Ty3Ui1Op";

/// The turn for a test that starts a process, with the provider variables of
/// the developer's own shell taken out of this process first: the children
/// inherit the environment of this process, and a variable exported there would
/// make "no key" assertions fail looking like a leak (or hide one).
///
/// This is the ONLY place these tests change the environment of the process.
/// `std::env::remove_var` is a safe function on this workspace's edition (2021)
/// and sound here only because every test that spawns or reads the environment
/// holds `spawn_guard`, and it runs only when the developer's shell exports one
/// of the names. TODO(edition 2024): `remove_var` is `unsafe` there (and
/// unsound against a concurrent `getenv`): move this to `Command::env_remove`
/// on the child (the tests would then spawn through a helper that sets it) or
/// to a child test process, and delete this function's mutation.
fn guard() -> std::sync::MutexGuard<'static, ()> {
    let turn = spawn_guard();
    for name in [ENV_API_KEY, ENV_BASE_URL, ENV_MODEL] {
        if std::env::var_os(name).is_some() {
            std::env::remove_var(name);
        }
    }
    turn
}

fn provider(key: &str) -> Arc<ProviderEnv> {
    let service = AiService::another("https://api.example.com/v1/", Some("my-model")).unwrap();
    Arc::new(ProviderEnv::new(
        &service,
        tole_desktop_model::Secret::new(key),
    ))
}

/// A `tole` that writes `ARGS: <arguments>` and then its environment to a file
/// and exits.
fn recorder(dir: &TestDir) -> (std::path::PathBuf, std::path::PathBuf) {
    let seen = dir.path("seen");
    let bin = script(
        dir,
        "tole-recorder",
        &format!(
            "{{ echo \"ARGS: $*\"; env; }} > {}.tmp && mv {0}.tmp {0}",
            seen.display()
        ),
    );
    (bin, seen)
}

fn spawn(bin: &std::path::Path, dir: &TestDir, provider: Option<&Arc<ProviderEnv>>) -> Serve {
    let token = Token::generate().unwrap();
    let mut serve = Serve::spawn_with(bin, &dir.path("s.sock"), &dir.0, false, &token, provider)
        .expect("the script runs");
    for _ in 0..500 {
        if serve.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    serve
}

fn seen(path: &std::path::Path) -> (String, String) {
    let text = std::fs::read_to_string(path).unwrap();
    let (args, env) = text.split_once('\n').unwrap();
    (args.to_owned(), env.to_owned())
}

#[test]
fn the_key_reaches_the_childs_environment_and_nothing_else_of_it() {
    let _turn = guard();
    let dir = TestDir::new("pk1");
    let (bin, out) = recorder(&dir);
    let p = provider(KEY);
    let _ = spawn(&bin, &dir, Some(&p));
    let (args, env) = seen(&out);
    assert!(env.contains(&format!("{ENV_API_KEY}={KEY}")), "{env}");
    assert!(
        env.contains(&format!("{ENV_BASE_URL}=https://api.example.com/v1\n")),
        "{env}"
    );
    assert!(env.contains(&format!("{ENV_MODEL}=my-model\n")), "{env}");
    // Not in the arguments: they hold the socket, the credential descriptor and
    // the folder, as before.
    assert!(
        !args.contains(KEY) && !args.contains("api.example.com"),
        "{args}"
    );
    assert!(args.contains("--token-fd 0"), "{args}");
}

#[test]
fn the_key_is_not_in_the_environment_of_this_process_or_of_a_later_child() {
    let _turn = guard();
    let dir = TestDir::new("pk2");
    let (bin, out) = recorder(&dir);
    let p = provider(KEY);
    let _ = spawn(&bin, &dir, Some(&p));
    // This process never took it ...
    for name in [ENV_API_KEY, ENV_BASE_URL, ENV_MODEL] {
        assert!(std::env::var_os(name).is_none(), "{name} is set here");
    }
    // ... so a child started without it (the serve after "remove") has none.
    std::fs::remove_file(&out).unwrap();
    let _ = spawn(&bin, &dir, None);
    let (_, env) = seen(&out);
    assert!(!env.contains(KEY) && !env.contains(ENV_API_KEY), "{env}");
    assert!(!env.contains(ENV_MODEL), "{env}");
}

#[test]
fn what_the_serve_says_is_cleaned_of_the_key_before_it_is_kept() {
    let _turn = guard();
    let dir = TestDir::new("pk3");
    let bin = script(
        &dir,
        "tole",
        "echo \"the service refused $TOLE_API_KEY (again $TOLE_API_KEY)\" >&2\nexit 9",
    );
    let p = provider(KEY);
    let serve = spawn(&bin, &dir, Some(&p));
    // Until its standard error is read to the end, not for a fixed time.
    assert!(serve.wait_drained(std::time::Duration::from_secs(10)));
    let said = serve.last_lines();
    assert!(said.contains("the service refused"), "{said}");
    assert!(!said.contains(KEY) && !said.contains("Zx9Q"), "{said}");
    assert_eq!(said.matches("«key»").count(), 2, "{said}");
    // Without a key given there is nothing to cut out.
    assert_eq!(p.scrub("nothing of it here"), "nothing of it here");
}

#[test]
fn a_failed_start_says_nothing_of_the_key_in_the_state_or_the_debug_text() {
    let _turn = guard();
    let dir = TestDir::new("pk4");
    let (mut cfg, _) = config(&dir);
    cfg.binary = Some(script(
        &dir,
        "tole2",
        "echo \"boom with $TOLE_API_KEY\" >&2\nexit 7",
    ));
    cfg.provider = Some(provider(KEY));
    // The configuration prints no key.
    let shown = format!("{cfg:?}");
    assert!(
        !shown.contains(KEY) && shown.contains("redacted"),
        "{shown}"
    );
    let sup = Supervisor::launch(cfg);
    wait_for("the launch to fail", &sup, |s| {
        matches!(
            s,
            ServeState::Failed(ServeFailure::StartFailed { .. } | ServeFailure::GaveUp { .. })
        )
    });
    let state = format!("{:?}", sup.state());
    assert!(state.contains("boom with «key»"), "{state}");
    assert!(!state.contains(KEY) && !state.contains("Zx9Q"), "{state}");
}

#[test]
fn a_binary_that_cannot_run_gives_an_error_without_the_key() {
    let _turn = guard();
    let dir = TestDir::new("pk5");
    let p = provider(KEY);
    let token = Token::generate().unwrap();
    let missing = dir.path("no-such-tole");
    let err = Serve::spawn_with(
        &missing,
        &dir.path("s.sock"),
        &dir.0,
        false,
        &token,
        Some(&p),
    )
    .err()
    .expect("it cannot run");
    let shown = format!("{err} {err:?}");
    assert!(!shown.contains(KEY) && !shown.contains("Zx9Q"), "{shown}");
}

#[test]
fn set_provider_changes_what_every_later_start_gets_and_remove_takes_it_out() {
    let _turn = guard();
    let dir = TestDir::new("pk6");
    let (bin, out) = recorder(&dir);
    let (mut cfg, _): (Config, _) = config(&dir);
    cfg.binary = Some(bin);
    cfg.backoff.max_attempts = 1; // each start ends at once: do not loop
    let sup = Supervisor::launch(cfg);
    wait_for("the first start to end", &sup, |s| {
        matches!(s, ServeState::Failed(_))
    });
    let (_, env) = seen(&out);
    assert!(!env.contains(ENV_API_KEY), "{env}");

    std::fs::remove_file(&out).unwrap();
    sup.set_provider(Some(provider(KEY))).unwrap();
    wait_for("the start with the key to end", &sup, |s| {
        matches!(s, ServeState::Failed(_))
    });
    let (_, env) = seen(&out);
    assert!(env.contains(&format!("{ENV_API_KEY}={KEY}")), "{env}");

    // "Remove my key": the next start has none, and neither does a restart.
    std::fs::remove_file(&out).unwrap();
    sup.set_provider(None).unwrap();
    wait_for("the start without it to end", &sup, |s| {
        matches!(s, ServeState::Failed(_))
    });
    let (_, env) = seen(&out);
    assert!(!env.contains(KEY) && !env.contains(ENV_API_KEY), "{env}");
    std::fs::remove_file(&out).unwrap();
    sup.restart_serve();
    wait_for("the restart to end", &sup, |s| {
        matches!(s, ServeState::Failed(_))
    });
    let (_, env) = seen(&out);
    assert!(!env.contains(ENV_API_KEY), "{env}");
}

#[test]
fn a_serve_that_could_not_be_stopped_is_never_taken_for_the_one_in_use() {
    let _turn = guard();
    let dir = TestDir::new("pk7");
    let (bin, out) = recorder(&dir);
    let (mut cfg, _): (Config, _) = config(&dir);
    cfg.binary = Some(bin);
    cfg.backoff.max_attempts = 1;
    // A serve that is not a process of its own cannot be signalled (the
    // desktop never signals itself), which is a stop that fails.
    let serve = FakeServe::start(&cfg.runtime_dir, TOKEN, Some(EXPECTED_PROTOCOL), "1.0.0");
    save_token(&cfg.runtime_dir, TOKEN);
    let sup = Supervisor::launch(cfg);
    assert!(
        matches!(sup.state(), ServeState::Attached { .. }),
        "{:?}",
        sup.state()
    );

    // The owner removes (here: replaces) the key; the old serve cannot be stopped.
    let err = sup.set_provider(Some(provider(KEY))).unwrap_err();
    assert!(matches!(err, StopError::Signal(_)), "{err:?}");
    assert_eq!(sup.state(), ServeState::Failed(ServeFailure::CouldNotStop));
    // Trying again must stop it first, not attach to it as the serve in use
    // (with the environment it has, which is not the one asked for).
    sup.retry();
    assert_eq!(
        sup.state(),
        ServeState::Failed(ServeFailure::CouldNotStop),
        "attached to a serve that holds the old environment"
    );
    assert!(sup.client().is_none());

    // When the old serve is gone, the next start is the new one, with the
    // provider asked for.
    drop(serve);
    sup.retry();
    wait_for(
        "the start to end",
        &sup,
        |s| matches!(s, ServeState::Failed(f) if *f != ServeFailure::CouldNotStop),
    );
    let (_, env) = seen(&out);
    assert!(env.contains(&format!("{ENV_API_KEY}={KEY}")), "{env}");
}

#[test]
fn a_removed_key_is_not_handed_to_any_later_start_even_when_the_stop_failed() {
    let _turn = guard();
    let dir = TestDir::new("pk8");
    let (bin, out) = recorder(&dir);
    let (mut cfg, _): (Config, _) = config(&dir);
    cfg.binary = Some(bin);
    cfg.backoff.max_attempts = 1;
    cfg.provider = Some(provider(KEY));
    let serve = FakeServe::start(&cfg.runtime_dir, TOKEN, Some(EXPECTED_PROTOCOL), "1.0.0");
    save_token(&cfg.runtime_dir, TOKEN);
    let sup = Supervisor::launch(cfg);
    assert!(sup.set_provider(None).is_err());
    drop(serve);
    sup.retry();
    wait_for(
        "the start to end",
        &sup,
        |s| matches!(s, ServeState::Failed(f) if *f != ServeFailure::CouldNotStop),
    );
    let (_, env) = seen(&out);
    assert!(!env.contains(KEY) && !env.contains(ENV_API_KEY), "{env}");
}

#[test]
fn the_mark_of_a_failed_stop_is_memory_only_and_a_later_supervisor_attaches() {
    // The real limit, pinned: a supervisor built later (the desktop started
    // again) knows nothing of the stop that failed, so it attaches to the serve
    // that answers, whatever environment that serve has. The threat model and
    // desktop/README.md say so; this test keeps them true.
    let _turn = guard();
    let dir = TestDir::new("pk9");
    let (cfg, _): (Config, _) = config(&dir);
    let _serve = FakeServe::start(&cfg.runtime_dir, TOKEN, Some(EXPECTED_PROTOCOL), "1.0.0");
    save_token(&cfg.runtime_dir, TOKEN);
    let first = Supervisor::launch(cfg.clone());
    assert!(first.set_provider(None).is_err());
    assert_eq!(
        first.state(),
        ServeState::Failed(ServeFailure::CouldNotStop)
    );
    drop(first);
    let later = Supervisor::launch(cfg);
    assert!(
        matches!(later.state(), ServeState::Attached { .. }),
        "{:?}",
        later.state()
    );
}
