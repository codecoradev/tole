//! The rules of the reads: when each is asked for, what an answer does and what
//! a loss of knowledge does. No thread, no clock but the one the test moves.

use tole_desktop_model::discussions::{Group, Liveness};
use tole_desktop_model::{Badge, Load};

use tole_desktop_model::discussions::CallResult;

use super::engine::{Act, Acted, Input, STALE};
use super::fixtures::*;

const OPEN: &str = "open";
const DONE: &str = "closed (report)";

#[test]
fn the_list_and_the_helpers_are_asked_for_at_once_and_nothing_is_known_before_the_answer() {
    let mut t = T::new();
    let out = t.start();
    let list = list_call(&out).expect("the list at once");
    let helpers = profiles_call(&out).expect("the helpers at once");
    assert_eq!(out.effects.len(), 2, "nothing else: no discussion is open");
    let v = t.view();
    assert_eq!(
        (v.list.load.clone(), v.helpers.load.clone()),
        (Load::Loading, Load::Loading)
    );
    assert_eq!(
        v.list.needs_you(),
        Badge::Unknown,
        "no number before an answer"
    );

    let out = t.step(Input::List(list, Ok(list_of(&[("a", DONE)]))));
    assert!(out.changed && out.effects.is_empty());
    t.step(Input::Profiles(helpers, Ok(profiles_of(&["planner"]))));
    let v = t.view();
    assert_eq!((v.list.load.clone(), v.list.rows.len()), (Load::Ready, 1));
    assert_eq!(v.helpers.helpers.len(), 1);
    assert_eq!(v.list.needs_you(), Badge::Count(0));
}

#[test]
fn open_rows_are_read_one_at_a_time_and_the_count_waits_for_all_of_them() {
    let rows = [("a", OPEN), ("b", OPEN), ("c", DONE)];
    let mut t = T::new();
    let out = t.start();
    let out = t.step(Input::List(list_call(&out).unwrap(), Ok(list_of(&rows))));
    let first = probes_of(&out);
    assert_eq!(first.len(), 1, "one probe at a time");
    assert_eq!(first[0].1, "a");
    assert_eq!(t.view().list.needs_you(), Badge::Unknown);

    let out = t.step(Input::Probe(
        first[0].0,
        id("a"),
        Ok(detail_of("a", OPEN, "running")),
    ));
    assert!(probes_of(&out).is_empty(), "paced: not the same second");
    let (next, waited) = t
        .next(2_000, |o| probes_of(o).into_iter().next())
        .expect("the next probe");
    assert_eq!(waited, 1_000, "one a second, like every route");
    let second = [next];
    assert_eq!(second[0].1, "b", "a closed row is not read");
    assert_eq!(
        t.view().list.needs_you(),
        Badge::Unknown,
        "one is still unread"
    );

    let out = t.step(Input::Probe(
        second[0].0,
        id("b"),
        Ok(detail_of("b", OPEN, "interrupted")),
    ));
    assert!(probes_of(&out).is_empty());
    let v = t.view();
    assert_eq!(v.list.needs_you(), Badge::Count(1));
    let waiting: Vec<_> = v
        .list
        .rows_in(Group::NeedsYou)
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(waiting, ["b"]);
    assert_eq!(v.list.rows[0].live, Some(Liveness::Running));
}

#[test]
fn a_failed_probe_leaves_the_count_unknown_and_is_tried_again_with_the_next_list() {
    let mut t = T::new();
    let out = t.start();
    let out = t.step(Input::List(
        list_call(&out).unwrap(),
        Ok(list_of(&[("a", OPEN)])),
    ));
    let (call, _) = probes_of(&out).remove(0);
    let out = t.step(Input::Probe(call, id("a"), Err(io_error())));
    assert!(probes_of(&out).is_empty(), "not retried in a loop");
    assert_eq!(
        t.view().list.needs_you(),
        Badge::Unknown,
        "never a zero in its place"
    );

    let (list, _) = t.next(20_000, list_call).expect("the list is read again");
    let out = t.step(Input::List(list, Ok(list_of(&[("a", OPEN)]))));
    let (call, of) = probes_of(&out).remove(0);
    assert_eq!(of, "a");
    t.step(Input::Probe(
        call,
        id("a"),
        Ok(detail_of("a", OPEN, "interrupted")),
    ));
    assert_eq!(t.view().list.needs_you(), Badge::Count(1));
}

#[test]
fn the_rows_a_count_is_given_for_are_the_rows_one_round_reads_within_the_minute() {
    use tole_desktop_model::discussions::MAX_COUNTED_OPEN;
    // A round of N probes at one a second lasts N seconds: the model's cap on
    // counted open rows is the most that fits the minute the rounds start at.
    let round = u64::try_from(MAX_COUNTED_OPEN).unwrap() * super::engine::PROBE_PACE.as_secs();
    assert!(
        round <= super::engine::REPROBE_EVERY.as_secs(),
        "{MAX_COUNTED_OPEN} rows take {round} s a round"
    );
    assert!(
        round + super::engine::PROBE_PACE.as_secs() > super::engine::REPROBE_EVERY.as_secs(),
        "the cap is the largest that holds"
    );
}

#[test]
fn open_rows_are_read_again_every_minute_for_whether_they_run() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    assert_eq!(t.view().list.needs_you(), Badge::Count(0));
    let (probe, waited) = t
        .next_answering(70_000, &[("a", OPEN)], |o| probes_of(o).into_iter().next())
        .expect("a second round");
    assert_eq!((probe.1.as_str(), waited), ("a", 60_000));
    t.step(Input::Probe(
        probe.0,
        id("a"),
        Ok(detail_of("a", OPEN, "interrupted")),
    ));
    assert_eq!(
        t.view().list.needs_you(),
        Badge::Count(1),
        "a discussion whose server died shows up without being opened"
    );
}

#[test]
fn every_open_row_is_read_and_read_again_so_the_count_is_never_a_stale_guess() {
    let names: Vec<String> = (0..15).map(|i| format!("d{i}")).collect();
    let rows: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), OPEN)).collect();
    let mut t = T::new();
    let out = t.start();
    let first = t.step(Input::List(list_call(&out).unwrap(), Ok(list_of(&rows))));
    t.answer_probes(first, &rows, &["d14"]);
    assert_eq!(t.view().list.unread_open(), 0, "all fifteen were read");
    assert_eq!(t.view().list.needs_you(), Badge::Count(1));
    // A minute on, the round covers every row, the last too: d14 runs now.
    let (mut next, _) = t
        .next_answering(70_000, &rows, |o| probes_of(o).into_iter().next())
        .expect("a second round");
    let mut asked = Vec::new();
    loop {
        asked.push(next.1.clone());
        let answer = detail_of(&next.1, OPEN, "running");
        t.step(Input::Probe(next.0, id(&next.1), Ok(answer)));
        match t.next(1_500, |o| probes_of(o).into_iter().next()) {
            Some((more, _)) => next = more,
            None => break,
        }
    }
    assert_eq!(asked, names, "every open row, in order, once");
    assert_eq!(t.view().list.needs_you(), Badge::Count(0));
}

#[test]
fn a_probe_that_names_another_discussion_leaves_the_row_unread() {
    let mut t = T::known(&[("a", OPEN), ("b", OPEN)], &[]);
    let out = t.step(Input::Refresh);
    let call = probe_call(&out, "a").or_else(|| t.next(2_000, |o| probe_call(o, "a")).map(|x| x.0));
    t.step(Input::Probe(
        call.unwrap(),
        id("a"),
        Ok(detail_of("b", OPEN, "interrupted")),
    ));
    let v = t.view();
    assert_eq!(v.list.rows[0].live, None, "its old reading is not trusted");
    assert_eq!(
        v.list.rows[1].live,
        Some(Liveness::Running),
        "b is untouched"
    );
    assert_eq!(v.list.needs_you(), Badge::Unknown);
}

#[test]
fn a_probe_that_was_out_during_a_stop_is_not_trusted_and_keeps_the_one_slot() {
    let mut t = T::known(&[("a", OPEN)], &[]);
    t.open("a", OPEN, "running");
    let out = t.step(Input::Refresh);
    let stale =
        probe_call(&out, "a").or_else(|| t.next(2_000, |o| probe_call(o, "a")).map(|x| x.0));
    let stale = stale.expect("a probe was out");
    let out = t.step(Input::Do(Act::Stop(id("a"))));
    let (call, _) = act_of(&out).expect("the stop goes out");
    t.acted(call, Acted::Stopped(id("a"), CallResult::Done(())));
    // The old probe still holds the slot: no second probe is asked for while
    // it runs, however long it takes (one call out at a time).
    assert!(
        t.next(5_000, |o| probes_of(o).into_iter().next()).is_none(),
        "no probe beside the one that is out"
    );
    // Its answer may have read before the change: it is dropped, and the slot
    // it held is free for the stopped discussion, read first.
    let out = t.step(Input::Probe(
        stale,
        id("a"),
        Ok(detail_of("a", OPEN, "interrupted")),
    ));
    let v = t.view();
    assert_eq!(v.list.rows[0].live, Some(Liveness::Running), "dropped");
    assert_eq!(v.shown_report().expect("a report").live, Liveness::Running);
    let (_, read) = probes_of(&out)
        .into_iter()
        .next()
        .expect("read again, first");
    assert_eq!(read, "a");
}

#[test]
fn the_list_is_read_again_after_the_refresh_interval_and_not_before() {
    let mut t = T::known(&[("a", DONE)], &[]);
    let (_, waited) = t.next(60_000, list_call).expect("a refresh");
    assert_eq!(waited, 15_000);
    assert_eq!(
        t.view().list.load,
        Load::Ready,
        "a refresh in flight keeps the rows"
    );
}

#[test]
fn an_owner_refresh_skips_the_wait_but_not_the_pace_of_one_call_a_second() {
    let mut t = T::known(&[("a", DONE)], &[]);
    t.after(500);
    let out = t.step(Input::Refresh);
    assert!(
        list_call(&out).is_none(),
        "the last call began half a second ago"
    );
    let out = t.after(500);
    assert!(list_call(&out).is_some());
    assert!(profiles_call(&out).is_some(), "the helpers too");
    let more = t.step(Input::Refresh);
    assert!(
        list_call(&more).is_none(),
        "one call is out: it does not count"
    );
}

#[test]
fn a_failed_first_load_retries_with_a_growing_wait_and_never_gives_up() {
    let mut t = T::new();
    let mut call = list_call(&t.start()).expect("first");
    let mut waits = Vec::new();
    for _ in 0..8 {
        t.step(Input::List(call, Err(io_error())));
        let v = t.view();
        assert!(matches!(v.list.load, Load::Failed(_)) && v.list.rows.is_empty());
        let (next, waited) = t.next(60_000, list_call).expect("a retry");
        waits.push(waited / 1_000);
        call = next;
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
    t.step(Input::List(call, Ok(list_of(&[("a", DONE)]))));
    assert_eq!(t.view().list.load, Load::Ready);
}

#[test]
fn rows_that_were_not_refreshed_in_time_stay_marked_failed() {
    let mut t = T::known(&[("a", DONE)], &[]);
    t.next(16_000, list_call)
        .expect("a refresh whose answer never comes");
    t.after(14_000);
    assert_eq!(
        t.view().list.load,
        Load::Ready,
        "not yet twice the interval"
    );
    t.after(1_250);
    let v = t.view();
    assert_eq!(v.list.load, Load::Failed(STALE.to_owned()));
    assert_eq!(v.list.rows.len(), 1, "the rows stay, marked");
    assert_eq!(
        v.list.needs_you(),
        Badge::Unknown,
        "a count of old rows is not given"
    );
}

#[test]
fn a_machine_that_slept_loses_what_it_knew_and_reads_again() {
    let mut t = T::known(&[("a", DONE)], &[]);
    t.jump(3_600_000);
    assert!(matches!(t.view().list.load, Load::Failed(_)));
    let (call, _) = t.next(2_000, list_call).expect("a new read");
    t.step(Input::List(call, Ok(list_of(&[("a", DONE)]))));
    assert_eq!(t.view().list.load, Load::Ready);
}

#[test]
fn an_answer_of_a_read_that_was_dropped_changes_nothing() {
    let mut t = T::known(&[("a", DONE)], &[]);
    let (old, _) = t.next(16_000, list_call).expect("a refresh");
    t.jump(3_600_000);
    assert!(matches!(t.view().list.load, Load::Failed(_)));
    t.step(Input::List(old, Ok(list_of(&[("zzz", DONE)]))));
    let v = t.view();
    assert_eq!(
        v.list.rows[0].id.as_str(),
        "a",
        "the old answer is not applied"
    );
    assert!(matches!(v.list.load, Load::Failed(_)));
}

#[test]
fn a_poisoned_state_is_thrown_away_and_read_again() {
    let mut t = T::known(&[("a", DONE)], &[]);
    let store = std::sync::Arc::clone(&t.store);
    let _ = std::thread::spawn(move || {
        let _guard = store.lock();
        panic!("a thread died holding the state");
    })
    .join();
    let out = t.after(0);
    assert!(out.changed);
    let v = t.view();
    assert!(
        v.list.rows.is_empty() && v.list.load != Load::Ready,
        "not a stale list"
    );
    assert!(t.next(2_000, list_call).is_some(), "it asks again");
}
