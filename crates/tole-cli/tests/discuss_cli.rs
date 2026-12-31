//! `tole discuss` end to end (#588, owner-only entry point): the real binary
//! starts a discussion from typed arguments against a mock provider, shows
//! the cost, lists and shows it, and refuses what the owner may not ask.

mod common;
use common::TestDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Output;
use std::time::{Duration, Instant};

const SECRET: &str = "discuss-cli-secret-0123456789";

fn tmp(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-discuss-cli-{tag}"))
}

/// A provider that answers participants with text and meets the checker's
/// criteria, citing the first entry it was shown.
fn spawn_mock() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 65536];
            let mut body = Value::Null;
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                        body = v;
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let msgs = body["messages"].as_array().cloned().unwrap_or_default();
            let text = |role: &str| {
                msgs.iter()
                    .find(|m| m["role"] == role)
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let (system, user) = (text("system"), text("user"));
            let reply = if system.contains("against its acceptance criteria") {
                let e = user
                    .lines()
                    .find_map(|l| l.strip_prefix("entry "))
                    .and_then(|l| l.split_whitespace().next())
                    .unwrap_or("e1")
                    .to_string();
                json!([{"met": true, "evidence": [e]}]).to_string()
            } else {
                format!("use sqlite {SECRET}")
            };
            let data = json!({
                "id": "c", "object": "chat.completion", "created": 1, "model": "mock",
                "choices": [{"index": 0, "finish_reason": "stop",
                    "message": {"role": "assistant", "content": reply}}],
                "usage": {"prompt_tokens": 120, "completion_tokens": 30, "total_tokens": 150}
            })
            .to_string();
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                    data.len()
                )
                .as_bytes(),
            );
        }
    });
    format!("http://{addr}/v1")
}

fn run(home: &std::path::Path, base: Option<&str>, args: &[&str]) -> Output {
    let mut c = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), home, &[]);
    // The working folder is the test's own: helper children (#1039) create
    // their agent directories in it, never in the source tree.
    c.args(args)
        .current_dir(home)
        .env("TOLE_NO_UPDATE_CHECK", "1")
        .env("DISCUSS_CLI_TOKEN", SECRET)
        .env_remove("TOLE_BASE_URL")
        .env_remove("OPENAI_BASE_URL")
        .env_remove("TOLE_MODEL")
        .env_remove("OPENAI_MODEL");
    if let Some(b) = base {
        c.env("TOLE_BASE_URL", b)
            .env("TOLE_MODEL", "mock")
            .env("TOLE_API_KEY", "k");
    }
    c.output().unwrap()
}

fn out(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn home_with_profiles(tag: &str) -> TestDir {
    let home = tmp(tag);
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(
        home.join("tole/config.toml"),
        "[profiles.coder]\n[profiles.ops]\n",
    )
    .unwrap();
    home
}

const START: [&str; 14] = [
    "discuss",
    "start",
    "--id",
    "pick-db",
    "--question",
    "Which database?",
    "--criterion",
    "a choice is named",
    "--participant",
    "coder",
    "--participant",
    "ops",
    "--budget",
    "100000",
];

#[test]
fn start_runs_shows_the_cost_and_is_listed_and_shown_redacted() {
    let home = home_with_profiles("e2e");
    let base = spawn_mock();
    let o = run(&home, Some(&base), &START);
    let text = out(&o);
    assert!(o.status.success(), "{text}");
    assert!(text.contains("Budget: 100000 tokens, a hard cap"), "{text}");
    assert!(text.contains("Tokens used: "), "{text}");
    assert!(!text.contains(SECRET), "{text}");

    let list = out(&run(&home, None, &["discuss", "list"]));
    assert!(list.contains("pick-db"), "{list}");
    let show = out(&run(&home, None, &["discuss", "show", "pick-db", "--json"]));
    assert!(show.contains("pick-db") && !show.contains(SECRET), "{show}");

    // Resuming a finished discussion prints its outcome without a provider.
    let again = run(&home, Some(&base), &["discuss", "resume", "pick-db"]);
    assert!(again.status.success(), "{}", out(&again));
    assert!(out(&again).contains("Outcome: "));

    // With a note it stays closed: the dry run says so and writes nothing,
    // the run starts the one that continues it (#1078).
    let ledgers = home.join("tole/discussions");
    let closed = std::fs::read(ledgers.join("pick-db.jsonl")).unwrap();
    let note = format!("cheaper, not {SECRET}");
    let mut args = vec!["discuss", "resume", "pick-db", "--note", &note, "--dry-run"];
    let dry = run(&home, Some(&base), &args);
    assert!(dry.status.success(), "{}", out(&dry));
    assert!(out(&dry).contains("your note starts `pick-db-n2`"));
    assert!(!ledgers.join("pick-db-n2.jsonl").exists());
    args.pop();
    let noted = run(&home, Some(&base), &args);
    assert!(noted.status.success(), "{}", out(&noted));
    assert_eq!(
        std::fs::read(ledgers.join("pick-db.jsonl")).unwrap(),
        closed
    );
    let next = std::fs::read_to_string(ledgers.join("pick-db-n2.jsonl")).unwrap();
    assert!(next.contains("cheaper, not") && !next.contains(SECRET));
    // A dry run is about a note.
    let bare = run(&home, None, &["discuss", "resume", "pick-db", "--dry-run"]);
    assert!(!bare.status.success() && out(&bare).contains("--note"));
}

#[test]
fn dry_run_shows_the_cost_without_a_provider_and_writes_nothing() {
    let home = home_with_profiles("dry");
    let mut args = START.to_vec();
    args.push("--dry-run");
    let o = run(&home, None, &args);
    let text = out(&o);
    assert!(o.status.success(), "{text}");
    assert!(
        text.contains("up to 4 rounds, up to 16 model calls"),
        "{text}"
    );
    assert!(!home.join("tole/discussions").exists());
}

#[test]
fn a_participant_outside_the_config_and_a_missing_provider_are_refused() {
    let home = home_with_profiles("refuse");
    let mut args = START.to_vec();
    args[9] = "stranger";
    let o = run(&home, Some("http://127.0.0.1:1/v1"), &args);
    assert!(!o.status.success());
    assert!(out(&o).contains("unknown profile"), "{}", out(&o));

    let o = run(&home, None, &START);
    assert!(!o.status.success());
    assert!(out(&o).contains("missing provider config"), "{}", out(&o));
    assert!(!home.join("tole/discussions/pick-db.jsonl").exists());
}

#[test]
fn list_and_show_need_no_config_and_no_provider() {
    let home = tmp("empty");
    let o = run(&home, None, &["discuss", "list"]);
    assert!(o.status.success(), "{}", out(&o));
    assert!(out(&o).contains("no discussions"));
    let o = run(&home, None, &["discuss", "show", "nope"]);
    assert!(!o.status.success());
}

/// #1039: `--tool <server>.<tool>` names a connected tool of a server in the
/// config (not one given by the `--mcp-server` flag, which a helper never gets); the first call of it is asked of the owner in the approvals queue,
/// so the queue must be on. Everything is checked before anything is written.
#[cfg(feature = "mcp")] // the `mcp_server` config key exists only with the feature
#[test]
fn the_tool_flag_names_a_configured_server_and_needs_the_approvals_queue() {
    let home = home_with_profiles("tool-flag");
    let dry = |extra: &[&str]| {
        let mut args = START.to_vec();
        args.push("--dry-run");
        args.extend_from_slice(extra);
        run(&home, None, &args)
    };
    // Not <server>.<tool>, and a server nobody configured.
    let o = dry(&["--tool", "search"]);
    assert!(!o.status.success());
    assert!(out(&o).contains("<server>.<tool>"), "{}", out(&o));
    let o = dry(&["--tool", "nginjen.search"]);
    assert!(!o.status.success());
    assert!(
        out(&o).contains("no connected server `nginjen`"),
        "{}",
        out(&o)
    );
    // A server given only by the `--mcp-server` flag is not one a helper can
    // use: the helper is a separate process that never gets the flag.
    let o = dry(&["--mcp-server", "nginjen=true", "--tool", "nginjen.search"]);
    assert!(!o.status.success());
    assert!(
        out(&o).contains("no connected server `nginjen`") && out(&o).contains("--mcp-server"),
        "{}",
        out(&o)
    );
    // The server is the config's.
    let config = |approvals: &str| {
        format!("mcp_server = [\"nginjen=true\"]\n[profiles.coder]\n[profiles.ops]\n{approvals}")
    };
    std::fs::write(home.join("tole/config.toml"), config("")).unwrap();
    // A spelling that registration would change is refused, with its name.
    let o = dry(&["--tool", "nginjen.web.search"]);
    assert!(!o.status.success());
    assert!(out(&o).contains("mcp_nginjen_web_search"), "{}", out(&o));
    // Configured, but the approvals queue is off: every call would be denied.
    let o = dry(&["--tool", "nginjen.search"]);
    assert!(!o.status.success());
    assert!(out(&o).contains("approvals = \"owner\""), "{}", out(&o));
    // With the queue on, the plan shows the allowance and writes nothing.
    std::fs::write(
        home.join("tole/config.toml"),
        config("[delegation]\napprovals = \"owner\"\n"),
    )
    .unwrap();
    let o = dry(&["--tool", "nginjen.search"]);
    let text = out(&o);
    assert!(o.status.success(), "{text}");
    assert!(
        text.contains("Helper tools: mcp_nginjen_search")
            && text.contains("independent read-only child")
            && text.contains("helper tool nginjen.search is allowed as mcp_nginjen_search"),
        "{text}"
    );
    assert!(!home.join("tole/discussions").exists());
}

/// #1039, through the real binary: with an allowance every participant runs as
/// an independent read-only child (a `tole mission --plan-mode` of its own),
/// the contract records the allowance, and `discuss show` prints it. The mock
/// provider answers the children with plain text, so each one hands in no
/// report; the discussion still runs to its end.
#[cfg(feature = "mcp")] // the `mcp_server` config key exists only with the feature
#[test]
fn a_discussion_with_tools_runs_its_helpers_as_children_and_shows_the_allowance() {
    let home = tmp("tool-run");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(
        home.join("tole/config.toml"),
        "mcp_server = [\"nginjen=true\"]\n[profiles.coder]\n[profiles.ops]\n\
         [delegation]\napprovals = \"owner\"\n",
    )
    .unwrap();
    let base = spawn_mock();
    let mut args = START.to_vec();
    args.extend(["--max-rounds", "1"]);
    args.extend(["--tool", "nginjen.search"]);
    let o = run(&home, Some(&base), &args);
    let text = out(&o);
    assert!(o.status.success(), "{text}");
    assert!(text.contains("Helper tools: mcp_nginjen_search"), "{text}");
    assert!(text.contains("Outcome: "), "{text}");
    let show = out(&run(&home, None, &["discuss", "show", "pick-db"]));
    assert!(
        show.contains("helper tools the owner allowed") && show.contains("mcp_nginjen_search"),
        "{show}"
    );
    // The helpers really were children of the delegation host: two consult
    // nodes carved for the two participants.
    let log = std::fs::read_dir(home.join("tole/delegation"))
        .unwrap()
        .flatten()
        .map(|d| d.path().join("delegation.jsonl"))
        .find(|p| p.exists())
        .expect("a delegation log");
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(
        log.matches("[tole discussion call pick-db-").count(),
        2,
        "{log}"
    );
}
