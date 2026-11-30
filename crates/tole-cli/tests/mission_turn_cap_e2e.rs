//! #1239: a turn that ends at the per-turn model-step cap (`MAX_STEPS`, 32) is
//! not the end of a `tole mission`. The REAL binary against a counting mock:
//! the mission continues while its own budgets allow, stops after
//! `turn_cap_trips` such turns in a row with a status that names the per-turn
//! cap, and a mission budget still ends it first.

mod common;
#[cfg(feature = "shell-tools")]
mod serve_harness;
use common::TestDir;
use serde_json::{json, Value};
#[cfg(feature = "shell-tools")]
use serve_harness::Serve;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The per-turn cap of `tole-core` and the mission's patience for it.
const TURN_CAP: usize = tole_core::turn::MAX_STEPS;
const TRIPS: u64 = tole_cli::config_apply::DEFAULT_TURN_CAP_TRIPS;

/// What the mock answers to request number `n` (counted from 0).
enum Reply {
    /// A tool call.
    Tool(&'static str, Value),
    /// A final answer with this text.
    Final(&'static str),
}

/// A `todo_write` call whose input differs with `n`, so the repeated-call loop
/// guard never fires.
fn todo(n: usize) -> Reply {
    let todo = json!({"content": format!("step {n}"), "status": "in_progress"});
    Reply::Tool("todo_write", json!({"todos": [todo]}))
}

const DONE: Reply = Reply::Final("All done.\nMISSION_COMPLETE");

/// A mock that answers every request with a `todo_write` call (a `job_poll`
/// call when `poll`: a model waiting on a job) whose input differs each time,
/// so the repeated-call loop guard never fires, until `finish_at` requests
/// were served; from then on it declares the mission complete.
/// `usize::MAX` never finishes.
fn spawn_mock(finish_at: usize, poll: bool) -> String {
    spawn_script(1, move |n| match n {
        n if n >= finish_at => DONE,
        n if poll => Reply::Tool("job_poll", json!({"job": format!("job-{n}")})),
        n => todo(n),
    })
}

/// A mock that serves `script(n)` to request `n` of the whole run (the count
/// survives a resume only within one mock) and reports `tokens` prompt tokens
/// for every request.
fn spawn_script(tokens: u64, script: impl Fn(usize) -> Reply + Send + Sync + 'static) -> String {
    let script = Arc::new(script);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let served = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let served = Arc::clone(&served);
            let script = Arc::clone(&script);
            std::thread::spawn(move || {
                let mut s = stream;
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 16384]);
                let mut streamed = false;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while std::time::Instant::now() < deadline {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(v) = serde_json::from_slice::<Value>(&buf[h + 4..]) {
                            streamed = v["stream"].as_bool() == Some(true);
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let n = served.fetch_add(1, Ordering::SeqCst);
                let usage = json!({"prompt_tokens": tokens, "completion_tokens": 0,
                                   "total_tokens": tokens});
                let (content, calls) = match script(n) {
                    Reply::Final(text) => (json!(text), json!([])),
                    Reply::Tool(name, args) => {
                        let call = json!({"index": 0, "id": format!("call_{n}"), "type": "function",
                            "function": {"name": name, "arguments": args.to_string()}});
                        (Value::Null, json!([call]))
                    }
                };
                let (ctype, body) = if streamed {
                    let mut delta = json!({"content": content});
                    if !calls.as_array().unwrap().is_empty() {
                        delta = json!({"tool_calls": calls});
                    }
                    let chunk = json!({"choices": [{"index": 0, "delta": delta,
                                                    "finish_reason": null}]});
                    let tail = json!({"choices": [], "usage": usage});
                    let sse = format!("data: {chunk}\n\ndata: {tail}\n\ndata: [DONE]\n\n");
                    ("text/event-stream", sse)
                } else {
                    let reply = json!({"id": "c", "object": "chat.completion", "created": 1,
                        "model": "mock", "usage": usage,
                        "choices": [{"index": 0, "finish_reason": "stop", "message":
                            {"role": "assistant", "content": content, "tool_calls": calls}}]});
                    ("application/json", reply.to_string())
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    format!("http://{addr}/v1")
}

/// What `tole mission` printed and how it exited.
struct Ran {
    out: String,
    err: String,
    code: i32,
}

impl Ran {
    fn line(&self, key: &str) -> &str {
        self.out
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("no `{key}` line: {}", self.out))
    }
    fn count(&self, key: &str) -> u64 {
        let line = self.out.lines().find(|l| l.starts_with("turns:")).unwrap();
        let at = line
            .find(key)
            .unwrap_or_else(|| panic!("no {key} in {line}"));
        let tail = line[at + key.len()..].trim_start();
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    }
    fn session(&self) -> &str {
        self.line("mission: ")
    }
    fn status(&self) -> &str {
        self.line("status: ")
    }
}

fn run_mission(tag: &str, finish_at: usize, poll: bool, max_steps: u64) -> Ran {
    let dir = TestDir::new(&format!("tole-mission-cap-{tag}"));
    let base = spawn_mock(finish_at, poll);
    run_in(&dir, &base, &["--max-steps", &max_steps.to_string()], None)
}

/// `tole mission` against `base` in `dir`, with `flags`; `resume` continues
/// that session of the same `dir` instead of starting a new one.
fn run_in(dir: &TestDir, base: &str, flags: &[&str], resume: Option<&str>) -> Ran {
    run_in_cfg(dir, base, flags, resume, None)
}

/// The same, with an owner-set `mission.turn_cap_trips` in the home's user
/// config (`None` = no config file, the default patience).
fn run_in_cfg(
    dir: &TestDir,
    base: &str,
    flags: &[&str],
    resume: Option<&str>,
    turn_cap_trips: Option<u64>,
) -> Ran {
    let sessions = dir.join("sessions");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let env: Vec<(&str, String)> = [
        ("TOLE_BASE_URL", base.to_string()),
        ("TOLE_MODEL", "mock-model".to_string()),
        ("TOLE_API_KEY", "sk-test".to_string()),
    ]
    .to_vec();
    let env_ref: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &dir.join("home"), &env_ref);
    if let Some(n) = turn_cap_trips {
        let cfg = dir.join("home").join("tole");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("config.toml"),
            format!("[mission]\nturn_cap_trips = {n}\n"),
        )
        .unwrap();
    }
    cmd.args(["mission", "-s", sessions.to_str().unwrap(), "--yes"])
        .args(flags);
    if let Some(id) = resume {
        cmd.args(["--resume", id]);
    }
    cmd.arg("write the change")
        .current_dir(&work)
        .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    Ran {
        out: String::from_utf8_lossy(&o.stdout).into(),
        err: String::from_utf8_lossy(&o.stderr).into(),
        code: o.status.code().unwrap_or(-1),
    }
}

/// AC1 + AC5: a first turn that uses all 32 steps does not end the mission;
/// the second turn completes it.
#[test]
fn a_first_turn_at_the_step_cap_is_followed_by_a_completing_turn() {
    let r = run_mission("continue", TURN_CAP, false, 120);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 2, "{}", r.out);
    assert_eq!(r.count("steps:"), TURN_CAP as u64 + 1, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/3)"), "{}", r.err);
}

/// AC2 + AC4: a model that never finishes a turn is stopped after
/// `turn_cap_trips` capped turns in a row, with a status that names the cap
/// (not a mission budget), and the session stays a normal durable one.
#[test]
fn consecutive_capped_turns_stop_with_a_status_naming_the_turn_cap() {
    let r = run_mission("cap", usize::MAX, false, 200);
    assert_ne!(r.code, 0, "an unfinished mission exits nonzero: {}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert_eq!(r.count("steps:"), TRIPS * TURN_CAP as u64, "{}", r.out);
    assert!(r.err.contains("32-step cap (3/3)"), "{}", r.err);
}

/// AC3: a mission step budget below the per-turn cap still ends the mission
/// (as the budget, not as the cap), after the one turn that spent it.
#[test]
fn a_mission_step_budget_below_the_turn_cap_still_ends_the_mission() {
    let r = run_mission("budget", usize::MAX, false, 10);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
}

/// The mission budgets win over the cap count: with `--max-steps 96` the third
/// capped turn also spends the budget, and the mission says so.
#[test]
fn a_spent_mission_budget_is_reported_before_the_turn_cap() {
    let r = run_mission("budget-wins", usize::MAX, false, TRIPS * TURN_CAP as u64);
    assert_eq!(r.status(), "exhausted_steps", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
}

/// The poll budget (120 `job_poll`s in one turn, a model correctly waiting) also
/// settles a turn as `BudgetExhausted`, but it is not the step cap: the mission
/// stops as before (`stopped`), is not nudged to stop gathering information and
/// does not count toward `exhausted_turn_cap`.
#[cfg(feature = "shell-tools")] // `job_poll` is a shell tool: the bare profile has no such tool to call
#[test]
fn the_poll_budget_is_not_a_step_cap() {
    let r = run_mission("poll", usize::MAX, true, 500);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), 120, "{}", r.out);
    assert!(!r.err.contains("step cap"), "{}", r.err);
}

/// A turn that ends in a final answer resets the count: with the mock's script
/// 2 capped turns, a final answer without the marker, 2 more capped turns, then
/// the marker, the mission completes. Without the reset the fourth capped turn
/// would be the third in total, and it would end as `exhausted_turn_cap`.
#[test]
fn a_finished_turn_resets_the_capped_turn_count() {
    let two = 2 * TURN_CAP;
    let dir = TestDir::new("tole-mission-cap-reset");
    let base = spawn_script(1, move |n| match n {
        n if n < two || (two < n && n <= 2 * two) => todo(n),
        n if n == two => Reply::Final("Read everything, nothing written yet."),
        _ => DONE,
    });
    let r = run_in(&dir, &base, &["--max-steps", "200"], None);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    assert_eq!(r.status(), "complete", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 6, "{}", r.out);
    assert!(r.err.contains("32-step cap (2/3)"), "{}", r.err);
    assert!(!r.err.contains("(3/3)"), "{}", r.err);
}

/// A spent token budget is reported as `exhausted_tokens` even when it
/// coincides with the third capped turn (100 tokens a step, 3 x 32 steps).
#[test]
fn a_spent_token_budget_is_reported_before_the_turn_cap() {
    let dir = TestDir::new("tole-mission-cap-tokens");
    let base = spawn_script(100, todo);
    let budget = (TRIPS * TURN_CAP as u64 * 100).to_string();
    let r = run_in(
        &dir,
        &base,
        &["--max-steps", "500", "--max-tokens", &budget],
        None,
    );
    assert_eq!(r.status(), "exhausted_tokens", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
}

/// The loop guard of a turn (the same call three times) is not a step cap: the
/// mission ends as `stopped` after that one turn, with no nudge and no count.
#[test]
fn the_loop_guard_still_ends_the_mission() {
    let dir = TestDir::new("tole-mission-cap-loop");
    let same = json!({"todos": [{"content": "again", "status": "in_progress"}]});
    let base = spawn_script(1, move |_| Reply::Tool("todo_write", same.clone()));
    let r = run_in(&dir, &base, &["--max-steps", "200"], None);
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "stopped", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert!(r.err.contains("LoopDetected"), "{}", r.err);
    assert!(!r.err.contains("step cap"), "{}", r.err);
}

/// `--resume` after `exhausted_turn_cap`: the step budget counts the whole
/// session (96 steps already used), the capped-turn count starts again for the
/// new process, and a resumed mission still ends as `complete` when the model
/// finishes. A new `--max-steps` bounds the resumed run too.
#[test]
fn resume_after_the_turn_cap_is_bounded_by_the_session_budget() {
    let dir = TestDir::new("tole-mission-cap-resume");
    let first = run_in(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "200"],
        None,
    );
    assert_eq!(first.status(), "exhausted_turn_cap", "{}", first.out);
    assert_eq!(first.count("steps:"), TRIPS * TURN_CAP as u64);
    let id = first.session().to_string();

    // One more capped turn spends the 128-step budget: its own status, and
    // the count of this process is 1 of 3, not 4.
    let second = run_in(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "128"],
        Some(&id),
    );
    assert_eq!(second.session(), id, "{}", second.out);
    assert_eq!(
        second.status(),
        "exhausted_steps",
        "{}\n{}",
        second.out,
        second.err
    );
    assert_eq!(second.count("turns:"), 1, "{}", second.out);
    assert_eq!(
        second.count("steps:"),
        4 * TURN_CAP as u64,
        "{}",
        second.out
    );
    assert!(second.err.contains("32-step cap (1/3)"), "{}", second.err);

    // A model that finishes completes the resumed mission.
    let third = run_in(
        &dir,
        &spawn_mock(0, false),
        &["--max-steps", "200"],
        Some(&id),
    );
    assert_eq!(third.code, 0, "{}\n{}", third.out, third.err);
    assert_eq!(third.status(), "complete", "{}\n{}", third.out, third.err);
}

/// The same loop answers `POST /missions` (one capability, every face): a first
/// turn at the cap is followed by a second one that completes.
#[cfg(feature = "shell-tools")]
#[test]
fn the_serve_face_continues_after_a_capped_turn_too() {
    let serve = Serve::spawn_with_args(&spawn_mock(TURN_CAP, false), &["--allow", "todo_write"]);
    let (code, v) = serve.http(
        "POST",
        "/missions",
        Some(&json!({"goal": "write the change", "max_steps": 120}).to_string()),
    );
    assert_eq!(code, 202, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let done = loop {
        let (code, v) = serve.http("GET", &format!("/missions/{id}"), None);
        assert_eq!(code, 200, "{v}");
        if v["running"] == false {
            break v;
        }
        assert!(std::time::Instant::now() < end, "mission did not end: {v}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert_eq!(done["status"], "complete", "{done}");
    assert_eq!(done["turns"], 2, "{done}");
    assert_eq!(done["steps"], TURN_CAP as u64 + 1, "{done}");
}

/// AC2 with `mission.turn_cap_trips = 1`: the FIRST capped turn ends the
/// mission as `exhausted_turn_cap` — the owner's patience is one turn.
#[test]
fn a_turn_cap_trips_of_one_stops_after_the_first_capped_turn() {
    let dir = TestDir::new("tole-mission-cap-trips1");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "200"],
        None,
        Some(1),
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), 1, "{}", r.out);
    assert_eq!(r.count("steps:"), TURN_CAP as u64, "{}", r.out);
    assert!(r.err.contains("32-step cap (1/1)"), "{}", r.err);
}

/// AC2 default: without the key the patience is exactly what it always was
/// (`DEFAULT_TURN_CAP_TRIPS` capped turns, `(3/3)` on stderr).
#[test]
fn the_unset_key_keeps_the_default_patience_of_three() {
    let dir = TestDir::new("tole-mission-cap-trips-default");
    let r = run_in_cfg(
        &dir,
        &spawn_mock(usize::MAX, false),
        &["--max-steps", "500"],
        None,
        None,
    );
    assert_ne!(r.code, 0, "{}", r.out);
    assert_eq!(r.status(), "exhausted_turn_cap", "{}\n{}", r.out, r.err);
    assert_eq!(r.count("turns:"), TRIPS, "{}", r.out);
    assert!(r.err.contains("32-step cap (3/3)"), "{}", r.err);
}

/// `turn_cap_trips = 0` is refused: a mission that tolerates nothing would
/// stop before its first turn.
#[test]
fn a_turn_cap_trips_of_zero_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips0");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(cfg.join("config.toml"), "[mission]\nturn_cap_trips = 0\n").unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("mission.turn_cap_trips"), "{}", err);
}

/// A value above u32::MAX is refused at validation (the loop stores the trip
/// count as u32; 2^32 would truncate to 0 after validation otherwise).
#[test]
fn a_turn_cap_trips_above_u32_is_refused() {
    let dir = TestDir::new("tole-mission-cap-trips-u32");
    let mut cmd = common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.join("home"),
        &[
            ("TOLE_BASE_URL", "http://127.0.0.1:1/v1"),
            ("TOLE_MODEL", "mock-model"),
            ("TOLE_API_KEY", "sk-test"),
        ],
    );
    let cfg = dir.join("home").join("tole");
    std::fs::create_dir_all(&cfg).unwrap();
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(
        cfg.join("config.toml"),
        format!("[mission]\nturn_cap_trips = {}\n", u64::from(u32::MAX) + 1),
    )
    .unwrap();
    cmd.args([
        "mission",
        "-s",
        dir.join("sessions").to_str().unwrap(),
        "--yes",
    ])
    .arg("write the change")
    .current_dir(&work)
    .stdin(Stdio::null());
    let o = cmd.output().expect("run tole");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{}", err);
    assert!(err.contains("at most"), "{}", err);
}
