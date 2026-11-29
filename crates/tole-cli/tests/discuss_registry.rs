//! #994, review round 1: a discussion that a session's `discuss` tool starts is
//! running for the owner's routes (`discuss::owner::Owner`, the one `tole serve`
//! asks) for as long as its thread lives, and is no longer running when that
//! thread ends, a panic of the driver included.
//!
//! The provider is a factory that waits for a gate and then panics, so the test
//! sees the discussion running first and the panic path after.

#![cfg(feature = "shell-tools")]

use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tole_cli::delegate::{Delegator, Setup};
use tole_cli::discuss::owner::Owner;
use tole_cli::discuss_tool::{DiscussHost, DiscussTool};
use tole_cli::discussion_host::Factory;
use tole_core::provider::Provider;
use tole_core::secrets::SecretSet;
use tole_core::tool::Tool;

mod common;
use common::TestDir;

fn host(root: &Path, data: &Path, gate: Arc<AtomicBool>) -> Arc<DiscussHost> {
    let cfg = tole_cli::config::parse(
        "[delegation]\ngoal_budget = 100000\n[profiles.coder]\n[profiles.ops]\n",
        Path::new("user.toml"),
    )
    .unwrap();
    let setup = Setup {
        cfg,
        data_dir: Some(data.to_path_buf()),
        ..Setup::default()
    };
    let delegator = Arc::new(
        Delegator::for_session(
            "/bin/true".into(),
            root.to_path_buf(),
            false,
            vec![],
            setup,
            &|_| None,
        )
        .expect("a delegation host"),
    );
    let make: Factory = Arc::new(move |_: Option<&str>, _: &str| -> Box<dyn Provider> {
        while !gate.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the provider failed (a test of the discussion's panic path)");
    });
    DiscussHost::new(
        delegator,
        data.join("discussions"),
        SecretSet::default(),
        make,
    )
}

#[test]
fn a_discussion_a_session_starts_is_running_until_its_thread_ends_even_by_a_panic() {
    let dir = TestDir::new("tole-discuss-registry");
    let (root, data) = (dir.join("work"), dir.join("data"));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let gate = Arc::new(AtomicBool::new(false));
    // Opens the gate if an assertion fails, so the thread cannot outlive the
    // directory it writes to.
    struct Open(Arc<AtomicBool>);
    impl Drop for Open {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let _open = Open(gate.clone());
    let tool = DiscussTool(host(&root, &data, gate.clone()));
    let started = tool
        .execute(json!({
            "question": "Which database?",
            "criteria": ["a choice is named"],
            "participants": ["coder", "ops"],
            "budget_tokens": 50_000,
            "max_rounds": 2,
        }))
        .unwrap();
    let id = started["discussion"].as_str().unwrap().to_string();

    // The owner's routes see it as running, and cannot drive it a second time.
    let owner = Owner::default();
    assert!(owner.running(&id), "{started}");
    assert_eq!(owner.state(&id, false), "running");

    // The driver panics; the discussion is not left running for the life of the
    // process (a resume would answer 409 forever).
    gate.store(true, Ordering::SeqCst);
    common::wait_for(common::WAIT, "the discussion's thread to end", || {
        (!owner.running(&id)).then_some(())
    });
    assert_eq!(owner.state(&id, false), "interrupted");
}
