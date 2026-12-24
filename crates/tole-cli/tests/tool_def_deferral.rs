//! #1553, #1554: deferred MCP tool definitions through the real roster
//! (`tool_roster::build`), a real server, the real request body and the real
//! turn loop. One test: the index flag, the discussion variables and
//! `CODECORA_HOME` are process-wide.

#![cfg(feature = "mcp")]

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tole_cli::tool_roster::{build, Roster};
use tole_core::approval::{Approver, ToolRequest, Verdict};
use tole_core::entry::Entry;
use tole_core::mcp::McpServerConfig;
use tole_core::openai::{OpenAiConfig, OpenAiProvider};
use tole_core::plugin_lock::{manifest_hash, snapshot, LockEntry, Lockfile, LOCK_FILE};
use tole_core::provider::{Provider, ProviderError, ProviderOutput};
use tole_core::secrets::SecretSet;
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::{Risk, ToolRegistry};
use tole_core::turn::{run_turn, TurnOutcome};

const FLAG: &str = "TOLE_TOOL_DEF_INDEX";
const SYMBOLS: &str = "mcp_cora_report_symbols_00";
const CALLERS: &str = "mcp_cora_report_callers_01";
const REVIEW: [&str; 2] = [
    "mcp_cora_cora_review_finalize",
    "mcp_cora_cora_review_prepare",
];

type Asked = Arc<Mutex<Vec<(String, Risk, String)>>>;

/// Allows [`SYMBOLS`] only, and records every request.
struct Gate(Asked);
impl Approver for Gate {
    fn decide(&self, r: &ToolRequest<'_>) -> Verdict {
        let asked = (r.tool.to_string(), r.risk, r.description.clone());
        self.0.lock().unwrap().push(asked);
        if r.tool == SYMBOLS {
            Verdict::Allow
        } else {
            Verdict::Deny
        }
    }
}

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../tole-core/tests/fixtures/deferral_mcp.py"
);

fn server(name: &str) -> McpServerConfig {
    McpServerConfig::parse(&format!("{name}=python3 {FIXTURE}")).unwrap()
}

/// Approves `servers`, which all run the fixture; none of them is started.
fn approve(home: &Path, servers: &[McpServerConfig]) {
    let mut lock = Lockfile::default();
    let (version, tools) = tole_core::mcp::list_manifest(&server("lister")).unwrap();
    for cfg in servers {
        let source = tole_cli::plugin_gate::source_of(cfg);
        lock.servers.insert(
            cfg.name.clone(),
            LockEntry {
                integrity: tole_cli::plugin_gate::integrity(&source),
                source,
                version: version.clone(),
                manifest_hash: manifest_hash(&tools),
                manifest: snapshot(&tools, &SecretSet::default()),
                ..Default::default()
            },
        );
    }
    lock.save(&home.join("tole").join(LOCK_FILE)).unwrap();
}

fn registry(ws: &Path, servers: &[&str], plan: bool) -> (ToolRegistry, Asked) {
    let asked = Asked::default();
    let mut roster = Roster::new(ws.to_path_buf());
    roster.mcp_servers = servers.iter().map(|n| server(n)).collect();
    roster.plan_mode = plan;
    (build(Gate(Arc::clone(&asked)), roster).unwrap(), asked)
}

fn wire(reg: &ToolRegistry) -> OpenAiProvider {
    OpenAiProvider::new(OpenAiConfig::new("http://x.invalid/v1", "m", "k"))
        .with_tool_specs(reg.wire_specs())
}

fn tools_of(body: &Value) -> Vec<Value> {
    body["tools"].as_array().unwrap().clone()
}

fn names(tools: &[Value]) -> Vec<&str> {
    tools
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect()
}

/// A scripted model behind the real request builder.
struct Model {
    wire: OpenAiProvider,
    script: VecDeque<ProviderOutput>,
    bodies: Vec<Value>,
}
impl Model {
    fn new(reg: &ToolRegistry, script: Vec<ProviderOutput>) -> Self {
        Self {
            wire: wire(reg),
            script: script.into(),
            bodies: Vec::new(),
        }
    }
}
impl Provider for Model {
    fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.bodies.push(self.wire.request_body(t));
        self.script
            .pop_front()
            .ok_or_else(|| ProviderError("script over".into()))
    }
}

fn call(tool: &str, input: Value) -> ProviderOutput {
    let tool = tool.into();
    ProviderOutput::ToolCall { tool, input }
}

fn done() -> ProviderOutput {
    ProviderOutput::Final { text: "ok".into() }
}

fn arguments(spec: &Value) -> &Value {
    &spec["function"]["parameters"]["properties"]["arguments"]
}

#[test]
fn deferred_definitions_end_to_end() {
    let dir = TestDir::new("tole-defer");
    let (home, ws) = (dir.join("home"), dir.join("ws"));
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(dir.join("s")).unwrap();
    // SAFETY (edition 2021: safe call): the only test in this binary.
    std::env::set_var("CODECORA_HOME", &home);
    std::env::remove_var(FLAG);
    approve(&home, &[server("cora"), server("thirdparty")]);
    let both = ["cora", "thirdparty"];

    // Flag off: the request holds exactly the registry's specs, and an MCP
    // tool's is the generic object it has always been.
    let (off, off_asked) = registry(&ws, &both, false);
    assert!(off.get("search_tools").is_none());
    let off_body = wire(&off).request_body(&[]);
    assert_eq!(
        off_body["tools"].to_string(),
        json!(off.specs()).to_string()
    );
    let off_tools = tools_of(&off_body);
    let at = |n: &str| names(&off_tools).iter().position(|t| *t == n).unwrap();
    assert_eq!(
        off_tools[at(REVIEW[1])].to_string(),
        r#"{"function":{"description":"mcp[cora] Prepare a review args=","name":"mcp_cora_cora_review_prepare","parameters":{"properties":{"arguments":{"description":"Arguments for mcp[cora]/mcp_cora_cora_review_prepare per its JSON schema","type":"object"}},"required":["arguments"],"type":"object"}},"type":"function"}"#
    );

    // Flag on: smaller, and only first-party tools nothing names are out.
    std::env::set_var(FLAG, "local");
    let (cora_on, _) = registry(&ws, &["cora"], false);
    let size = |r: &ToolRegistry| wire(r).request_body(&[])["tools"].to_string().len();
    std::env::remove_var(FLAG);
    let (cora_off, _) = registry(&ws, &["cora"], false);
    std::env::set_var(FLAG, "local");
    let (small, large) = (size(&cora_on), size(&cora_off));
    eprintln!("tools payload, 33-tool server: off {large} bytes, on {small} bytes");
    assert!(small * 2 < large, "off {large}, on {small}");

    let (on, asked) = registry(&ws, &both, false);
    let on_tools = tools_of(&wire(&on).request_body(&[]));
    let on_names = names(&on_tools);
    assert!(REVIEW.iter().all(|n| on_names.contains(n)), "{on_names:?}");
    assert!(on_names.contains(&"mcp_thirdparty_huge"));
    let left_out: Vec<&str> = names(&off_tools)
        .into_iter()
        .filter(|n| !on_names.contains(n))
        .collect();
    assert_eq!(left_out.len(), 31);
    let search = &on_tools[on_names.iter().position(|n| *n == "search_tools").unwrap()];
    let text = search["function"]["description"].as_str().unwrap();
    for n in &left_out {
        assert!(n.starts_with("mcp_cora_"), "{n}");
        assert!(on.get(n).is_some(), "{n} stays registered");
    }
    // Named as far as a provider's description limit allows, the rest counted.
    let shown = left_out.iter().filter(|n| text.contains(**n)).count();
    assert!(text.len() <= 1024 && shown > 20, "{shown}: {text}");
    assert!(shown == 31 || text.ends_with(&format!(", and {} more", 31 - shown)));

    // An owner's list (#1552) narrows first: a hidden tool is not named.
    let mut roster = Roster::new(ws.clone());
    let mut cfg = server("cora");
    cfg.tools = Some(vec!["huge".into()]);
    roster.mcp_servers = vec![cfg];
    let few = build(Gate(Arc::default()), roster).unwrap();
    assert!(few.get("mcp_cora_huge").is_some() && few.get(SYMBOLS).is_none());
    let few = few.get("search_tools").unwrap().summary();
    assert!(
        few.contains("mcp_cora_huge") && !few.contains(SYMBOLS),
        "{few}"
    );

    // A turn: search, call the match, search again.
    let mut storage = JsonlStorage::create(dir.join("s"), "defer", None).unwrap();
    let input = json!({"arguments": {"symbols_query": "main"}});
    let mut model = Model::new(
        &on,
        vec![
            call("search_tools", json!({"query": SYMBOLS, "limit": 1})),
            call(SYMBOLS, input.clone()),
            call(
                "search_tools",
                json!({"query": "mcp_cora_huge", "limit": 1}),
            ),
            done(),
        ],
    );
    let out = run_turn(&mut storage, &mut model, &on, "go").unwrap();
    assert!(matches!(out, TurnOutcome::Final { .. }), "{out:?}");
    let sent: Vec<Vec<Value>> = model.bodies.iter().map(tools_of).collect();
    assert_eq!(sent[0], on_tools);
    for pair in sent.windows(2) {
        assert!(pair[1].starts_with(&pair[0]), "the prefix is unchanged");
    }
    // Selected: from the next request on, with the declared parameters.
    assert_eq!(names(&sent[1][on_tools.len()..]), [SYMBOLS]);
    let selected = sent[1].last().unwrap();
    assert_eq!(arguments(selected)["required"], json!(["symbols_query"]));
    let log = json!(storage.entries()).to_string();
    assert!(
        log.contains("which symbols"),
        "the result has the schema too"
    );
    assert!(log.contains("called report_symbols_00 with"), "{log}");
    // An oversized schema falls back to the generic object.
    let huge = sent[3].last().unwrap();
    assert_eq!(huge["function"]["name"], "mcp_cora_huge");
    assert_eq!(*huge, off_tools[at("mcp_cora_huge")]);
    // The gate saw the call exactly as it does with the flag off.
    off.decide(SYMBOLS, &input);
    let seen = asked.lock().unwrap().clone();
    assert_eq!(seen, *off_asked.lock().unwrap());
    assert_eq!((seen.len(), seen[0].1), (1, Risk::Write));

    // Resume in a new registry: the selection comes back from the log.
    drop(storage);
    let mut storage = JsonlStorage::open(dir.join("s").join("defer.jsonl")).unwrap();
    let (resumed, asked) = registry(&ws, &both, false);
    let mut model = Model::new(&resumed, vec![done()]);
    run_turn(&mut storage, &mut model, &resumed, "again").unwrap();
    assert_eq!(tools_of(&model.bodies[0]), sent[3]);

    // A tool never selected, called by name anyway, asks like any other.
    let other = json!({"arguments": {"callers_query": "main"}});
    let mut model = Model::new(&resumed, vec![call(CALLERS, other)]);
    let out = run_turn(&mut storage, &mut model, &resumed, "more").unwrap();
    assert!(
        matches!(&out, TurnOutcome::ApprovalRequired { name } if name == CALLERS),
        "{out:?}"
    );
    let seen = asked.lock().unwrap().clone();
    assert_eq!((seen[0].0.as_str(), seen[0].1), (CALLERS, Risk::Write));
    let log = json!(storage.entries()).to_string();
    assert!(!log.contains("called report_callers_01"), "never ran");

    // Plan mode has no MCP tool, so nothing to search for; a discussion
    // helper gets the tools its owner allowed in its list, not behind it.
    let (plan, _) = registry(&ws, &both, true);
    assert!(plan.get("search_tools").is_none() && plan.get(SYMBOLS).is_none());
    std::env::set_var("TOLE_DISCUSSION_PARTICIPANT", "1");
    std::env::set_var("TOLE_DISCUSSION_ID", "d1");
    std::env::set_var("TOLE_DISCUSSION_TOOLS", SYMBOLS);
    let (helper, _) = registry(&ws, &both, true);
    let tools = tools_of(&wire(&helper).request_body(&[]));
    assert!(names(&tools).contains(&SYMBOLS));
    assert!(helper.get("search_tools").is_none());

    // A bad setting stops the build before any server is started.
    let (script, mark) = (dir.join("s.sh"), dir.join("started"));
    let text = format!("touch {}\nexec python3 {FIXTURE}\n", mark.display());
    std::fs::write(&script, text).unwrap();
    let marked = McpServerConfig::parse(&format!("marked=sh {}", script.display())).unwrap();
    approve(&home, std::slice::from_ref(&marked));
    assert!(!mark.exists());
    let start = |flag: &str| {
        std::env::set_var(FLAG, flag);
        let mut roster = Roster::new(ws.clone());
        roster.mcp_servers = vec![marked.clone()];
        build(Gate(Asked::default()), roster).err()
    };
    let e = start("bogus").expect("refused").to_string();
    assert!(e.contains(FLAG) && !mark.exists(), "{e}");
    assert!(
        start("local").is_none() && mark.exists(),
        "the marker works"
    );
}
