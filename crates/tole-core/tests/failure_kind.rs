//! The typed cause of a failed provider call (`provider::failure`): decided
//! from structured facts only, recorded as the optional `failure_kind` key of
//! the `provider failed` error entry, and read back from an old log as unknown.

#[path = "support/test_dir.rs"]
mod test_dir;
use serde_json::json;
use std::io::ErrorKind;
use test_dir::TestDir;
use tole_core::cancel::CancelToken;
use tole_core::entry::{Entry, EntryType, NewEntry};
use tole_core::provider::failure::FailureKind as K;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::storage::{Commit, JsonlStorage, Storage};
use tole_core::tool::ToolRegistry;
use tole_core::turn::{run_turn, TurnOutcome};

#[test]
fn an_http_status_decides_the_kind_by_its_code_alone() {
    for (code, want) in [
        (401, K::AuthRefused),
        (403, K::AuthRefused),
        (402, K::LimitReached),
        (429, K::LimitReached),
        (408, K::Timeout),
        (400, K::BadRequest),
        (404, K::BadRequest),
        (413, K::BadRequest),
        (418, K::BadRequest),
        (422, K::BadRequest),
        (499, K::BadRequest),
        (500, K::ServerError),
        (502, K::ServerError),
        (503, K::ServerError),
        (529, K::ServerError),
        (599, K::ServerError),
        // Not an error status, or no status a provider uses: nothing is known.
        (0, K::Unknown),
        (200, K::Unknown),
        (302, K::Unknown),
        (600, K::Unknown),
    ] {
        assert_eq!(K::from_status(code), want, "status {code}");
    }
}

#[test]
fn a_transport_error_decides_the_kind_by_its_class() {
    use ureq::Error as E;
    let io = |k| E::Io(std::io::Error::new(k, "x"));
    for (err, want) in [
        (E::Timeout(ureq::Timeout::Global), K::Timeout),
        (E::Timeout(ureq::Timeout::Connect), K::Timeout),
        (E::Timeout(ureq::Timeout::RecvResponse), K::Timeout),
        (E::HostNotFound, K::Network),
        (E::ConnectionFailed, K::Network),
        // A TLS fault is a local one (a bad server name, a broken client
        // config) or arrives as InvalidData (a failed certificate check):
        // neither says the provider could not be reached.
        (E::Tls("handshake"), K::Unknown),
        (io(ErrorKind::InvalidData), K::Unknown),
        (io(ErrorKind::ConnectionRefused), K::Network),
        (io(ErrorKind::ConnectionReset), K::Network),
        (io(ErrorKind::UnexpectedEof), K::Network),
        (io(ErrorKind::TimedOut), K::Timeout),
        (io(ErrorKind::PermissionDenied), K::Unknown),
        (E::StatusCode(401), K::AuthRefused),
        (E::StatusCode(503), K::ServerError),
        (E::BadUri("x".into()), K::Unknown),
        (E::TooManyRedirects, K::Unknown),
    ] {
        assert_eq!(K::from_transport(&err), want, "{err}");
    }
}

#[test]
fn an_io_error_that_wraps_a_transport_error_is_read_by_the_inner_class() {
    // ureq reports a body that failed while it was read as an io error around its own.
    let wrapped = std::io::Error::other(ureq::Error::Timeout(ureq::Timeout::Global));
    assert_eq!(K::from_io(&wrapped), K::Timeout);
    let plain = std::io::Error::other("no class");
    assert_eq!(K::from_io(&plain), K::Unknown);
}

#[test]
fn the_wire_names_round_trip_and_a_name_from_the_future_is_unknown() {
    for k in K::ALL {
        assert_eq!(K::from_wire(k.as_str()), k);
        assert_eq!(serde_json::to_value(k).unwrap(), json!(k.as_str()));
        assert_eq!(serde_json::from_value::<K>(json!(k.as_str())).unwrap(), k);
    }
    // The list is declared with the enum (one macro), so it holds every
    // kind; the wire name is the variant's name in snake_case.
    assert_eq!(K::ALL.len(), 7);
    for k in K::ALL {
        let snake = format!("{k:?}")
            .chars()
            .flat_map(|c| {
                let lower = c.to_ascii_lowercase();
                if c.is_ascii_uppercase() {
                    vec!['_', lower]
                } else {
                    vec![lower]
                }
            })
            .collect::<String>();
        assert_eq!(snake.trim_start_matches('_'), k.as_str());
    }
    let names: Vec<_> = K::ALL.iter().map(|k| k.as_str()).collect();
    let mut dedup = names.clone();
    dedup.sort_unstable();
    dedup.dedup();
    assert_eq!(names.len(), dedup.len(), "wire names are distinct");
    // Exact names only: no case folding, no prefix, no trimming.
    for odd in [
        "",
        "Network",
        "NETWORK",
        " network",
        "network ",
        "net",
        "quota_exhausted",
    ] {
        assert_eq!(K::from_wire(odd), K::Unknown, "{odd:?}");
        assert_eq!(serde_json::from_value::<K>(json!(odd)).unwrap(), K::Unknown);
    }
    // A value of another type never fails the read of the whole record.
    for v in [
        json!(7),
        json!(null),
        json!(true),
        json!(["network"]),
        json!({"k": 1}),
    ] {
        assert_eq!(serde_json::from_value::<K>(v).unwrap(), K::Unknown);
    }
}

/// A provider that fails every call with `text` and reports `kind` for it.
struct Failing {
    text: &'static str,
    kind: Option<K>,
}

impl Provider for Failing {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Err(ProviderError(self.text.into()))
    }
    fn complete_with_cancel(
        &mut self,
        t: &[Entry],
        _: &CancelToken,
    ) -> Result<ProviderOutput, ProviderError> {
        self.complete(t)
    }
    fn last_failure_kind(&self) -> Option<K> {
        self.kind
    }
}

fn failed_turn(tag: &str, text: &'static str, kind: Option<K>) -> (TestDir, JsonlStorage) {
    let dir = TestDir::new(tag);
    let mut s = JsonlStorage::create(&dir, tag, None).unwrap();
    let mut p = Failing { text, kind };
    let out = run_turn(&mut s, &mut p, &ToolRegistry::new(), "hi").unwrap();
    assert!(matches!(out, TurnOutcome::ProviderFailed { .. }), "{out:?}");
    (dir, s)
}

fn recorded_key(s: &JsonlStorage) -> serde_json::Value {
    let e = s
        .entries()
        .iter()
        .rev()
        .find(|e| e.kind.as_str() == EntryType::ERROR)
        .expect("an error entry");
    assert_eq!(e.payload["error"], json!("provider failed"));
    e.payload["failure_kind"].clone()
}

#[test]
fn the_turn_records_the_kind_the_provider_reported() {
    for k in K::ALL {
        let (_dir, s) = failed_turn("tole-fk-report", "rejected", Some(k));
        assert_eq!(recorded_key(&s), json!(k.as_str()));
        assert_eq!(K::recorded(s.entries()), Some(k));
    }
}

#[test]
fn error_prose_never_picks_the_kind() {
    // The text claims an auth failure, a rate limit and a timeout; the provider
    // reported nothing structured, so the record says unknown.
    let hostile = "http status: 401 Unauthorized \u{2014} rate limit 429, timeout, quota exhausted";
    let (_dir, s) = failed_turn("tole-fk-prose", hostile, None);
    assert_eq!(recorded_key(&s), json!("unknown"));
    assert_eq!(K::recorded(s.entries()), Some(K::Unknown));
    // And a structured kind is not overridden by prose that says otherwise.
    let (_dir, s) = failed_turn("tole-fk-prose2", hostile, Some(K::ServerError));
    assert_eq!(K::recorded(s.entries()), Some(K::ServerError));
}

#[test]
fn an_old_session_file_without_the_key_replays_and_reads_as_unknown() {
    let dir = TestDir::new("tole-fk-old");
    {
        let mut s = JsonlStorage::create(&dir, "old", None).unwrap();
        // Exactly the entry an older tole wrote: no `failure_kind` key.
        let mut p = Failing {
            text: "rejected",
            kind: None,
        };
        run_turn(&mut s, &mut p, &ToolRegistry::new(), "hi").unwrap();
    }
    let path = dir.join("old.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    let old: String = text
        .lines()
        .map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            if let Some(p) = v.get_mut("payload").and_then(|p| p.as_object_mut()) {
                p.remove("failure_kind");
            }
            v.to_string() + "\n"
        })
        .collect();
    assert!(text.contains("failure_kind") && !old.contains("failure_kind"));
    std::fs::write(&path, &old).unwrap();
    let mut s = JsonlStorage::open(&path).expect("an old file replays");
    assert_eq!(K::recorded(s.entries()), Some(K::Unknown));
    // Opening does not rewrite the file, and a later append leaves every old
    // byte where it was (append-only): the old file is a prefix of the new.
    assert_eq!(std::fs::read(&path).unwrap(), old.as_bytes());
    let mut p = Failing {
        text: "again",
        kind: Some(K::Timeout),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "next").unwrap();
    let after = std::fs::read(&path).unwrap();
    assert!(after.len() > old.len());
    assert_eq!(&after[..old.len()], old.as_bytes(), "old bytes unchanged");
    assert!(String::from_utf8(after).unwrap().contains("failure_kind"));
    assert_eq!(K::recorded(s.entries()), Some(K::Timeout));
}

#[test]
fn recorded_reads_only_a_provider_failure() {
    let dir = TestDir::new("tole-fk-other");
    let mut s = JsonlStorage::create(&dir, "other", None).unwrap();
    assert_eq!(K::recorded(s.entries()), None);
    // A finished turn has no error entry.
    let mut ok = tole_core::mock::MockProvider::scripted(vec![ProviderOutput::Final {
        text: "done".into(),
    }]);
    run_turn(&mut s, &mut ok, &ToolRegistry::new(), "hi").unwrap();
    assert_eq!(K::recorded(s.entries()), None);
    let mut p = Failing {
        text: "rejected",
        kind: Some(K::Network),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "again").unwrap();
    assert_eq!(K::recorded(s.entries()), Some(K::Network));
    // A newest error entry that is not a provider failure says nothing, even
    // when it carries the key.
    let other = json!({"error": "cancelled", "failure_kind": "network"});
    s.commit(Commit::new().entry(NewEntry::root(EntryType::new(EntryType::ERROR), other)))
        .unwrap();
    assert_eq!(K::recorded(s.entries()), None);
    let mut cancelled = tole_core::mock::MockProvider::scripted(vec![]);
    let cancel = CancelToken::default();
    cancel.cancel();
    tole_core::turn::run_turn_with_cancel(
        &mut s,
        &mut cancelled,
        &ToolRegistry::new(),
        "x",
        &cancel,
    )
    .unwrap();
    assert_eq!(K::recorded(s.entries()), None);
}

#[test]
fn an_earlier_turns_cause_is_never_attached_to_a_later_turn() {
    let dir = TestDir::new("tole-fk-scope");
    let mut s = JsonlStorage::create(&dir, "scope", None).unwrap();
    let mut p = Failing {
        text: "rejected",
        kind: Some(K::AuthRefused),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "first").unwrap();
    assert_eq!(K::recorded(s.entries()), Some(K::AuthRefused));
    // The next turn finishes: the first turn's error entry is still the
    // newest `error` entry of the log, but it is not this turn's.
    let mut ok = tole_core::mock::MockProvider::scripted(vec![ProviderOutput::Final {
        text: "done".into(),
    }]);
    run_turn(&mut s, &mut ok, &ToolRegistry::new(), "second").unwrap();
    assert_eq!(K::recorded(s.entries()), None);
    // And a new failure reports its own cause, not the first one's.
    let mut p = Failing {
        text: "rejected",
        kind: Some(K::ServerError),
    };
    run_turn(&mut s, &mut p, &ToolRegistry::new(), "third").unwrap();
    assert_eq!(K::recorded(s.entries()), Some(K::ServerError));
}
