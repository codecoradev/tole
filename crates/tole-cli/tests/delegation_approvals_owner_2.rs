//! `tole delegation approvals` owner commands (#714), moved from the unit tests of
//! `delegation/approvals_owner.rs` verbatim (the test names and assertions are
//! the same): they use the public API only, and the size guard (#1251) asks for
//! room in the crate. Part 2 of 2.
#![allow(dead_code)] // each half keeps the helpers of the whole
mod common;

use serde_json::{json, Value};
use std::path::PathBuf;
use tole_cli::approvals_owner::*;
use tole_cli::delegated_approver::Store;
use tole_core::delegation::{
    Budget, BudgetRequest, DelegateRequest, Delegation, Goal, Mode, Outcome, Spend,
};
use tole_core::delegation_approvals::{By, Choice, Entry, ExpireReason, Origin, Skip, Via};
use tole_core::delegation_approvals::{NewRequest, Record};
use tole_core::ledger::Lease;
use tole_core::secrets::SecretSet;

use tole_cli::ledger_file::FileStore;

const T: i64 = 1_000_000;
const SECRET: &str = "s3cr3t-value-123456";

struct Fx {
    _dir: common::TestDir,
    log: PathBuf,
    kid: String,
    store: Store,
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn fx(tag: &str) -> Fx {
    let dir = common::TestDir::new(&format!("tole-aowner-{tag}"));
    std::fs::create_dir_all(dir.join("g")).unwrap();
    let log = dir.join("g").join("delegation.jsonl");
    let mut d = Delegation::open(FileStore::new(log.clone())).unwrap();
    let allow = s(&["write_file", "delegate_decide"]);
    let goal = Goal {
        id: "g",
        task: "t",
        budget: Budget {
            tokens: 1000,
            steps: 100,
            deadline: T + 3600,
        },
        allow: &allow,
        max_depth: 2,
        max_live: 8,
    };
    d.begin(&goal, T).unwrap();
    let lease = Lease {
        pid: 7,
        start_time: 1,
    };
    let mut spawn = |parent: &str, session: &str| {
        let r = DelegateRequest {
            profile: "coder",
            task: "t",
            mode: Mode::Execute,
            budget: BudgetRequest::default(),
            profile_allow: &allow,
            workspace: None,
        };
        let h = d.delegate(parent, &r, Spend::default(), T).unwrap();
        d.start(&h.node_id, lease, Some(session), T).unwrap();
        h.node_id
    };
    let mid = spawn("g", "sess-mid");
    let kid = spawn(&mid, "sess-kid");
    Fx {
        _dir: dir,
        store: Store::new(log.clone()),
        log,
        kid,
    }
}

impl Fx {
    /// A request of the kid at `now`; `f` may change the call.
    fn ask(&self, nonce: &str, now: i64, f: impl FnOnce(&mut Call)) -> String {
        let mut c = Call {
            input: json!({"path": "src/a.rs", "content": "hello"}),
            display: "write_file src/a.rs".into(),
            target: Some("src/a.rs".into()),
            secrets: false,
        };
        f(&mut c);
        self.store
            .write(|d, a| {
                let n = NewRequest {
                    node: &self.kid,
                    session: "sess-kid",
                    tool: "write_file",
                    origin: Origin::Builtin,
                    target: c.target.as_deref(),
                    raw_input: &c.input,
                    input: &c.input,
                    display: &c.display,
                    secrets: c.secrets,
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

    fn ctx<'a>(&'a self, secrets: &'a SecretSet, now: i64) -> Ctx<'a> {
        Ctx {
            store: &self.store,
            secrets,
            now,
            via: Via::Cli,
        }
    }
}

struct Call {
    input: Value,
    display: String,
    target: Option<String>,
    secrets: bool,
}

fn terminal(_: &str) -> Option<String> {
    None
}

fn allow(c: &Ctx<'_>, id: &str) -> Result<String, String> {
    decide(c, &terminal, id, Choice::Allow, None, Confirm::Yes)
}

fn plain() -> SecretSet {
    SecretSet::default()
}

#[test]
fn a_request_that_cannot_be_decided_is_refused_with_the_reason() {
    let f = fx("states");
    let sx = plain();
    let kid = f.kid.clone();
    let refused = |c: &Ctx<'_>, id: &str, v| decide(c, &terminal, id, v, None, Confirm::Yes);
    for v in [Choice::Allow, Choice::Deny] {
        let e = refused(&f.ctx(&sx, T), "dap-1-abcdefgh", v).unwrap_err();
        assert!(e.contains("no approval request"), "unknown: {e}");
    }
    // Allowed (not yet consumed), then consumed.
    let a = f.ask("aaaaaaaa", T, |_| {});
    allow(&f.ctx(&sx, T + 1), &a).unwrap();
    for v in [Choice::Allow, Choice::Deny] {
        let e = refused(&f.ctx(&sx, T + 2), &a, v).unwrap_err();
        assert!(
            e.contains("cannot be decided") && e.contains("allowed, waiting"),
            "{e}"
        );
    }
    let fp = f.entry(&a).req.fingerprint.clone();
    f.store
        .write(|d, ap| {
            ap.append(
                d,
                Record::Consume {
                    req: a.clone(),
                    node: kid.clone(),
                    fingerprint: fp,
                    at: T + 3,
                },
            )
        })
        .unwrap();
    let e = refused(&f.ctx(&sx, T + 4), &a, Choice::Deny).unwrap_err();
    assert!(e.contains("consumed"), "{e}");
    // Denied.
    let b = f.ask("bbbbbbbb", T + 5, |_| {});
    decide(
        &f.ctx(&sx, T + 6),
        &terminal,
        &b,
        Choice::Deny,
        None,
        Confirm::Yes,
    )
    .unwrap();
    let e = refused(&f.ctx(&sx, T + 7), &b, Choice::Allow).unwrap_err();
    assert!(e.contains("denied"), "{e}");
    // Expired: no answer is a denial, and a late allow is refused.
    let c = f.ask("cccccccc", T + 10, |_| {});
    let end = f.entry(&c).req.expires_at;
    let e = refused(&f.ctx(&sx, end), &c, Choice::Allow).unwrap_err();
    assert!(
        e.contains("expired") && e.contains("no answer is a denial"),
        "{e}"
    );
    assert!(f.entry(&c).decision.is_none());
    // The asking node settled.
    let d = f.ask("dddddddd", end, |_| {});
    let mut tree = Delegation::open(FileStore::new(f.log.clone())).unwrap();
    tree.settle(&kid, Outcome::Failed, Spend::default(), None, None, end + 1)
        .unwrap();
    let e = refused(&f.ctx(&sx, end + 2), &d, Choice::Allow).unwrap_err();
    assert!(e.contains("settled"), "{e}");
    assert!(f.entry(&d).decision.is_none());
}

#[test]
fn the_owner_can_answer_what_no_agent_level_can() {
    let f = fx("owneronly");
    let sx = plain();
    let a = f.ask("aaaaaaaa", T, |c| c.secrets = true);
    let e = f.entry(&a);
    assert!(e
        .req
        .chain
        .iter()
        .all(|l| l.skipped == Some(Skip::OwnerOnly)));
    allow(&f.ctx(&sx, T + 1), &a).unwrap();
    // The child's one-shot consume then decides whether the call runs.
    let kid = f.kid.clone();
    let rec = |at| Record::Consume {
        req: a.clone(),
        node: kid.clone(),
        fingerprint: f.entry(&a).req.fingerprint.clone(),
        at,
    };
    f.store.write(|d, ap| ap.append(d, rec(T + 2))).unwrap();
    assert!(f.store.write(|d, ap| ap.append(d, rec(T + 3))).is_err());
}

#[test]
fn the_audit_shows_who_decided_at_which_level_and_what_became_of_it() {
    let f = fx("audit");
    let sx = SecretSet::default().with("DEPLOY_KEY", SECRET);
    let kid = f.kid.clone();
    let mid = Delegation::open(FileStore::new(f.log.clone()))
        .unwrap()
        .poll(&kid)
        .unwrap()
        .parent
        .clone()
        .unwrap();
    let put = |rec: Record| f.store.write(|d, a| a.append(d, rec)).unwrap();
    let fp = |id: &str| f.entry(id).req.fingerprint.clone();
    let decide = |id: &str, by, v, via, at| Record::Decide {
        req: id.to_string(),
        by,
        verdict: v,
        via,
        fingerprint: fp(id),
        at,
    };
    // 1: an agent level allows, the child consumes.
    let a = f.ask("aaaaaaaa", T, |c| {
        c.display = format!("write with {SECRET}")
    });
    let by = By::Agent {
        node: mid,
        level: 1,
    };
    put(decide(&a, by, Choice::Allow, Via::Tool, T + 1));
    put(Record::Consume {
        req: a.clone(),
        node: kid,
        fingerprint: fp(&a),
        at: T + 2,
    });
    // 2: the owner denies. 3: nobody answers.
    let b = f.ask("bbbbbbbb", T + 3, |_| {});
    put(decide(&b, By::Owner, Choice::Deny, Via::Cli, T + 4));
    let c = f.ask("cccccccc", T + 5, |_| {});
    // 4: the window ran out.
    let e = f.ask("dddddddd", T + 910, |_| {});
    let end = f.entry(&e).req.expires_at;
    put(Record::Expire {
        req: e.clone(),
        reason: ExpireReason::Timeout,
        at: end,
    });
    let text = tole_cli::audit::audit(&f.log, Some("g"), false, &sx).unwrap();
    let row = |id: &str| {
        text.lines()
            .find(|l| l.contains(id))
            .unwrap_or("")
            .to_string()
    };
    assert!(
        row(&a).contains("decided allow by") && row(&a).contains("(level 1), consumed"),
        "{text}"
    );
    assert!(
        row(&b).contains("decided deny by the owner (cli)"),
        "{text}"
    );
    assert!(
        row(&c).contains("undecided") && row(&c).contains("depth 2"),
        "{text}"
    );
    assert!(
        row(&e).contains("expired (timeout), never decided"),
        "{text}"
    );
    assert!(!text.contains(SECRET));
    let json = tole_cli::audit::audit(&f.log, Some("g"), true, &sx).unwrap();
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["approvals"].as_array().unwrap().len(), 4);
    assert!(!json.to_string().contains(SECRET));
    // Another goal in the same log shows none of them.
    let mut d = Delegation::open(FileStore::new(f.log.clone())).unwrap();
    let goal = Goal {
        id: "h",
        task: "t",
        budget: Budget {
            tokens: 10,
            steps: 10,
            deadline: T + 60,
        },
        allow: &[],
        max_depth: 1,
        max_live: 1,
    };
    d.begin(&goal, T).unwrap();
    let h = tole_cli::audit::audit(&f.log, Some("h"), false, &sx).unwrap();
    assert!(!h.contains("approval "), "{h}");
    // A goal with no approvals log prints no approvals.
    let none = fx("audit-none");
    let t = tole_cli::audit::audit(&none.log, Some("g"), false, &sx).unwrap();
    assert!(!t.contains("approval "), "{t}");
}

#[test]
fn a_long_input_preview_is_capped() {
    let f = fx("cap");
    let sx = plain();
    let id = f.ask("aaaaaaaa", T, |c| {
        c.input = json!({"content": "x".repeat(9000)})
    });
    let out = show(&f.ctx(&sx, T), &id).unwrap();
    let xs = out.matches('x').count();
    assert!(xs > 1000 && xs < 2200, "{xs}");
}

#[test]
fn deny_never_asks_for_a_typed_id() {
    let f = fx("denyask");
    let sx = plain();
    let a = f.ask("aaaaaaaa", T, |_| {});
    let mut ask = |_: &str| -> String { panic!("deny must not ask") };
    decide(
        &f.ctx(&sx, T + 1),
        &terminal,
        &a,
        Choice::Deny,
        None,
        Confirm::Typed(&mut ask),
    )
    .unwrap();
}

// ---------------------------------------------------------- doctor hint (#813)

fn cfg_of(toml: &str) -> tole_cli::config::Config {
    tole_cli::config::parse(toml, std::path::Path::new("c.toml")).unwrap()
}

#[test]
fn the_doctor_hint_fires_only_when_delegation_is_in_use_and_approvals_is_unset() {
    let dir = common::TestDir::new("tole-aowner-hint");
    let missing = dir.join("none.jsonl");
    let empty = dir.join("empty.jsonl");
    std::fs::write(&empty, "").unwrap();
    let used = dir.join("used.jsonl");
    std::fs::write(&used, "{\"k\":1}\n").unwrap();
    let none = tole_cli::config::Config::default();
    let table = cfg_of("[delegation]\nmax_depth = 3\n");

    // Not in use: no table, no recorded run (a missing or empty log is none).
    assert_eq!(doctor_hint(&none, None), None);
    assert_eq!(doctor_hint(&none, Some(&missing)), None);
    assert_eq!(doctor_hint(&none, Some(&empty)), None);
    assert_eq!(doctor_hint(&none, Some(dir.path())), None, "a directory");

    // In use through the config table, or through a recorded run.
    let h = doctor_hint(&table, None).unwrap();
    assert!(h.contains("[delegation] table"), "{h}");
    let h = doctor_hint(&none, Some(&used)).unwrap();
    assert!(h.contains("recorded delegated runs"), "{h}");
    for needle in [
        "denied at once",
        "approvals = \"owner\"",
        "chain",
        "without an approver",
    ] {
        assert!(h.contains(needle), "{needle}: {h}");
    }

    // Set at all (even `off`): the owner decided, no hint.
    for mode in ["off", "owner", "chain"] {
        let c = cfg_of(&format!("[delegation]\napprovals = \"{mode}\"\n"));
        assert_eq!(doctor_hint(&c, Some(&used)), None, "{mode}");
    }
}
