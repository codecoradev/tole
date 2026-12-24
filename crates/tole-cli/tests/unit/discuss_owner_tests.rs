use super::*;

/// A discussion that a `stop` is closing counts as running, so a `resume`
/// or a second `stop` that arrives meanwhile is refused instead of driving
/// the same ledger next to it.
#[test]
fn a_stop_that_closes_a_discussion_holds_it_as_running() {
    let owner = Owner::default();
    assert!(!owner.running("d-1"));
    let first = owner.claim("d-1").expect("nobody drives it yet");
    assert!(owner.running("d-1"), "the closing stop is the driver");
    assert!(owner.claim("d-1").is_none(), "a second driver is refused");
    assert_eq!(owner.state("d-1", false), "running");
    // Another discussion is not affected.
    assert!(owner.claim("d-2").is_some());
    drop(first);
    assert!(!owner.running("d-1"));
    assert_eq!(owner.state("d-1", false), "interrupted");
    assert!(owner.claim("d-1").is_some(), "free again once it ended");
}

/// The thread of a running discussion marks it as ended when its work
/// returns and when it panics, so the owner never reads a dead thread as a
/// running discussion.
#[test]
fn a_discussion_thread_that_panics_is_not_left_running() {
    for panics in [false, true] {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let handle = std::thread::spawn(move || {
            run_to_end(flag, || {
                if panics {
                    panic!("the driver failed");
                }
            });
        });
        assert_eq!(handle.join().is_err(), panics);
        assert!(done.load(Ordering::SeqCst), "panics={panics}");
    }
}

/// A panic while closing must not leave the discussion running forever.
#[test]
fn a_claim_is_released_when_the_closing_panics() {
    let owner = Owner::default();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _driving = owner.claim("d-3").unwrap();
        panic!("the close failed");
    }));
    assert!(r.is_err());
    assert!(!owner.running("d-3"));
}

/// Two threads asking at once: exactly one gets the discussion.
#[test]
fn two_claims_at_once_give_the_discussion_to_one() {
    let owner = Arc::new(Owner::default());
    let barrier = Arc::new(std::sync::Barrier::new(8));
    let wins: usize = (0..8)
        .map(|_| {
            let (owner, barrier) = (Arc::clone(&owner), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                let claim = owner.claim("d-4");
                let won = claim.is_some();
                // Hold it until every thread has asked.
                barrier.wait();
                drop(claim);
                usize::from(won)
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap())
        .sum();
    assert_eq!(wins, 1);
}
