//! Fixtures of the delegated-approvals tests (moved out of `src/`, #1249): a
//! goal `g` with two levels, and helpers to ask, decide and consume.

use serde_json::Value;
use tole_core::delegation_approvals::*;
use tole_core::tool::Risk;

use serde_json::json;
use tole_core::delegation::{
    Budget, BudgetRequest, DelegateRequest, Delegation, Goal, Mode, Spend,
};
use tole_core::ledger::{Lease, LedgerStore, MemoryStore};

pub const T: i64 = 1_000_000;
pub const L: Lease = Lease {
    pid: 7,
    start_time: 1,
};

pub fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Goal `g` (root, level 2) -> `mid` (level 1) -> `kid` (the requester).
pub struct Fx {
    pub d: Delegation<MemoryStore>,
    pub store: MemoryStore,
    pub a: Approvals<MemoryStore>,
    pub mid: String,
    pub kid: String,
}

pub fn fx(root: &[&str], mid: &[&str]) -> Fx {
    let mut d = Delegation::open(MemoryStore::default()).unwrap();
    let allow = s(root);
    let budget = Budget {
        tokens: 1000,
        steps: 100,
        deadline: T + 7200,
    };
    let goal = Goal {
        id: "g",
        task: "t",
        budget,
        allow: &allow,
        max_depth: 2,
        max_live: 8,
    };
    d.begin(&goal, T).unwrap();
    let mut spawn = |parent: &str, profile: &[String], session: &str| {
        let r = DelegateRequest {
            profile: "p",
            task: "t",
            mode: Mode::Execute,
            budget: BudgetRequest::default(),
            profile_allow: profile,
            workspace: None,
        };
        let h = d.delegate(parent, &r, Spend::default(), T).unwrap();
        d.start(&h.node_id, L, Some(session), T).unwrap();
        h.node_id
    };
    let mid = spawn("g", &s(mid), "sess-mid");
    let kid = spawn(&mid, &[], "sess-kid");
    let store = MemoryStore::default();
    let a = Approvals::open(store.clone(), &d).unwrap();
    Fx {
        d,
        store,
        a,
        mid,
        kid,
    }
}

pub fn std_fx() -> Fx {
    fx(
        &["write_file", "delegate_decide"],
        &["write_file", "delegate_decide"],
    )
}

pub fn input() -> Value {
    json!({"path": "src/a.rs", "content": "x"})
}

/// A well-formed request of `kid` for `write_file src/a.rs`; `f` may break it.
pub fn req_at(fx: &Fx, nonce: &str, now: i64, f: impl FnOnce(&mut Request)) -> Request {
    let node = fx.d.poll(&fx.kid).unwrap();
    let mut r = Request {
        req: format!("dap-{nonce}"),
        goal: "g".into(),
        node: fx.kid.clone(),
        session: "sess-kid".into(),
        tool: "write_file".into(),
        risk: Risk::Write,
        origin: Origin::Builtin,
        target: Some("src/a.rs".into()),
        input: input(),
        display: "write_file src/a.rs".into(),
        truncated: false,
        secrets: false,
        protected: false,
        fingerprint: String::new(),
        workspace: "/w".into(),
        chain: vec![],
        level_secs: 120,
        expires_at: (now + 900).min(node.budget.deadline),
        at: now,
    };
    f(&mut r);
    if r.fingerprint.is_empty() {
        let (n, se, t) = (&r.node, &r.session, &r.tool);
        r.fingerprint = fingerprint(n, se, t, &input(), r.target.as_deref(), &r.workspace);
    }
    if r.chain.is_empty() {
        r.chain = build_chain(&fx.d, node, &r).unwrap();
    }
    r
}

pub fn id(nonce: &str) -> String {
    format!("dap-{nonce}")
}

pub fn ask(fx: &mut Fx, nonce: &str, now: i64) -> Result<(), ApprovalError> {
    let r = req_at(fx, nonce, now, |_| {});
    fx.a.append(&fx.d, Record::Request(r))
}

pub fn fp(fx: &Fx, req: &str) -> String {
    fx.a.state().entry(req).unwrap().req.fingerprint.clone()
}

pub fn decide_rec(fx: &Fx, req: &str, by: By, v: Choice, via: Via, at: i64) -> Record {
    Record::Decide {
        req: req.into(),
        by,
        verdict: v,
        via,
        fingerprint: fp(fx, req),
        at,
    }
}

pub fn decide(fx: &mut Fx, req: &str, by: By, v: Choice, at: i64) -> Result<(), ApprovalError> {
    let via = if by == By::Owner { Via::Cli } else { Via::Tool };
    let rec = decide_rec(fx, req, by, v, via, at);
    fx.a.append(&fx.d, rec)
}

pub fn decide_mid(fx: &mut Fx, req: &str, v: Choice, at: i64) -> Result<(), ApprovalError> {
    let by = mid(fx);
    decide(fx, req, by, v, at)
}

pub fn consume(fx: &mut Fx, req: &str, node: &str, at: i64) -> Result<(), ApprovalError> {
    let rec = Record::Consume {
        req: req.into(),
        node: node.into(),
        fingerprint: fp(fx, req),
        at,
    };
    fx.a.append(&fx.d, rec)
}

/// Writes a line with no validation (a forger with the file open).
pub fn forge(fx: &mut Fx, rec: &Record) {
    fx.store
        .append(format!("{}\n", rec.to_line()).as_bytes())
        .unwrap();
    fx.a.refresh(&fx.d).unwrap();
}

pub fn mid(fx: &Fx) -> By {
    By::Agent {
        node: fx.mid.clone(),
        level: 1,
    }
}

pub fn root() -> By {
    By::Agent {
        node: "g".into(),
        level: 2,
    }
}

pub fn status(fx: &Fx, req: &str, now: i64) -> Status {
    fx.a.state().status(req, &fx.d, now).unwrap()
}

pub fn refusal(r: Result<(), ApprovalError>) -> Refusal {
    match r.unwrap_err() {
        ApprovalError::Refused(x) => x,
        e => panic!("not a refusal: {e}"),
    }
}

pub fn skips(r: &Request) -> Vec<Option<Skip>> {
    r.chain.iter().map(|l| l.skipped).collect()
}
