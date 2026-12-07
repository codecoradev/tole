//! #1037: the owner's AI service key against the REAL `tole serve` binary.
//!
//! The desktop (`tole-desktop`, a thin client that never depends on this crate)
//! starts the serve with `TOLE_BASE_URL`, `TOLE_MODEL` and `TOLE_API_KEY` in the
//! child's environment. What a unit test cannot show is that the real serve
//! takes them from there, and that it has none once the desktop starts it
//! without. `GET /models` says which model the serve was configured with
//! (`default`), which proves the environment arrived and costs nothing; it does
//! not prove a service accepts the key, and the desktop never says it does.

#![cfg(all(feature = "shell-tools", unix))]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tole_desktop::supervisor::provider::{AiService, Secret, ENV_API_KEY, ENV_BASE_URL, ENV_MODEL};
use tole_desktop::supervisor::{sys, Config, ProviderEnv, ServeState, Supervisor};

mod common;
use common::{write_executable, TestDir};

const KEY: &str = "sk-e2e-Zx9Qw7Er5Ty3Ui1Op";
const WAIT: Duration = Duration::from_secs(30);

/// One turn at the environment of this test process: every test of this file
/// takes it, so none runs while another changes the environment.
static ENV_TURN: Mutex<()> = Mutex::new(());

/// The turn, with the provider variables of the developer's shell taken out of
/// this process (the serve inherits what this process has, plus what the
/// desktop gives it).
///
/// `std::env::remove_var` is a safe function on this workspace's edition (2021)
/// and sound here only because every test of this file holds the turn.
/// TODO(edition 2024): `remove_var` is `unsafe` there: move to a child that
/// does not inherit the three names (the wrapper script cannot tell an
/// exported value from the desktop's, so it needs the process environment
/// itself to be clean) and delete this mutation.
fn env_turn() -> MutexGuard<'static, ()> {
    let turn = ENV_TURN.lock().unwrap_or_else(|p| p.into_inner());
    for name in [ENV_API_KEY, ENV_BASE_URL, ENV_MODEL] {
        std::env::remove_var(name);
    }
    turn
}

#[test]
fn the_variable_names_are_the_ones_tole_reads() {
    let _turn = env_turn();
    assert_eq!(ENV_BASE_URL, tole_core::provider::openai::ENV_BASE_URL);
    assert_eq!(ENV_MODEL, tole_core::provider::openai::ENV_MODEL);
    assert_eq!(ENV_API_KEY, tole_core::provider::openai::ENV_API_KEY);
}

/// Ends the serve of the test when the test ends, however it ends: a failed
/// assertion must not leave a `tole serve` alive holding the (fake) key.
struct Reaper(PathBuf);

impl Drop for Reaper {
    fn drop(&mut self) {
        if let Some(pid) = sys::socket_owner_pid(&self.0) {
            let _ = sys::kill(pid);
        }
    }
}

#[cfg(target_os = "linux")]
fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

fn provider() -> Arc<ProviderEnv> {
    let service = AiService::another("http://127.0.0.1:9/v1", Some("e2e-model")).unwrap();
    Arc::new(ProviderEnv::new(&service, Secret::new(KEY)))
}

#[test]
fn the_serve_takes_the_key_from_its_environment_and_has_none_after_remove() {
    // The turn first: nothing else of this file runs while the environment is
    // changed, and a provider exported in the shell that runs `cargo test`
    // must not reach the serve.
    let _turn = env_turn();
    let dir = TestDir::in_system_temp("ak");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(dir.join("ws")).unwrap();
    // Hermetic like desktop_supervisor.rs, and no provider of its own: the
    // only provider the serve can have is the one the desktop gives it (the
    // three variables were removed from this process above, so they are in the
    // serve's environment only when the desktop puts them there).
    let wrapper = dir.join("tole");
    write_executable(
        &wrapper,
        format!(
            "#!/bin/sh\n\
             export HOME='{home}' CODECORA_HOME='{home}' PATH='{path}'\n\
             unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME TOLE_SERVE_TOKEN \
             OPENAI_API_KEY OPENAI_BASE_URL OPENAI_MODEL TOLE_MODELS\n\
             exec '{tole}' \"$@\"\n",
            home = home.display(),
            path = common::path_without_sibling_binaries().to_string_lossy(),
            tole = env!("CARGO_BIN_EXE_tole"),
        ),
    );
    let mut cfg = Config::new(dir.join("ws"), dir.join("run"));
    cfg.binary = Some(wrapper);
    cfg.startup_timeout = WAIT;
    cfg.launch_wait = WAIT;
    cfg.stop_timeout = Duration::from_secs(10);
    cfg.poll_interval = Duration::from_millis(25);
    cfg.provider = Some(provider());
    let socket = cfg.socket();
    // Declared after `dir`, so it runs before the directory is removed, and
    // before `sup` is dropped.
    let _reaper = Reaper(socket.clone());

    let sup = Supervisor::launch(cfg);
    let running = |sup: &Supervisor| matches!(sup.state(), ServeState::Running { .. });
    assert!(running(&sup), "{:?}", sup.state());
    let default = |sup: &Supervisor| sup.client().unwrap().models().unwrap().default;
    assert_eq!(default(&sup).as_deref(), Some("e2e-model"));

    // Not in the arguments of the serve. In its environment it is, by design;
    // that is read where the system allows this user to (`tole` marks itself
    // non-dumpable, so an unprivileged user usually cannot), and then it must
    // be exactly what the desktop gave.
    let pid = sys::socket_owner_pid(&socket).expect("a serve listens");
    #[cfg(target_os = "linux")]
    {
        let has = contains;
        // The wrapper `exec`s `tole`, so this pid is the serve itself.
        assert!(!has(
            &std::fs::read(format!("/proc/{pid}/cmdline")).unwrap(),
            KEY
        ));
        if let Ok(environ) = std::fs::read(format!("/proc/{pid}/environ")) {
            assert!(has(&environ, &format!("{ENV_API_KEY}={KEY}\0")));
            assert!(has(&environ, &format!("{ENV_MODEL}=e2e-model\0")));
        }
    }
    let _ = pid;

    // "Remove my key": the serve starts again with nothing and has no default.
    sup.set_provider(None).unwrap();
    assert!(running(&sup), "{:?}", sup.state());
    assert_eq!(default(&sup), None, "the serve kept the key");
    #[cfg(target_os = "linux")]
    {
        let pid = sys::socket_owner_pid(&socket).expect("a serve listens");
        if let Ok(environ) = std::fs::read(format!("/proc/{pid}/environ")) {
            assert!(!contains(&environ, KEY) && !contains(&environ, "TOLE_API_KEY="));
        }
    }

    // And with a key again.
    sup.set_provider(Some(provider())).unwrap();
    assert!(running(&sup));
    assert_eq!(default(&sup).as_deref(), Some("e2e-model"));
    sup.quit_completely().unwrap();
}
