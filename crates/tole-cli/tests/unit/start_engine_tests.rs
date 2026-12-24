//! `tole discuss start --parallel` and `--allow-web` (#902): the switches, the
//! plan, and what a continuation inherits.

use super::*;
use crate::discuss::note;
use crate::discuss::web::{searches, switch, Web, NO_SEARCH};

struct NoSearch;

impl tole_core::tool::Tool for NoSearch {
    fn name(&self) -> &str {
        "web_search"
    }
    fn risk(&self) -> tole_core::tool::Risk {
        tole_core::tool::Risk::ReadOnly
    }
    fn execute(&self, _: serde_json::Value) -> Result<serde_json::Value, String> {
        Ok(serde_json::json!({"results": []}))
    }
}

fn web(make: Factory) -> Option<Web> {
    Some(Web {
        search: Arc::new(NoSearch),
        make,
    })
}

#[test]
fn the_switches_are_off_unless_the_flag_or_the_variable_is_set() {
    let var = |v: Option<&'static str>| move |_: &str| v.map(str::to_string);
    for (flag, v, want) in [
        (false, None, Some(false)),
        (true, None, Some(true)),
        (false, Some("1"), Some(true)),
        (false, Some("true"), Some(true)),
        (false, Some("0"), Some(false)),
        (true, Some("0"), Some(true)),
        (false, Some(""), Some(false)),
        (false, Some("yes please"), None),
    ] {
        assert_eq!(switch("X", flag, &var(v)).ok(), want, "{flag} {v:?}");
    }
    let off = var(None);
    assert_eq!(searches(false, None, &off), Ok(0));
    assert_eq!(searches(true, None, &off), Ok(10));
    assert_eq!(searches(true, Some(3), &off), Ok(3));
    assert_eq!(searches(false, Some(3), &var(Some("1"))), Ok(3));
    assert!(searches(false, Some(3), &off).is_err());
    assert!(searches(true, Some(0), &off).is_err());
}

/// The owner allows searches from this text: it lists all that the model that
/// writes a query has read.
fn names_what_a_query_can_carry(plan: &str) {
    for read in [
        "the question",
        "the criteria",
        "the background files",
        "its persona",
        "your notes",
        "the earlier discussion's summary",
        "the previous round",
        "its own last turn",
        "its earlier search results",
    ] {
        assert!(plan.contains(read), "{read}: {plan}");
    }
}

#[test]
fn the_plan_names_the_engine_and_the_web_and_a_default_one_does_not() {
    let (dir, cfg) = (tmp("eng-plan"), config());
    let (calls, make) = factory(10, agreeable());
    let mut e = env(&dir, &cfg, Arc::clone(&make));
    let plain = plan(&args(100_000), &e).unwrap();
    assert!(
        !plain.contains("Engine") && !plain.contains("Web:"),
        "{plain}"
    );
    assert!(plain.contains("up to 12 model calls"), "{plain}");

    let a = StartArgs {
        parallel: true,
        web_searches: 5,
        ..args(100_000)
    };
    assert_eq!(plan(&a, &e).unwrap_err(), NO_SEARCH);
    assert_eq!(start(&a, &e).unwrap_err(), NO_SEARCH);
    e.web = web(make);
    let text = plan(&a, &e).unwrap();
    assert!(text.contains("Engine: parallel"), "{text}");
    assert!(text.contains("may make 5 searches"), "{text}");
    names_what_a_query_can_carry(&text);
    assert!(text.contains("up to 28 model calls"), "{text}");
    assert!(calls.lock().unwrap().is_empty() && !dir.join("pick-db.jsonl").exists());

    let tooled = StartArgs {
        parallel: true,
        ..tool_args()
    };
    assert!(plan(&tooled, &e).unwrap_err().contains("helper tools"));
}

/// The mode is the contract's: a resume and a continuation run it, and a
/// continuation gives nobody more searches than were left.
#[test]
fn a_continuation_keeps_the_engine_and_only_the_searches_that_are_left() {
    let (dir, cfg) = (tmp("eng-note"), config());
    let (_, make) = factory(100, agreeable());
    let mut e = env(&dir, &cfg, Arc::clone(&make));
    e.web = web(make);
    let a = StartArgs {
        parallel: true,
        web_searches: 5,
        ..args(100_000)
    };
    let ready = begin(&a, &e).unwrap();
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    for who in ["ops", "ops", "coder"] {
        l.reserve_search(1, who, 1).unwrap().unwrap();
    }
    drop(ready);
    resume("pick-db", &e).unwrap();
    let shown = show(&dir, Some("pick-db"), false, &SecretSet::default()).unwrap();
    assert!(shown.contains("engine: parallel"), "{shown}");
    assert!(
        shown.contains("web searches: 3 used, 5 allowed per participant"),
        "{shown}"
    );

    let next = note::prepare("pick-db", "more", &e).unwrap();
    let st = DiscussionLog::at(&dir, &next.id).unwrap().state().unwrap();
    let c = st.contract.unwrap();
    assert!(c.parallel);
    assert_eq!(c.web_searches, 3);
}

/// In the only round, a search was answered and the call after it failed: that
/// participant read no note, so the round could only escalate.
#[test]
fn a_last_round_that_only_searched_so_far_takes_no_note() {
    let (dir, cfg) = (tmp("eng-note-last"), config());
    let calls = AtomicUsize::new(0);
    let answer: Answer = Arc::new(move |_, _| match calls.fetch_add(1, Ordering::SeqCst) {
        0 => Ok(ProviderOutput::ToolCall {
            tool: "web_search".into(),
            input: serde_json::json!({"query": "prices"}),
        }),
        _ => Err("connection refused".into()),
    });
    let (_, make) = factory(100, answer);
    let mut e = env(&dir, &cfg, Arc::clone(&make));
    e.web = web(make);
    let a = StartArgs {
        web_searches: 2,
        max_rounds: Some(1),
        ..args(100_000)
    };
    assert!(start(&a, &e).is_err(), "the call after the search fails");
    let path = dir.join("pick-db.jsonl");
    let before = std::fs::read(&path).unwrap();
    let st = DiscussionLog::at(&dir, "pick-db").unwrap().state().unwrap();
    assert!(st.contributions.is_empty() && st.searches("coder") == 1);

    let (_, make) = factory(100, agreeable());
    let mut e = env(&dir, &cfg, Arc::clone(&make));
    e.web = web(make);
    for err in [
        note::plan("pick-db", "a", &e).err(),
        note::resume("pick-db", "a", &e).err(),
    ] {
        let err = err.expect("refused");
        assert!(err.contains("is in its last round (1 of 1)"), "{err}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // Without a note the round goes on and reports.
    resume("pick-db", &e).unwrap();
    let st = DiscussionLog::at(&dir, "pick-db").unwrap().state().unwrap();
    assert_eq!(st.closed.unwrap().0, Gate::Report);
}

/// The plan of a note says what a query can carry out of the discussion, and
/// how many searches there still are for whom.
#[test]
fn the_plan_of_a_note_names_the_engine_and_the_searches_that_are_left() {
    let (dir, cfg) = (tmp("eng-note-plan"), config());
    let (_, make) = factory(100, agreeable());
    let mut e = env(&dir, &cfg, Arc::clone(&make));
    e.web = web(make);
    let a = StartArgs {
        parallel: true,
        web_searches: 3,
        ..args(100_000)
    };
    drop(begin(&a, &e).unwrap());
    let l = DiscussionLog::at(&dir, "pick-db").unwrap();
    let search = |who: &str| l.reserve_search(1, who, 1).unwrap().unwrap();
    search("ops");
    let has = |plan: &str, left: &str| {
        assert!(plan.contains("Engine: parallel"), "{plan}");
        assert!(plan.contains(left), "{plan}");
        assert!(plan.contains("end up in a query"), "{plan}");
        names_what_a_query_can_carry(plan);
    };
    has(
        &note::plan("pick-db", "a", &e).unwrap(),
        "backend: coder 3, ops 2;",
    );
    resume("pick-db", &e).unwrap();
    let plan = note::plan("pick-db", "a", &e).unwrap();
    has(&plan, "backend: coder 2, ops 2;");
    // The floor holds the tool definitions the round reserves.
    let floor: u64 = plan.split("reserves at least ").nth(1).unwrap()[..4]
        .parse()
        .unwrap();
    note::resume("pick-db", "a", &e).unwrap();
    let st = DiscussionLog::at(&dir, "pick-db-n2")
        .unwrap()
        .state()
        .unwrap();
    let asked: u64 = st.reservations.values().map(|r| r.tokens).sum();
    assert!((floor..floor + 150).contains(&asked), "{floor} {asked}");

    // Nothing is left, and a discussion without the web says nothing.
    let id = "spent";
    let one = StartArgs {
        id: Some(id.into()),
        web_searches: 1,
        ..args(100_000)
    };
    drop(begin(&one, &e).unwrap());
    let l = DiscussionLog::at(&dir, id).unwrap();
    l.reserve_search(1, "ops", 1).unwrap().unwrap();
    l.stop(2).unwrap();
    l.close("stopped", 3).unwrap();
    let plan = note::plan(id, "a", &e).unwrap();
    assert!(plan.contains("Web: no searches are left."), "{plan}");
    let plain = StartArgs {
        id: Some("plain".into()),
        ..args(100_000)
    };
    drop(begin(&plain, &e).unwrap());
    let plan = note::plan("plain", "a", &e).unwrap();
    assert!(
        !plan.contains("Web:") && !plan.contains("Engine:"),
        "{plan}"
    );
}
