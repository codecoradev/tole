//! `delegate_pending` and `delegate_decide` (#714 part 5), moved from the unit
//! tests of `delegation/decide.rs` verbatim (the test names and assertions are
//! the same): they use the public API only, and the size guard (#1251) asks for
//! room in the crate. Part 1 of 2.
#![allow(dead_code)] // each half keeps the helpers of the whole
mod common;

use serde_json::{json, Value};
use std::path::PathBuf;
use tole_cli::delegate_decide::*;
use tole_cli::delegated_approver::Store;
use tole_core::delegation::{
    Budget, BudgetRequest, DelegateRequest, Delegation, Goal, Mode, Spend,
};
use tole_core::delegation_approvals::{By, Record, Status, Via};
use tole_core::delegation_approvals::{Choice, Entry, NewRequest, Origin};
use tole_core::ledger::Lease;
use tole_core::secrets::SecretSet;

use tole_cli::ledger_file::FileStore;

const T: i64 = 1_000_000;
const SECRET: &str = "s3cr3t-value-123456";

/// Goal `g` (level 2) -> `mid` (level 1) -> `kid` (asks).
struct Fx {
    _dir: common::TestDir,
    log: PathBuf,
    store: Store,
    mid: String,
    kid: String,
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn fx(tag: &str, root: &[&str], mid: &[&str]) -> Fx {
    let dir = common::TestDir::new(&format!("tole-ddecide-{tag}"));
    let log = dir.join("delegation.jsonl");
    let mut d = Delegation::open(FileStore::new(log.clone())).unwrap();
    let root = s(root);
    let goal = Goal {
        id: "g",
        task: "t",
        budget: Budget {
            tokens: 1000,
            steps: 100,
            deadline: T + 3600,
        },
        allow: &root,
        max_depth: 2,
        max_live: 8,
    };
    d.begin(&goal, T).unwrap();
    let lease = Lease {
        pid: 7,
        start_time: 1,
    };
    let mut spawn = |parent: &str, profile: &[String], session: &str| {
        let r = DelegateRequest {
            profile: "coder",
            task: "t",
            mode: Mode::Execute,
            budget: BudgetRequest::default(),
            profile_allow: profile,
            workspace: None,
        };
        let h = d.delegate(parent, &r, Spend::default(), T).unwrap();
        d.start(&h.node_id, lease, Some(session), T).unwrap();
        h.node_id
    };
    let mid_id = spawn("g", &s(mid), "sess-mid");
    let kid = spawn(&mid_id, &[], "sess-kid");
    Fx {
        _dir: dir,
        store: Store::new(log.clone()),
        log,
        mid: mid_id,
        kid,
    }
}

fn std_fx(tag: &str) -> Fx {
    let all = ["write_file", "delegate_decide"];
    fx(tag, &all, &all)
}

impl Fx {
    fn ask(&self, nonce: &str, now: i64, secrets: bool, display: &str) -> String {
        let input = json!({"path": "src/a.rs", "content": "x"});
        self.ask_with(nonce, now, secrets, display, &input)
    }

    fn ask_with(
        &self,
        nonce: &str,
        now: i64,
        secrets: bool,
        display: &str,
        input: &Value,
    ) -> String {
        self.store
            .write(|d, a| {
                let n = NewRequest {
                    node: &self.kid,
                    session: "sess-kid",
                    tool: "write_file",
                    origin: Origin::Builtin,
                    target: Some("src/a.rs"),
                    raw_input: input,
                    input,
                    display,
                    secrets,
                    protected: false,
                    workspace: "/w",
                    approval_secs: 900,
                    level_secs: 120,
                    nonce,
                };
                a.request(d, &n, now)
            })
            .unwrap()
    }

    fn entry(&self, id: &str) -> Entry {
        self.store
            .read(|_, a| a.state().entry(id).cloned())
            .unwrap()
            .unwrap()
    }

    fn status(&self, id: &str, now: i64) -> Status {
        self.store
            .read(|d, a| a.state().status(id, d, now))
            .unwrap()
            .unwrap()
    }

    fn pending(&self, node: &str, now: i64) -> Value {
        pending(&self.store, node, &SecretSet::default(), now).unwrap()
    }
}

fn act(f: &Fx, node: &str, id: &str, what: &str, now: i64) -> Result<Value, String> {
    decide(
        &f.store,
        node,
        now,
        &json!({"request": id, "decision": what}),
    )
}

#[test]
fn a_level_sees_and_answers_what_waits_for_it() {
    let f = std_fx("basic");
    let id = f.ask("aaaaaaaa", T, false, "write_file src/a.rs");
    let p = f.pending(&f.mid, T + 5);
    assert_eq!(p["pending"], 1);
    assert_eq!(p["requests"][0]["request"], id.as_str());
    assert_eq!(
        (
            p["requests"][0]["level"].as_u64(),
            p["requests"][0]["secondsLeft"].as_u64()
        ),
        (Some(1), Some(895))
    );
    // The root is not asked yet.
    assert_eq!(f.pending("g", T + 5)["pending"], 0);
    let out = act(&f, &f.mid, &id, "allow", T + 6).unwrap();
    assert_eq!(
        (out["level"].as_u64(), out["decision"].as_str()),
        (Some(1), Some("allow"))
    );
    let d = f.entry(&id).decision.unwrap();
    assert_eq!(
        (d.by, d.verdict, d.via),
        (
            By::Agent {
                node: f.mid.clone(),
                level: 1
            },
            Choice::Allow,
            Via::Tool
        )
    );
    assert_eq!(f.status(&id, T + 7), Status::Allowed);
    // The child's one-shot consume then decides whether the call runs.
    let fp = f.entry(&id).req.fingerprint.clone();
    f.store
        .write(|dl, ap| {
            ap.append(
                dl,
                Record::Consume {
                    req: id.clone(),
                    node: f.kid.clone(),
                    fingerprint: fp,
                    at: T + 8,
                },
            )
        })
        .unwrap();
    assert_eq!(f.status(&id, T + 9), Status::Consumed);
}

#[test]
fn deny_and_escalate_move_the_request() {
    let f = std_fx("deny");
    let a = f.ask("aaaaaaaa", T, false, "w");
    act(&f, &f.mid, &a, "deny", T + 1).unwrap();
    assert_eq!(f.status(&a, T + 2), Status::Denied);
    let f = std_fx("esc");
    let b = f.ask("bbbbbbbb", T, false, "w");
    let out = act(&f, &f.mid, &b, "escalate", T + 1).unwrap();
    assert_eq!(out["level"], 1);
    // One level up, not past it: the root has it now, the parent does not.
    assert_eq!(f.pending("g", T + 2)["pending"], 1);
    assert_eq!(f.pending(&f.mid, T + 2)["pending"], 0);
    let e = act(&f, &f.mid, &b, "allow", T + 2).unwrap_err();
    assert!(e.contains("not the current level"), "{e}");
    // The root escalates: only the owner is left.
    let out = act(&f, "g", &b, "escalate", T + 3).unwrap();
    assert_eq!(out["level"], 2);
    assert_eq!(f.status(&b, T + 4), Status::Pending { level: None });
    let e = act(&f, "g", &b, "allow", T + 4).unwrap_err();
    assert!(e.contains("not the current level"), "{e}");
}

#[test]
fn a_level_cannot_act_twice() {
    let f = std_fx("twice");
    let a = f.ask("aaaaaaaa", T, false, "w");
    act(&f, &f.mid, &a, "allow", T + 1).unwrap();
    for what in ["allow", "deny", "escalate"] {
        let e = act(&f, &f.mid, &a, what, T + 2).unwrap_err();
        assert!(e.contains("not the current level"), "{what}: {e}");
    }
    assert_eq!(f.entry(&a).decision.unwrap().verdict, Choice::Allow);
}

#[test]
fn only_the_current_level_acts() {
    let f = std_fx("current");
    let a = f.ask("aaaaaaaa", T, false, "w");
    let e = act(&f, "g", &a, "allow", T + 1).unwrap_err();
    assert!(e.contains("not the current level"), "{e}");
    let e = act(&f, "g", &a, "escalate", T + 1).unwrap_err();
    assert!(e.contains("not the current level"), "escalate too: {e}");
    let e = act(&f, &f.kid, &a, "allow", T + 1).unwrap_err();
    assert!(
        e.contains("not the current level"),
        "the asker never decides: {e}"
    );
    assert!(f.entry(&a).decision.is_none());
    // After the window the parent is no longer current; the root is.
    let e = act(&f, &f.mid, &a, "deny", T + 120).unwrap_err();
    assert!(e.contains("not the current level"), "{e}");
    act(&f, "g", &a, "deny", T + 120).unwrap();
    // An unknown request, and one decided by the owner.
    let e = act(&f, &f.mid, "dap-1-abcdefgh", "deny", T + 1).unwrap_err();
    assert!(e.contains("unknown request"), "{e}");
}

#[test]
fn a_level_never_allows_beyond_its_own_list() {
    // The middle level may decide but holds no write_file: the request skips
    // it and goes to the root, which does.
    let f = fx(
        "beyond",
        &["write_file", "delegate_decide"],
        &["delegate_decide"],
    );
    let a = f.ask("aaaaaaaa", T, false, "w");
    assert_eq!(f.pending(&f.mid, T + 1)["pending"], 0);
    let e = act(&f, &f.mid, &a, "allow", T + 1).unwrap_err();
    assert!(e.contains("not the current level"), "{e}");
    assert_eq!(f.pending("g", T + 1)["pending"], 1);
    act(&f, "g", &a, "allow", T + 1).unwrap();
    // A deny pattern anywhere above is inherited: nobody can allow.
    let f = fx(
        "deny-wins",
        &["write_file", "delegate_decide", "!write_file"],
        &["write_file", "delegate_decide"],
    );
    let b = f.ask("bbbbbbbb", T, false, "w");
    for node in [f.mid.clone(), "g".to_string()] {
        assert_eq!(f.pending(&node, T + 1)["pending"], 0);
        assert!(act(&f, &node, &b, "allow", T + 1).is_err());
    }
    // No decide grant at the middle level: it is skipped too.
    let f = fx(
        "nogrant",
        &["write_file", "delegate_decide"],
        &["write_file"],
    );
    let c = f.ask("cccccccc", T, false, "w");
    assert!(act(&f, &f.mid, &c, "allow", T + 1).is_err());
    assert_eq!(f.pending("g", T + 1)["pending"], 1);
}

#[test]
fn an_always_owner_request_is_never_an_agent_level_s_to_answer() {
    let f = std_fx("owner-only");
    let a = f.ask("aaaaaaaa", T, true, "needs the owner");
    for node in [f.mid.clone(), "g".to_string()] {
        assert_eq!(f.pending(&node, T + 1)["pending"], 0);
        for what in ["allow", "deny", "escalate"] {
            let e = act(&f, &node, &a, what, T + 1).unwrap_err();
            assert!(e.contains("not the current level"), "{node} {what}: {e}");
        }
    }
    assert!(f.entry(&a).decision.is_none());
    // Even long after every window: the owner is the only one left.
    assert!(act(&f, "g", &a, "allow", T + 600).is_err());
}
