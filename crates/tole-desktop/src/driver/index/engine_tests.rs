//! The engine's rules, one input at a time, with no thread and no clock: what
//! it asks for first, how it paces and retries, when it takes rows back and
//! which answers it ignores.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::Duration;

use tole_desktop_model::{IndexLoad, IndexRead};

use super::engine::Input;
use super::fixtures::{load_of, read, refused, T};

#[test]
fn start_asks_for_the_list_at_once_and_nothing_is_known() {
    let mut t = T::new();
    let out = t.start();
    assert!(load_of(&out).is_some());
    let v = t.view();
    assert_eq!(v.index.load(), IndexLoad::Unknown);
    assert!(!v.index.has_rows(), "unknown is not an empty list");
    assert!(v.feed.loading);
}

#[test]
fn the_answer_makes_the_list_known_and_frees_the_slot() {
    let mut t = T::new();
    let out = t.start();
    let out = t.step(Input::Loaded(load_of(&out).unwrap(), read(3)));
    assert!(out.changed);
    let v = t.view();
    assert_eq!(v.index.load(), IndexLoad::Ready);
    assert_eq!(v.index.rows().len(), 3);
    assert!(!v.feed.loading);
}

#[test]
fn an_answer_the_serve_gave_in_part_is_partial_with_its_rows() {
    let mut t = T::new();
    let out = t.start();
    let part = IndexRead {
        more: true,
        ..read(2).unwrap()
    };
    t.step(Input::Loaded(load_of(&out).unwrap(), Ok(part)));
    let v = t.view();
    assert_eq!(v.index.load(), IndexLoad::Partial);
    assert_eq!(v.index.rows().len(), 2);
}

#[test]
fn a_failed_load_reads_unreachable_and_is_retried_with_a_growing_wait_for_ever() {
    let mut t = T::new();
    let out = t.start();
    let mut id = load_of(&out).unwrap();
    // 1 s, 2 s, 4 s, 8 s, 16 s, then 30 s for as long as it fails.
    for (n, wait) in [1, 2, 4, 8, 16, 30, 30, 30].into_iter().enumerate() {
        t.step(Input::Loaded(id, Err(refused())));
        let v = t.view();
        assert_eq!(v.feed.failures, n as u32 + 1);
        assert_eq!(v.index.load(), IndexLoad::Unreachable);
        assert!(!v.index.has_rows());
        let (next, spent) = t.next_load(40_000).expect("a retry");
        assert_eq!(spent, wait * 1_000, "retry {n}");
        id = next;
    }
    t.step(Input::Loaded(id, read(1)));
    let v = t.view();
    assert_eq!((v.feed.failures, v.index.load()), (0, IndexLoad::Ready));
}

#[test]
fn a_failed_refresh_takes_the_rows_back_and_never_shows_the_old_list() {
    let mut t = T::known();
    let (id, _) = t.next_load(31_000).expect("the refresh");
    let v = t.view();
    assert!(v.feed.loading);
    assert_eq!(v.index.rows().len(), 2, "the rows stay while a load is out");
    t.step(Input::Loaded(id, Err(refused())));
    let v = t.view();
    assert_eq!(v.index.load(), IndexLoad::Unreachable);
    assert!(v.index.rows().is_empty());
}

#[test]
fn a_refresh_comes_on_the_slow_timer_from_the_last_answer() {
    let mut t = T::known();
    assert!(t.next_load(29_750).is_none(), "not before");
    assert!(t.after(250).effects.len() == 1, "30 s after the answer");
}

#[test]
fn the_pace_is_one_load_a_second_whatever_asks() {
    let mut t = T::known();
    let out = t.step(Input::Refresh);
    assert!(load_of(&out).is_none(), "the answer came as the call began");
    let (_, spent) = t.next_load(2_000).expect("the refresh");
    assert_eq!(spent, 1_000, "one second after the last start");
}

#[test]
fn the_owner_refresh_is_one_more_load_however_often_pressed_and_not_one_in_flight() {
    let mut t = T::known();
    let (id, _) = t.next_load(31_000).expect("the timer");
    for _ in 0..10 {
        t.step(Input::Refresh);
    }
    assert!(t.next_load(5_000).is_none(), "one at a time");
    let out = t.step(Input::Loaded(id, read(2)));
    let second = load_of(&out).expect("one more follows the answer");
    t.step(Input::Loaded(second, read(2)));
    assert!(t.next_load(29_000).is_none(), "ten presses are one load");
}

#[test]
fn rows_older_than_twice_the_refresh_read_unknown_and_a_late_answer_restores_them() {
    let mut t = T::known();
    let (id, _) = t.next_load(31_000).expect("the refresh");
    t.after(29_000);
    assert_eq!(t.view().index.rows().len(), 2, "60 s after: still shown");
    t.after(2_000);
    let v = t.view();
    assert_eq!(v.index.load(), IndexLoad::Unknown, "too old to show");
    assert!(!v.index.has_rows());
    assert!(v.feed.loading, "the call is still awaited");
    t.step(Input::Loaded(id, read(4)));
    assert_eq!(t.view().index.rows().len(), 4);
}

#[test]
fn a_suspend_takes_the_rows_back_and_ignores_the_load_that_was_out() {
    let mut t = T::known();
    let (id, _) = t.next_load(31_000).expect("the refresh");
    t.now.mono += 1_000;
    let out = t.jump(3_600_000);
    assert!(out.changed);
    assert_eq!(t.view().index.load(), IndexLoad::Unknown);
    let out = t.step(Input::Loaded(id, read(9)));
    assert!(!t.view().index.has_rows(), "the old answer is ignored");
    let fresh = load_of(&out)
        .or_else(|| t.next_load(2_000).map(|(i, _)| i))
        .expect("a load after the sleep");
    t.step(Input::Loaded(fresh, read(1)));
    assert_eq!(t.view().index.rows().len(), 1);
}

#[test]
fn a_wall_clock_set_back_or_a_small_step_is_not_a_loss() {
    let mut t = T::known();
    t.now.wall -= 3_600_000;
    t.step(Input::Tick);
    assert!(t.view().index.has_rows());
    t.jump(4_000);
    assert!(t.view().index.has_rows());
    t.jump(6_000);
    assert!(!t.view().index.has_rows(), "6 s ahead is a sleep");
}

#[test]
fn a_repeated_or_stranger_answer_frees_nothing_and_changes_nothing() {
    let mut t = T::known();
    let (first, _) = t.next_load(31_000).expect("the refresh");
    t.step(Input::Loaded(first, read(2)));
    let (second, _) = t.next_load(31_000).expect("the next");
    let before = t.view();
    let out = t.step(Input::Loaded(first, read(7)));
    assert!(!out.changed);
    assert_eq!(t.view(), before);
    assert!(t.view().feed.loading, "the slot is still taken");
    t.step(Input::Loaded(second, read(3)));
    assert_eq!(t.view().index.rows().len(), 3);
}

#[test]
fn a_thrown_away_state_is_loaded_again_and_nothing_is_known_meanwhile() {
    let mut t = T::known();
    let store = Arc::clone(&t.store);
    let died = catch_unwind(AssertUnwindSafe(|| {
        let _held = store.lock();
        panic!("a panic while the lock is held");
    }));
    assert!(died.is_err());
    assert!(!t.view().index.has_rows());
    let out = t.after(1_000);
    assert!(out.changed && load_of(&out).is_some());
}

#[test]
fn a_thread_that_died_ends_the_driver() {
    let mut t = T::known();
    assert!(t.step(Input::ThreadFailed).fatal);
}

#[test]
fn the_age_limit_is_twice_the_configured_refresh_not_the_default() {
    // 5 s refresh: the rows are good for 10 s from the answer, and no longer.
    let mut t = T::with_refresh(Duration::from_secs(5));
    let out = t.start();
    t.step(Input::Loaded(load_of(&out).unwrap(), read(1)));
    // The timer load starts at 5 s and is held out (never answered).
    let (_, spent) = t.next_load(6_000).expect("the timer");
    assert_eq!(spent, 5_000, "the timer follows the configured refresh");
    assert!(t.view().feed.loading);
    t.after(5_000);
    assert!(t.view().index.has_rows(), "10 s old is still good");
    t.after(250);
    let v = t.view();
    assert!(!v.index.has_rows(), "past 10 s the rows are taken back");
    assert_eq!(v.index.load(), IndexLoad::Unknown);
}

#[test]
fn a_clock_step_with_nothing_shown_keeps_a_failed_list_unreachable_and_loads_again() {
    // A list that is Unreachable has no rows to take back: a sleep does not
    // turn it into Unknown, and a load is wanted.
    let mut t = T::new();
    let out = t.start();
    t.step(Input::Loaded(load_of(&out).unwrap(), Err(refused())));
    assert_eq!(t.view().index.load(), IndexLoad::Unreachable);
    t.now.wall += 3_600_000;
    t.step(Input::Tick);
    assert_eq!(t.view().index.load(), IndexLoad::Unreachable);
    assert!(t.next_load(2_000).is_some(), "it tries again");
}

#[test]
fn the_loader_is_told_which_load_to_go_on_with_and_a_dropped_one_is_not_it() {
    let mut t = T::new();
    let out = t.start();
    let first = load_of(&out).unwrap();
    assert!(t.store.trusts(first.number()), "the load that was started");
    // The machine slept while it was out: it is dropped, and a new one wanted.
    t.jump(10_000);
    assert!(!t.store.trusts(first.number()), "dropped: stop reading");
    // Its answer frees the slot; the next load is the one that is trusted.
    t.step(Input::Loaded(first, read(1)));
    let (second, _) = t.next_load(3_000).expect("a new load");
    assert!(t.store.trusts(second.number()));
    assert!(!t.store.trusts(first.number()));
    // Answered: nothing is out that is trusted.
    t.step(Input::Loaded(second, read(1)));
    assert!(!t.store.trusts(second.number()));
}
