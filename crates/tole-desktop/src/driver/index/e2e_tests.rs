//! The driver end to end: real threads, the real model, a scripted [`FakeApi`]
//! and a [`ManualClock`], so no socket and no real sleep. Waits are on
//! conditions (a call arrived, the view changed), bounded in real time only so
//! that a broken driver fails a test instead of hanging it.

use std::time::Duration;

use tole_desktop_model::IndexLoad;

use super::fixtures::{page, page_of, refused, session};
use super::rig::{known, Rig};
use super::MIN_REFRESH;
use crate::driver::fake::FakeApi;

#[test]
fn the_list_is_unknown_until_the_answer_arrives() {
    let api = FakeApi::new();
    let gate = api.gate_index();
    let rig = Rig::start(api.clone());
    api.wait_index(1);
    let v = rig.handle.snapshot();
    assert_eq!(v.index.load(), IndexLoad::Unknown);
    assert!(!v.index.has_rows(), "not an empty list");
    assert!(v.feed.loading && rig.handle.is_running());
    gate.send(Ok(page(3))).unwrap();
    let v = rig.until("known", |v| v.index.has_rows());
    assert_eq!(v.index.load(), IndexLoad::Ready);
    assert_eq!(v.index.rows().len(), 3);
    assert_eq!(v.index.rows()[0].id, "s0", "the serve's order");
    assert!(!v.feed.loading);
}

#[test]
fn a_failed_first_load_reads_unreachable_and_the_retry_makes_it_known() {
    let api = FakeApi::new();
    api.reply_index(Err(refused()));
    api.reply_index(Ok(page(2)));
    let rig = Rig::start(api.clone());
    let v = rig.until("unreachable", |v| v.index.load() == IndexLoad::Unreachable);
    assert!(!v.index.has_rows());
    assert_eq!(v.feed.failures, 1);
    rig.tick();
    api.wait_index(2);
    let v = rig.until("known", |v| v.index.has_rows());
    assert_eq!((v.index.rows().len(), v.feed.failures), (2, 0));
}

#[test]
fn the_pages_are_followed_with_their_cursor_and_joined_in_order() {
    let api = FakeApi::new();
    api.reply_index(Ok(page_of(vec![session("a", 3)], Some("c1"))));
    api.reply_index(Ok(page_of(vec![session("b", 2)], Some("c2"))));
    api.reply_index(Ok(page_of(vec![session("c", 1)], None)));
    let rig = Rig::start(api.clone());
    let v = rig.until("three rows", |v| v.index.rows().len() == 3);
    let ids: Vec<_> = v.index.rows().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"]);
    assert_eq!(v.index.load(), IndexLoad::Ready);
    assert_eq!(
        api.index_calls(),
        [None, Some("c1".to_owned()), Some("c2".to_owned())]
    );
}

#[test]
fn a_later_page_that_fails_leaves_a_partial_list_never_an_invented_rest() {
    let api = FakeApi::new();
    api.reply_index(Ok(page_of(vec![session("a", 3)], Some("c1"))));
    api.reply_index(Err(refused()));
    let rig = Rig::start(api.clone());
    let v = rig.until("partial", |v| v.index.has_rows());
    assert_eq!(v.index.load(), IndexLoad::Partial);
    assert_eq!(v.index.rows().len(), 1);
    assert_eq!(v.feed.failures, 0, "the load itself was answered");
}

#[test]
fn a_list_the_serve_cut_is_partial() {
    let api = FakeApi::new();
    let mut p = page(2);
    p.scan_truncated = true;
    api.reply_index(Ok(p));
    let rig = Rig::start(api);
    let v = rig.until("known", |v| v.index.has_rows());
    assert_eq!(v.index.load(), IndexLoad::Partial);
}

#[test]
fn ids_outside_the_serves_charset_never_become_rows() {
    let api = FakeApi::new();
    let rows = vec![
        session("good", 5),
        session("a b", 4),
        session("../x", 3),
        session("", 2),
        session(&"z".repeat(65), 1),
    ];
    api.reply_index(Ok(page_of(rows, None)));
    let rig = Rig::start(api);
    let v = rig.until("known", |v| v.index.has_rows());
    let ids: Vec<_> = v.index.rows().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["good"]);
    assert_eq!(v.index.load(), IndexLoad::Partial, "the refusals are said");
}

#[test]
fn the_owner_can_refresh_and_the_new_answer_replaces_the_old() {
    let (api, rig) = known(2);
    api.reply_index(Ok(page(5)));
    rig.handle.refresh().unwrap();
    rig.tick();
    api.wait_index(2);
    rig.until("replaced", |v| v.index.rows().len() == 5);
}

#[test]
fn a_slow_timer_refreshes_and_the_rows_stay_while_the_call_is_out() {
    let (api, rig) = known(2);
    let gate = api.gate_index();
    rig.advance(Duration::from_secs(29));
    assert_eq!(api.index_calls().len(), 1, "not before the interval");
    rig.advance(Duration::from_secs(1));
    api.wait_index(2);
    let v = rig.until("a call is out", |v| v.feed.loading);
    assert_eq!(v.index.rows().len(), 2, "the rows are not hidden");
    gate.send(Ok(page(4))).unwrap();
    rig.until("landed", |v| v.index.rows().len() == 4);
}

#[test]
fn a_failed_refresh_takes_the_rows_back() {
    let (api, rig) = known(2);
    api.reply_index(Err(refused()));
    rig.handle.refresh().unwrap();
    rig.tick();
    let v = rig.until("unreachable", |v| v.index.load() == IndexLoad::Unreachable);
    assert!(v.index.rows().is_empty());
}

#[test]
fn a_panic_in_a_call_is_that_calls_failure_and_the_driver_goes_on() {
    let api = FakeApi::new();
    api.panic_index();
    api.reply_index(Ok(page(1)));
    let rig = Rig::start(api.clone());
    rig.until("failed", |v| v.index.load() == IndexLoad::Unreachable);
    assert!(rig.handle.is_running());
    rig.tick();
    rig.until("known", |v| v.index.has_rows());
}

#[test]
fn after_shutdown_the_list_is_unknown_and_commands_are_refused() {
    let (_api, mut rig) = known(2);
    let handle = rig.handle.clone();
    let report = rig.driver.take().unwrap().shutdown(Duration::from_secs(5));
    assert_eq!(report.detached, 0);
    assert!(!handle.is_running());
    let v = handle.snapshot();
    assert_eq!(v.index.load(), IndexLoad::Unknown);
    assert!(!v.index.has_rows());
    assert!(handle.refresh().is_err());
}

#[test]
fn a_refresh_below_the_minimum_is_raised_to_it() {
    let api = FakeApi::new();
    api.reply_index(Ok(page(2)));
    let rig = Rig::with_refresh(api.clone(), Duration::from_secs(1));
    rig.until("known", |v| v.index.has_rows());
    api.reply_index(Ok(page(3)));
    rig.advance(MIN_REFRESH - Duration::from_secs(1));
    assert_eq!(api.index_calls().len(), 1, "1 s was raised to the minimum");
    rig.advance(Duration::from_secs(1));
    api.wait_index(2);
    rig.until("refreshed", |v| v.index.rows().len() == 3);
}
