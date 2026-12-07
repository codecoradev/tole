//! Connect, check and disconnect over an in-memory keychain and a scripted
//! serve.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tole_client::Models;
use tole_desktop_model::{key_ref, AiSetup};

use super::flow::{check, connect, disconnect, Disconnected, ServeHost};
use super::keychain::NoKeychain;
use super::tests::{key, openrouter, Host, Shared};
use super::AiKey;
use crate::supervisor::{ProviderEnv, StopError};

#[test]
fn connect_saves_restarts_with_the_key_and_ends_unknown_when_only_the_serve_answered() {
    let (ai, store) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    let setup = connect(&ai, &host, openrouter(), key()).unwrap();
    assert_eq!(
        setup,
        AiSetup::Unknown,
        "the serve cannot say the key works"
    );
    assert_eq!(ai.setup(), Some(AiSetup::Unknown));
    assert!(store.has(&key_ref()));
    let started = host.started_with.lock().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].as_ref().unwrap().model(), "openai/gpt-4o-mini");
}

fn fresh() -> (AiKey, Shared) {
    let store = Shared::default();
    (AiKey::new(store.clone()), store)
}

#[test]
fn a_serve_that_does_not_use_the_saved_model_or_cannot_be_read_leaves_the_key_saved() {
    for default in [None, Some("some-other-model")] {
        let (ai, _) = fresh();
        let host = Host::answering(default);
        assert_eq!(
            connect(&ai, &host, openrouter(), key()).unwrap(),
            AiSetup::Saved
        );
    }
    let (ai, _) = fresh();
    let host = Host::default(); // answers nothing
    assert_eq!(
        connect(&ai, &host, openrouter(), key()).unwrap(),
        AiSetup::Saved
    );

    let (ai, _) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    *host.refuse_restart.lock().unwrap() = true;
    assert_eq!(
        connect(&ai, &host, openrouter(), key()).unwrap(),
        AiSetup::Saved
    );
}

#[test]
fn a_failed_read_of_the_serve_never_becomes_a_refusal_or_a_working_key() {
    // A read that failed is what the supervisor's client reports for a
    // status of the SERVE (a 401 for the desktop's own credential, a 5xx, a
    // timeout) as well as for a serve that is not there: `None`. However the
    // check is repeated, it can end only `Saved` (not shown to work) and never
    // `Refused`, `Unreachable` or `Works`.
    let (ai, _) = fresh();
    let host = Host::default();
    connect(&ai, &host, openrouter(), key()).unwrap();
    for _ in 0..3 {
        let state = check(&ai, &host).expect("a key is saved");
        assert_eq!(state, AiSetup::Saved);
        assert_eq!(ai.setup(), Some(AiSetup::Saved));
    }
    // And a read that does answer can end `Unknown` at most.
    *host.models.lock().unwrap() = Some(Models {
        models: vec!["openai/gpt-4o-mini".into(), "401".into()],
        default: Some("openai/gpt-4o-mini".into()),
    });
    assert_eq!(check(&ai, &host), Some(AiSetup::Unknown));
    assert_ne!(ai.setup(), Some(AiSetup::Works));
}

#[test]
fn a_check_with_no_saved_key_asks_nothing_of_the_serve() {
    let (ai, _) = fresh();
    ai.load().unwrap();
    let host = Host::answering(Some("x"));
    assert_eq!(check(&ai, &host), Some(AiSetup::NotSet));
    assert_eq!(host.calls(), 0);
}

#[test]
fn a_check_before_the_keychain_was_read_says_nothing_is_known_and_not_that_no_key_is_saved() {
    let host = Host::answering(Some("x"));
    // Never read.
    let (ai, _) = fresh();
    assert_eq!(check(&ai, &host), None);
    // A keychain that cannot be read at all.
    let ai = AiKey::new(NoKeychain);
    assert!(ai.load().is_err());
    assert_eq!(check(&ai, &host), None);
    assert_eq!(host.calls(), 0);
}

#[test]
fn disconnect_removes_the_key_and_restarts_the_serve_without_it() {
    let (ai, store) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    connect(&ai, &host, openrouter(), key()).unwrap();
    let done = disconnect(&ai, &host).unwrap();
    assert_eq!(done, Disconnected::Done);
    assert_eq!(done.setup(), AiSetup::NotSet);
    assert_eq!(done.words(), None);
    assert!(store.items.lock().unwrap().is_empty());
    let started = host.started_with.lock().unwrap();
    assert_eq!(started.len(), 2);
    assert!(started[1].is_none(), "restarted with no provider");
    drop(started);
    // A later check has no key to start a serve with.
    assert_eq!(check(&ai, &host), Some(AiSetup::NotSet));
    assert_eq!(host.calls(), 2);
}

#[test]
fn a_disconnect_that_cannot_stop_the_serve_says_the_key_may_still_be_in_use() {
    let (ai, store) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    connect(&ai, &host, openrouter(), key()).unwrap();
    *host.refuse_restart.lock().unwrap() = true;
    let done = disconnect(&ai, &host).unwrap();
    assert_eq!(
        done,
        Disconnected::ServeNotRestarted(StopError::StillRunning)
    );
    // The keychain is empty and the window says no key is saved ...
    assert!(store.items.lock().unwrap().is_empty());
    assert_eq!(ai.setup(), Some(AiSetup::NotSet));
    assert!(ai.provider().is_none());
    // ... but the owner is also told that the running Tole may still use it.
    let words = done.words().expect("a warning");
    assert_eq!(words, tole_desktop_model::strings::ai::KEY_STILL_IN_USE);
    assert!(words.contains("may still be using it"));
}

#[test]
fn a_failed_remove_leaves_the_serve_alone() {
    let (ai, store) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    connect(&ai, &host, openrouter(), key()).unwrap();
    store
        .fail_delete
        .lock()
        .unwrap()
        .push(key_ref().as_str().into());
    assert!(disconnect(&ai, &host).is_err());
    assert_eq!(host.calls(), 1, "no restart without the key");
    assert_eq!(ai.setup(), Some(AiSetup::Unknown), "what was known stays");
}

/// A serve whose first restart stops half way (inside the supervisor) until a
/// second one has been asked for, or 400 ms have passed. What it ends with is
/// the provider of the LAST restart to finish, as in a supervisor that takes
/// the calls one after the other.
///
/// This is a probabilistic witness of the interleaving, not the proof: with the
/// operation lock held the second call can never come, so the wait always runs
/// its 400 ms (it only costs time), and a machine so slow that the second call
/// starts after them would pass without the lock too. The proof that the lock
/// is held for the whole of each operation is
/// `every_restart_a_flow_asks_for_happens_with_the_operation_lock_held`.
struct GatedHost {
    started: Mutex<Option<Option<Arc<ProviderEnv>>>>,
    calls: AtomicUsize,
    entered: (Mutex<bool>, Condvar),
    second: (Mutex<bool>, Condvar),
}

impl GatedHost {
    fn new() -> GatedHost {
        GatedHost {
            started: Mutex::new(None),
            calls: AtomicUsize::new(0),
            entered: (Mutex::new(false), Condvar::new()),
            second: (Mutex::new(false), Condvar::new()),
        }
    }
    fn now(&self) -> Option<Arc<ProviderEnv>> {
        self.started.lock().unwrap().clone().flatten()
    }
}

impl ServeHost for GatedHost {
    fn set_provider(&self, p: Option<Arc<ProviderEnv>>) -> Result<(), StopError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            *self.entered.0.lock().unwrap() = true;
            self.entered.1.notify_all();
            // Half way: wait until a second restart was asked for. Where that
            // cannot happen (the operations are taken one at a time) the wait
            // ends by itself, which only costs time.
            let (flag, wake) = &self.second;
            drop(
                wake.wait_timeout_while(flag.lock().unwrap(), Duration::from_millis(400), |s| !*s)
                    .unwrap(),
            );
        } else {
            *self.second.0.lock().unwrap() = true;
            self.second.1.notify_all();
        }
        *self.started.lock().unwrap() = Some(p);
        Ok(())
    }
    fn models(&self) -> Option<Models> {
        let p = self.now()?;
        Some(Models {
            models: vec![p.model().to_owned()],
            default: Some(p.model().to_owned()),
        })
    }
}

/// A host that notes, at each restart it is asked for, whether the operation
/// lock of the key is held (by the flow function that asked).
struct LockProbe<'a> {
    ai: &'a AiKey,
    held: Mutex<Vec<bool>>,
    inner: Host,
}

impl ServeHost for LockProbe<'_> {
    fn set_provider(&self, p: Option<Arc<ProviderEnv>>) -> Result<(), StopError> {
        self.held
            .lock()
            .unwrap()
            .push(self.ai.op.try_lock().is_err());
        self.inner.set_provider(p)
    }
    fn models(&self) -> Option<Models> {
        self.inner.models()
    }
}

#[test]
fn every_restart_a_flow_asks_for_happens_with_the_operation_lock_held() {
    // Deterministic, no threads: while a restart is asked for, no other
    // operation on the key can start, so none can change the key under it.
    let (ai, _) = fresh();
    let probe = LockProbe {
        ai: &ai,
        held: Mutex::default(),
        inner: Host::answering(Some("openai/gpt-4o-mini")),
    };
    connect(&ai, &probe, openrouter(), key()).unwrap();
    check(&ai, &probe).unwrap();
    disconnect(&ai, &probe).unwrap();
    assert_eq!(*probe.held.lock().unwrap(), [true, true, true]);
    // And the lock is free again between operations.
    assert!(ai.op.try_lock().is_ok());
}

#[test]
fn a_check_running_while_the_key_is_removed_cannot_bring_the_key_back() {
    let (ai, store) = fresh();
    ai.save(openrouter(), key()).unwrap();
    let host = GatedHost::new();
    std::thread::scope(|scope| {
        let check_thread = scope.spawn(|| check(&ai, &host));
        // The check is inside its restart with the key ...
        {
            let (flag, wake) = &host.entered;
            drop(
                wake.wait_while(flag.lock().unwrap(), |entered| !*entered)
                    .unwrap(),
            );
        }
        // ... when the owner removes the key.
        let done = disconnect(&ai, &host).unwrap();
        assert_eq!(done, Disconnected::Done);
        check_thread.join().unwrap();
    });
    assert!(
        host.now().is_none(),
        "the serve was left with a removed key"
    );
    assert!(store.items.lock().unwrap().is_empty());
    assert_eq!(ai.setup(), Some(AiSetup::NotSet));
    assert!(ai.provider().is_none());
}

#[test]
fn a_connect_that_cannot_restart_the_serve_says_the_old_key_may_still_be_in_use() {
    let (ai, _store) = fresh();
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    connect(&ai, &host, openrouter(), key()).unwrap();
    assert_eq!(ai.restart_words(), None);
    *host.refuse_restart.lock().unwrap() = true;
    connect(&ai, &host, openrouter(), key()).unwrap();
    assert_eq!(
        ai.restart_words(),
        Some(tole_desktop_model::strings::ai::KEY_NOT_YET_IN_USE)
    );
    // A later restart that works clears the warning.
    *host.refuse_restart.lock().unwrap() = false;
    check(&ai, &host).unwrap();
    assert_eq!(ai.restart_words(), None);
}
