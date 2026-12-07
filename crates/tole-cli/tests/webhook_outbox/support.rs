//! Helpers of the webhook outbox tests.
#![allow(unused_imports)]
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::collections::{btree_map, BTreeMap};
use std::time::Duration;
use tole_cli::webhook_out::outbox::*;
use tole_cli::webhook_out::KeySource;
use tole_cli::webhook_out::{event::MAX_BODY, Destination, Event};
use tole_core::web::AddrPolicy;

pub const NOW: i64 = 1_795_000_000;

pub fn opts(now: i64) -> FoldOptions {
    FoldOptions {
        now,
        max_lease_ahead: 10 + 5 + SKEW_SECS,
    }
}

pub fn dest(events: &[Event]) -> Destination {
    Destination {
        key: KeySource::Env("K".into()),
        url: "https://example.com/hook".into(),
        events: events.iter().copied().collect::<BTreeSet<_>>(),
        policy: AddrPolicy::default(),
        allow_agent_jobs: false,
        timeout: Duration::from_secs(10),
    }
}

pub fn body(dest: &str, id: &str, ty: &str, at: i64) -> String {
    format!(r#"{{"v":1,"id":"{id}","type":"{ty}","destination":"{dest}","at":{at},"data":{{}}}}"#)
}

pub fn file(lines: &[Line]) -> Vec<u8> {
    lines.iter().flat_map(|l| encode(l).unwrap()).collect()
}

pub fn folded(bytes: &[u8], now: i64) -> Fold {
    let mut f = Fold::default();
    let n = f.feed(bytes, 0, opts(now));
    assert_eq!(n, bytes.len(), "every byte was complete lines");
    f
}

pub fn enq(d: &str, id: &str, at: i64) -> Line {
    Line::enqueue(d, id, &body(d, id, "cron_run_finished", at), at)
}
