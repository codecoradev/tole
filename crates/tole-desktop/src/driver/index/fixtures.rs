//! What the tests of the index driver share: pages built from the server's own
//! JSON, and the engine on a clock the test moves by hand.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tole_client::{Error, SessionIndex as Page};
use tole_desktop_model::{IndexRead, RawTaskRow};

use super::engine::{Effect, Engine, Input, LoadId, Now, Out};
use super::store::Store;
use super::view::IndexView;

pub(super) const T0: u64 = 1_700_000_000_500;
pub(super) const REFRESH: Duration = Duration::from_secs(30);

pub(super) fn session(id: &str, at: u64) -> Value {
    json!({"id": id, "name": null, "folder": "/w", "lastActivity": at, "entries": 2,
           "turns": 1, "parent": null, "live": false, "busy": false})
}

pub(super) fn page_of(rows: Vec<Value>, next: Option<&str>) -> Page {
    serde_json::from_value(json!({
        "sessions": rows, "nextCursor": next, "skipped": 0, "scanTruncated": false
    }))
    .expect("an index page")
}

/// A last page of `n` sessions `s0`, `s1`, ... newest first.
pub(super) fn page(n: usize) -> Page {
    let rows = (0..n).map(|i| session(&format!("s{i}"), 1_000 - i as u64));
    page_of(rows.collect(), None)
}

pub(super) fn io_err(kind: io::ErrorKind) -> Error {
    Error::Io(io::Error::from(kind))
}

pub(super) fn refused() -> Error {
    io_err(io::ErrorKind::ConnectionRefused)
}

/// What the loader would hand the engine for `n` whole sessions.
pub(super) fn read(n: usize) -> Result<IndexRead, Error> {
    let rows = (0..n).map(|i| RawTaskRow {
        id: format!("s{i}"),
        folder: "/w".into(),
        last_activity_ms: Some(1_000 - i as u64),
        started: true,
        ..RawTaskRow::default()
    });
    Ok(IndexRead {
        rows: rows.collect(),
        ..IndexRead::default()
    })
}

/// The load the output asks for, if any.
pub(super) fn load_of(out: &Out) -> Option<LoadId> {
    out.effects.iter().map(|Effect::Load(id)| *id).next()
}

/// An engine, its store and the time the test says it is.
pub(super) struct T {
    pub e: Engine,
    pub store: Arc<Store>,
    pub now: Now,
}

impl T {
    pub(super) fn new() -> T {
        T::with_refresh(REFRESH)
    }

    pub(super) fn with_refresh(refresh: Duration) -> T {
        let store = Arc::new(Store::default());
        T {
            e: Engine::new(Arc::clone(&store), refresh),
            store,
            now: Now {
                wall: T0,
                mono: 1_000,
            },
        }
    }

    /// Started and the first load answered with two sessions.
    pub(super) fn known() -> T {
        let mut t = T::new();
        let out = t.start();
        t.step(Input::Loaded(load_of(&out).expect("a load"), read(2)));
        assert_eq!(t.view().index.rows().len(), 2);
        t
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

    /// Move time in quarter seconds until a load is asked for, at most `ms`;
    /// the load and the time it took.
    pub(super) fn next_load(&mut self, ms: u64) -> Option<(LoadId, u64)> {
        let mut spent = 0;
        while spent < ms {
            spent += 250;
            if let Some(id) = load_of(&self.after(250)) {
                return Some((id, spent));
            }
        }
        None
    }

    pub(super) fn view(&self) -> IndexView {
        self.store.view()
    }
}
