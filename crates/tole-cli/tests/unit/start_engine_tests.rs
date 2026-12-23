//! `tole discuss start --parallel` and `--allow-web` (#902): the switches, the
//! plan, and what a continuation inherits.

use super::*;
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

    let next = crate::discuss::note::prepare("pick-db", "more", &e).unwrap();
    let st = DiscussionLog::at(&dir, &next.id).unwrap().state().unwrap();
    let c = st.contract.unwrap();
    assert!(c.parallel);
    assert_eq!(c.web_searches, 3);
}
