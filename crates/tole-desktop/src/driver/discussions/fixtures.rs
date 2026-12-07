//! What the tests of the discussions driver share: answers built from the
//! serve's own JSON, and the engine on a clock the test moves by hand.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tole_client::{
    Discussion, DiscussionEstimate, DiscussionList, DiscussionResumed, DiscussionStarted,
    DiscussionStopped, Error, Profiles,
};
use tole_desktop_model::discussions::{DiscussionId, DiscussionsView, StartRequest};
use tole_desktop_model::Load;

use super::engine::{Act, Acted, CallId, Effect, Engine, Input, Now, Out, ReadJob};
use super::store::Store;

pub(super) const T0: u64 = 1_700_000_000_500;
pub(super) const REFRESH: Duration = Duration::from_secs(15);

pub(super) fn id(s: &str) -> DiscussionId {
    DiscussionId::new(s).expect("a discussion id")
}

pub(super) fn io_error() -> Error {
    crate::driver::fake::refused()
}

pub(super) fn status_error(status: u16, message: &str) -> Error {
    Error::Status {
        status,
        message: message.to_owned(),
        body: serde_json::Value::Null,
    }
}

/// `(id, status)` per row; the question names the id.
pub(super) fn list_of(rows: &[(&str, &str)]) -> DiscussionList {
    serde_json::from_value(json!({
        "discussions": rows.iter().map(|(id, status)| json!({
            "id": id, "status": status, "question": format!("question of {id}"),
            "rounds": 1, "tokens_used": 100, "budget": 60000,
        })).collect::<Vec<_>>(),
    }))
    .expect("a list")
}

/// One discussion as `GET /discussions/{id}` gives it.
pub(super) fn detail_of(id: &str, status: &str, state: &str) -> Discussion {
    serde_json::from_value(json!({
        "id": id, "status": status, "question": format!("question of {id}"),
        "criteria": ["names one"], "participants": ["planner"], "budget": 60000,
        "max_rounds": 4, "tokens_used": 100, "open_calls": 0, "state": state,
        "rounds": [{"round": 1, "speakers": ["planner"], "tokens": 100, "retries": 0,
                    "charged": [], "summary": {"kind": "verbatim", "speakers": ["planner"]}}],
        "outcome": null,
    }))
    .expect("a discussion")
}

pub(super) fn profiles_of(names: &[&str]) -> Profiles {
    serde_json::from_value(json!({
        "profiles": names.iter().map(|n| json!({"name": n, "persona": "A helper"})).collect::<Vec<_>>(),
    }))
    .expect("profiles")
}

#[allow(dead_code)]
pub(super) fn estimate_reply() -> DiscussionEstimate {
    serde_json::from_value(json!({
        "plan": "At most 8 calls", "advice": ["Keep it short"], "participants": ["planner"],
        "max_rounds": 4, "max_calls": 8, "budget_tokens": 60000,
        "round_floor_tokens": 5000, "files": [],
    }))
    .expect("an estimate")
}

#[allow(dead_code)]
pub(super) fn started_reply(id: &str) -> DiscussionStarted {
    serde_json::from_value(json!({
        "id": id, "status": "open", "plan": "At most 8 calls", "advice": [],
    }))
    .expect("a start")
}

#[allow(dead_code)]
pub(super) fn stopped_reply(id: &str) -> DiscussionStopped {
    serde_json::from_value(json!({
        "id": id, "outcome": "closed (escalate: stopped)", "state": "closed",
    }))
    .expect("a stop")
}

#[allow(dead_code)]
pub(super) fn resumed_reply(id: &str) -> DiscussionResumed {
    serde_json::from_value(json!({"id": id, "status": "open"})).expect("a resume")
}

pub(super) fn request(id: Option<&str>) -> StartRequest {
    StartRequest {
        question: "Which layout?".into(),
        criteria: vec!["names one".into()],
        participants: vec!["planner".into()],
        budget_tokens: 60_000,
        max_rounds: 4,
        id: id.map(str::to_owned),
    }
}

/// The read of this kind the output asks for, if any.
pub(super) fn read_of(out: &Out, want: &ReadJob) -> Option<CallId> {
    out.effects.iter().find_map(|e| match e {
        Effect::Read(id, job) if job == want => Some(*id),
        _ => None,
    })
}

pub(super) fn list_call(out: &Out) -> Option<CallId> {
    read_of(out, &ReadJob::List)
}

pub(super) fn profiles_call(out: &Out) -> Option<CallId> {
    read_of(out, &ReadJob::Profiles)
}

pub(super) fn detail_call(out: &Out, of: &str) -> Option<CallId> {
    read_of(out, &ReadJob::Detail(id(of)))
}

pub(super) fn probe_call(out: &Out, of: &str) -> Option<CallId> {
    read_of(out, &ReadJob::Probe(id(of)))
}

/// Every probe the output asks for.
pub(super) fn probes_of(out: &Out) -> Vec<(CallId, String)> {
    out.effects
        .iter()
        .filter_map(|e| match e {
            Effect::Read(id, ReadJob::Probe(d)) => Some((*id, d.as_str().to_owned())),
            _ => None,
        })
        .collect()
}

/// The owner's call the output asks for, if any.
pub(super) fn act_of(out: &Out) -> Option<(CallId, Act)> {
    out.effects.iter().find_map(|e| match e {
        Effect::Act(id, act) => Some((*id, act.clone())),
        _ => None,
    })
}

/// An engine, its store and the time the test says it is.
pub(super) struct T {
    pub e: Engine,
    pub store: Arc<Store>,
    pub now: Now,
}

impl T {
    pub(super) fn new() -> T {
        let store = Arc::new(Store::default());
        T {
            e: Engine::new(Arc::clone(&store), REFRESH),
            store,
            now: Now {
                wall: T0,
                mono: 1_000,
            },
        }
    }

    /// Started, the list answered with `rows` and the helpers with `planner`;
    /// the probes the list asked for answered too (each open row `running`
    /// unless `interrupted` names it).
    pub(super) fn known(rows: &[(&str, &str)], interrupted: &[&str]) -> T {
        let mut t = T::new();
        let out = t.start();
        // The first probe is asked for in the output of the list's answer.
        let first = t.step(Input::List(
            list_call(&out).expect("the first call"),
            Ok(list_of(rows)),
        ));
        t.step(Input::Profiles(
            profiles_call(&out).expect("the helpers"),
            Ok(profiles_of(&["planner", "skeptic"])),
        ));
        t.answer_probes(first, rows, interrupted);
        assert_eq!(t.view().list.load, Load::Ready);
        t
    }

    /// Answer the probes one after another, moving time for the pace between
    /// them, until every open row has been read.
    pub(super) fn answer_probes(
        &mut self,
        mut out: Out,
        rows: &[(&str, &str)],
        interrupted: &[&str],
    ) {
        loop {
            let next = probes_of(&out).into_iter().next().or_else(|| {
                (self.view().list.unread_open() > 0)
                    .then(|| self.next(2_000, |o| probes_of(o).into_iter().next()))
                    .flatten()
                    .map(|(probe, _)| probe)
            });
            let Some((call, of)) = next else { break };
            let status = rows
                .iter()
                .find(|(i, _)| *i == of)
                .map_or("open", |(_, s)| *s);
            let state = if interrupted.contains(&of.as_str()) {
                "interrupted"
            } else {
                "running"
            };
            out = self.step(Input::Probe(
                call,
                id(&of),
                Ok(detail_of(&of, status, state)),
            ));
        }
    }

    pub(super) fn start(&mut self) -> Out {
        self.e.start(self.now)
    }

    pub(super) fn step(&mut self, input: Input) -> Out {
        self.e.step(input, self.now)
    }

    /// Both readings move by `ms`, then the engine hears a tick.
    pub(super) fn after(&mut self, ms: u64) -> Out {
        self.now.wall += ms;
        self.now.mono += ms;
        self.step(Input::Tick)
    }

    /// The wall clock alone moves (the machine slept, the clock was set).
    pub(super) fn jump(&mut self, ms: u64) -> Out {
        self.now.wall += ms;
        self.step(Input::Tick)
    }

    /// Move time in quarter seconds until `find` accepts an output, at most
    /// `ms`; what it found and the time it took.
    pub(super) fn next<R>(
        &mut self,
        ms: u64,
        find: impl Fn(&Out) -> Option<R>,
    ) -> Option<(R, u64)> {
        let mut spent = 0;
        while spent < ms {
            spent += 250;
            if let Some(r) = find(&self.after(250)) {
                return Some((r, spent));
            }
        }
        None
    }

    /// As [`next`](Self::next), answering the list calls made on the way with
    /// `rows` (a list that is never answered goes stale, which is another test).
    pub(super) fn next_answering<R>(
        &mut self,
        ms: u64,
        rows: &[(&str, &str)],
        find: impl Fn(&Out) -> Option<R>,
    ) -> Option<(R, u64)> {
        let mut spent = 0;
        while spent < ms {
            spent += 250;
            let mut out = self.after(250);
            if let Some(call) = list_call(&out) {
                let more = self.step(Input::List(call, Ok(list_of(rows))));
                out.effects.extend(more.effects);
            }
            if let Some(r) = find(&out) {
                return Some((r, spent));
            }
        }
        None
    }

    pub(super) fn view(&self) -> DiscussionsView {
        self.store.view()
    }

    /// The owner opens `of`; the first read is answered with `state`.
    pub(super) fn open(&mut self, of: &str, status: &str, state: &str) -> CallId {
        let out = self.step(Input::Select(Some(id(of))));
        let call = detail_call(&out, of).expect("a read of the open discussion");
        self.step(Input::Detail(
            call,
            id(of),
            Ok(detail_of(of, status, state)),
        ));
        call
    }

    pub(super) fn acted(&mut self, call: CallId, acted: Acted) -> Out {
        self.step(Input::Acted(call, acted))
    }
}
