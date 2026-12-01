//! The soft-interrupt queue (#377): order, bounds, sharing and the notice
//! source (moved out of `src/interrupt.rs` so the crate's source only goes down,
//! #1251).

use tole_core::interrupt::{
    Interrupt, InterruptQueue, PushError, Source, MAX_PENDING, MAX_TEXT_BYTES,
};

#[test]
fn drains_in_order_and_empties() {
    let q = InterruptQueue::default();
    q.push("first", false).unwrap();
    q.push("  second  ", true).unwrap();
    assert!(q.has_urgent());
    let d = q.drain();
    assert_eq!(
        d,
        vec![
            Interrupt {
                text: "first".into(),
                urgent: false,
                source: Source::Owner,
            },
            Interrupt {
                text: "second".into(),
                urgent: true,
                source: Source::Owner,
            },
        ]
    );
    assert!(q.is_empty() && !q.has_urgent());
    assert!(q.drain().is_empty());
}

#[test]
fn a_notice_is_never_urgent_and_is_not_an_owner_message() {
    let q = InterruptQueue::default();
    q.push_notice("sibling changed a.rs").unwrap();
    assert!(!q.has_urgent() && !q.has_owner() && !q.is_empty());
    q.push("steer", false).unwrap();
    assert!(q.has_owner());
    let d = q.drain();
    assert_eq!(d[0].source, Source::Notice);
    assert!(!d[0].urgent);
    assert_eq!(d[1].source, Source::Owner);
}

#[test]
fn clones_share_the_queue() {
    let a = InterruptQueue::default();
    let b = a.clone();
    a.push("x", false).unwrap();
    assert_eq!(b.drain().len(), 1);
}

#[test]
fn push_is_bounded_never_truncated() {
    let q = InterruptQueue::default();
    assert_eq!(q.push("   ", false), Err(PushError::Empty));
    assert_eq!(
        q.push(&"x".repeat(MAX_TEXT_BYTES + 1), false),
        Err(PushError::TooLong)
    );
    for _ in 0..MAX_PENDING {
        q.push("m", false).unwrap();
    }
    assert_eq!(q.push("m", false), Err(PushError::Full));
    assert_eq!(q.drain().len(), MAX_PENDING);
}
