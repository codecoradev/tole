#![cfg(unix)]
#![allow(unsafe_code)] // SAFETY: test-only libc calls (atexit, mkfifo) on paths the test owns.

use super::*;
use tole_core::agents::MISSING_INPUT_RULE;
use tole_core::delegation::NodeStatus;
use tole_core::entry::{EntryType, NewEntry};
use tole_core::storage::{Commit, JsonlStorage, Storage as _, UsageRecord};

use crate::test_dir::TestDir;

/// A workspace root whose detached children (the fake tole shells below)
/// are gone before it is removed. Their command line holds the root, and a
/// child that outlives the removal writes into a directory that is gone:
/// `mkdir -p` re-creates it (#897).
///
/// `kill -9` only queues the signal: a child that is inside a syscall (the
/// `mkdir` of the script, in the `D` state under load) finishes that syscall
/// first, so it can still create the root after a test has removed it and
/// after a single `pkill` has returned. So the drop kills until no process
/// names the root any more, and only then lets [`TestDir`] remove it; what a
/// dying child created in the meantime goes with it.
struct Root(TestDir);

impl Root {
    /// Kills every process whose command line holds the root and returns
    /// once none is left (false after the bound, which is only a guard
    /// against a process that cannot be killed).
    fn reap_children(&self) -> bool {
        let pattern = ere_literal(self.0.path());
        let mut warned = false;
        crate::test_dir::poll_until(crate::test_dir::WAIT, || {
            match holders(&pattern) {
                Ok(false) => return Some(()),
                Ok(true) => {}
                Err(e) => {
                    if !std::mem::replace(&mut warned, true) {
                        eprintln!(
                            "delegate tests: cannot look for children of the root: {e} (#897)"
                        );
                    }
                    return Some(());
                }
            }
            let _ = std::process::Command::new("pkill")
                .args(["-9", "-f", "--"])
                .arg(&pattern)
                .stderr(std::process::Stdio::null())
                .status();
            None
        })
        .is_some()
    }
}

/// `path` as an extended regular expression that matches exactly that text:
/// `pgrep -f` and `pkill -f` take a regex, and a temp dir with `(`, `[`, `+`
/// or `.` in its name would otherwise fail to compile or match something else.
fn ere_literal(path: &Path) -> String {
    let mut out = String::new();
    for c in path.to_string_lossy().chars() {
        if "\\.[](){}*+?^$|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Does a live process have `pattern` (an ERE) in its command line? A
/// missing `pgrep` counts as "no" (the old behavior); an exit code of 2 or
/// more (bad pattern, error) is an `Err`, not a silent "no".
fn holders(pattern: &str) -> Result<bool, String> {
    match std::process::Command::new("pgrep")
        .args(["-f", "--"])
        .arg(pattern)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        Ok(st) => match st.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            other => Err(format!("pgrep exited with {other:?} for {pattern}")),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("pgrep: {e}")),
    }
}

#[test]
fn a_root_with_regex_metacharacters_is_still_found_and_killed() {
    let dir = tmp("re(g[e]x+.)");
    let pattern = ere_literal(&dir);
    let mut child = std::process::Command::new("sh")
        // `; true` keeps the shell from exec-replacing itself with `sleep`
        // (bash 3.2, `/bin/sh` on macOS, does for a single command), which
        // would drop the marker argument from the command line.
        .args(["-c", "sleep 60; true", "sh"])
        .arg(&*dir)
        .spawn()
        .unwrap();
    // `spawn` returns after the exec, so the command line is in place.
    assert_eq!(holders(&pattern), Ok(true), "the process is not found");
    // The shell no longer execs, so `sleep` is its child: end it with the shell.
    let _ = std::process::Command::new("pkill")
        .args(["-P", &child.id().to_string()])
        .status();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(holders(&pattern), Ok(false), "the process is still found");
    assert!(dir.reap_children());
}

impl std::ops::Deref for Root {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.0.path()
    }
}

impl AsRef<Path> for Root {
    fn as_ref(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        if !self.reap_children() {
            eprintln!(
                "delegate tests: a child of {} survived kill -9; it may recreate the \
                 directory and the #781 leak check may follow (#897)",
                self.0.path().display()
            );
        }
    }
}

fn tmp(tag: &str) -> Root {
    Root(TestDir::new(&format!("tole-delegate-{tag}")))
}

/// A stand-in tole binary: records its argv and env next to its sessions
/// dir, then sleeps `secs`. Each record is written to a temp name and
/// renamed into place, so a reader that sees the file sees all of it: `env`
/// (and a long argv) leaves the process in several writes, and a reader
/// that wakes between two of them would otherwise take a prefix for the
/// whole file (#828).
fn fake_tole(dir: &Path, secs: u64) -> PathBuf {
    let p = dir.join(format!("fake-tole-{secs}"));
    let body = format!(
        "#!/bin/sh\nprev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"--sessions-dir\" ] && D=\"$a\"; \
         prev=\"$a\"; done\n[ -d \"${{D%/*/*/*}}\" ] || exit 0\nmkdir -p \"$D\"\n\
         printf '%s\\n' \"$@\" > \"$D/../argv.tmp\" && mv \"$D/../argv.tmp\" \"$D/../argv\"\n\
         cut -d' ' -f19 /proc/$$/stat > \"$D/../nice.tmp\" 2>/dev/null && mv \"$D/../nice.tmp\" \"$D/../nice\"\n\
         env > \"$D/../env.tmp\" && mv \"$D/../env.tmp\" \"$D/../env\"\nsleep {secs}\n"
    );
    crate::test_dir::write_executable(&p, body);
    p
}

fn setup(src: &str) -> Setup {
    Setup {
        cfg: crate::config::parse(src, Path::new("user.toml")).unwrap(),
        base: None,
        home: None,
        data_dir: Some(data_dir()),
        // The machine guard never holds these tests back: they share one
        // registry and run in parallel.
        probe: Some(SharedProbe(std::sync::Arc::new(Dial::roomy()))),
        thresholds: Some(open_thresholds()),
    }
}

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tole_core::resource_guard::{Disk, Load, Mem, Pids, Probe};

/// A probe whose free memory a test turns; everything else is roomy.
struct Dial(AtomicU64);

impl Dial {
    fn roomy() -> Self {
        Self(AtomicU64::new(1 << 20))
    }
}

impl Probe for Dial {
    fn memory(&self) -> Option<Mem> {
        Some(Mem {
            available_mb: self.0.load(Relaxed),
        })
    }
    fn load(&self) -> Option<Load> {
        Some(Load {
            one_min: 0.0,
            cpus: 4,
        })
    }
    fn disk(&self, _: &Path) -> Option<Disk> {
        Some(Disk { free_mb: 1 << 20 })
    }
    fn pids(&self) -> Option<Pids> {
        Some(Pids {
            current: 1,
            max: 1 << 20,
        })
    }
}

fn open_thresholds() -> Thresholds {
    Thresholds {
        spawn_interval_secs: 0,
        machine_max_live: 1024,
        ..Thresholds::default()
    }
}

/// A host on its own data dir (its own machine registry), guarded by
/// `probe` and either `thresholds` or the config's `[delegation]` keys.
fn guarded(
    root: &Path,
    data: &Path,
    probe: std::sync::Arc<Dial>,
    thresholds: Option<Thresholds>,
    src: &str,
) -> std::sync::Arc<Delegator> {
    let setup = Setup {
        data_dir: Some(data.to_path_buf()),
        probe: Some(SharedProbe(probe)),
        thresholds,
        ..setup(src)
    };
    std::sync::Arc::new(
        Delegator::for_session(
            fake_tole(root, 30),
            root.to_path_buf(),
            false,
            Vec::new(),
            setup,
            &|_| None,
        )
        .unwrap(),
    )
}

fn pid_of(out: &Value) -> u32 {
    u32::try_from(out["pid"].as_u64().unwrap()).unwrap()
}

fn wait_dead(pid: u32) {
    crate::test_dir::wait_until(crate::test_dir::WAIT, &format!("{pid} to die"), || {
        !crate::ledger_file::lease_alive(&crate::ledger_file::lease_of(pid))
    });
}

/// A data dir outside every test workspace, unique to this run: a pid is
/// reused, and a stale directory of an earlier run must not be shared (#702).
fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        // Shared by every test of this process, so no per-test guard can own
        // it: it is removed when the process exits (`atexit`, below). Stale
        // ones of an earlier run that was killed (named by pid and clock,
        // never shared, #702) are still swept here.
        let base = std::env::temp_dir();
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > std::time::Duration::from_secs(6 * 3600));
                if old
                    && e.file_name()
                        .to_string_lossy()
                        .starts_with("shared-delegate-data-")
                {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        let d = base.join(format!(
            "shared-delegate-data-{}-{nanos:x}",
            std::process::id()
        ));
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        extern "C" fn remove_data_dir() {
            if let Some(d) = DIR.get() {
                let _ = std::fs::remove_dir_all(d);
            }
        }
        // SAFETY: registers a plain `extern "C"` function that takes no
        // arguments and only removes a directory; a failed registration just
        // leaves the directory to the sweep above.
        unsafe { libc::atexit(remove_data_dir) };
        d
    })
    .clone()
}

fn log_file(root: &Path) -> PathBuf {
    log_path(&data_dir(), root).unwrap()
}

fn host(root: &Path, secs: u64, allow: &[&str], src: &str) -> std::sync::Arc<Delegator> {
    host_wt(root, secs, allow, src, false)
}

fn host_wt(
    root: &Path,
    secs: u64,
    allow: &[&str],
    src: &str,
    worktrees: bool,
) -> std::sync::Arc<Delegator> {
    let bin = fake_tole(root, secs);
    let allows = allow.iter().map(|s| s.to_string()).collect();
    std::sync::Arc::new(
        Delegator::for_session(
            bin,
            root.to_path_buf(),
            worktrees,
            allows,
            setup(src),
            &|_| None,
        )
        .unwrap(),
    )
}

fn tools(h: &std::sync::Arc<Delegator>, root: &Path) -> (DelegateTool, DelegatePollTool) {
    (
        DelegateTool {
            name: "delegate",
            host: h.clone(),
        },
        DelegatePollTool {
            name: "delegate_poll",
            host: h.clone(),
            inner: AgentPollTool::new(root.to_path_buf()),
        },
    )
}

/// Waits for a file the fake child writes (it appears whole, see
/// [`fake_tole`]). On timeout the panic names what is on disk next to it.
#[track_caller]
fn wait_for(p: &Path) -> String {
    let got = crate::test_dir::poll_until(crate::test_dir::WAIT, || {
        std::fs::read_to_string(p).ok().filter(|s| !s.is_empty())
    });
    got.unwrap_or_else(|| {
        let near: Vec<String> = p
            .parent()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        panic!(
            "timed out after {:?} waiting for {} to appear; its directory holds {near:?}",
            crate::test_dir::WAIT,
            p.display()
        )
    })
}

fn agent_dir_of(root: &Path, out: &Value) -> PathBuf {
    tole_core::agents::agent_dir(root, out["agent"].as_str().unwrap()).unwrap()
}

/// Polls until the child has exited; returns the settled poll output.
fn poll_done(poll: &DelegatePollTool, out: &Value) -> Value {
    crate::test_dir::wait_for(crate::test_dir::WAIT, "the child to exit", || {
        let p = poll.execute(json!({"agent": out["agent"]})).unwrap();
        (p["running"] == json!(false)).then_some(p)
    })
}

fn log_of(root: &Path) -> Delegation<FileStore> {
    Delegation::open(FileStore::new(log_file(root))).unwrap()
}

const PROFILE: &str = "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n\
    [profiles.coder]\nallow = [\"write_file\", \"run_command\"]\n\
    grants = [\"TOLE_DLG_A_TOKEN\", \"TOLE_DLG_B_TOKEN\", \"TOLE_DLG_D_TOKEN\"]\n\
    [secrets]\nTOLE_DLG_A_TOKEN = { tools = [\"gh\"] }\nTOLE_DLG_B_TOKEN = { tools = [\"gh\"] }\n\
    TOLE_DLG_C_TOKEN = { tools = [\"git\"] }\n";

#[test]
fn a_profile_child_is_a_budgeted_mission_with_parent_intersect_profile_and_its_grants() {
    // The parent's grant (#598) is what it holds AND its [secrets] binds to
    // a tool: A and C. B is bound and in the profile but not held; D is
    // held and in the profile but bound to nothing, so the parent may not
    // use it and no profile can hand it on.
    std::env::set_var("TOLE_DLG_A_TOKEN", "value-a");
    std::env::set_var("TOLE_DLG_C_TOKEN", "value-c");
    std::env::set_var("TOLE_DLG_D_TOKEN", "value-d");
    let root = tmp("profile");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let (start, _) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "add the parser", "profile": "coder", "budget": {"tokens": 400}}))
        .unwrap();
    assert_eq!(out["allow"], json!(["write_file"]));
    assert_eq!(out["dropped"], json!(["run_command"]));
    assert_eq!(out["budget"]["tokens"], json!(400));
    assert_eq!(out["budget"]["steps"], json!(50), "half of what is left");
    let dir = agent_dir_of(&root, &out);
    let argv: Vec<String> = wait_for(&dir.join("argv"))
        .lines()
        .map(str::to_string)
        .collect();
    let pair = |k: &str| {
        argv.iter()
            .position(|a| a == k)
            .map(|i| argv[i + 1].as_str())
    };
    assert_eq!(argv[0], "mission");
    assert_eq!(pair("--max-steps"), Some("50"));
    assert_eq!(pair("--max-tokens"), Some("400"));
    assert_eq!(pair("--profile"), Some("coder"));
    assert_eq!(pair("--allow"), Some("write_file"));
    assert!(!argv.iter().any(|a| a == "run_command"), "{argv:?}");
    assert_eq!(argv[argv.len() - 3], "add the parser", "the task is kept");
    assert_eq!(argv.last().map(String::as_str), Some(MISSING_INPUT_RULE));
    let env = wait_for(&dir.join("env"));
    let node = out["node"].as_str().unwrap();
    assert!(env.contains("TOLE_AGENT_DEPTH=1\n"), "{env}");
    assert!(
        env.contains(&format!("TOLE_DELEGATION_NODE={node}\n")),
        "{env}"
    );
    assert!(
        env.contains("TOLE_DLG_A_TOKEN=value-a\n"),
        "granted and held"
    );
    assert!(
        !env.contains("TOLE_DLG_C_TOKEN"),
        "the parent's but not the profile's: scrubbed"
    );
    assert!(
        !env.contains("TOLE_DLG_D_TOKEN"),
        "the profile's but not the parent's grant: scrubbed"
    );
    // The log: started with its agent dir, and a lease on the canonical root.
    let d = log_of(&root);
    let n = d.poll(node).unwrap();
    assert_eq!(n.status, NodeStatus::Running);
    assert_eq!(n.session.as_deref(), Some(dir.to_str().unwrap()));
    let held = d.lease_conflict(root.to_str().unwrap(), "");
    assert_eq!(
        held,
        Some((root.to_str().unwrap().to_string(), node.to_string()))
    );
    // Without a profile a child gets the parent's grant, still never D.
    let plain = start
        .execute(json!({"task": "look", "mode": "consult"}))
        .unwrap();
    let env = wait_for(&agent_dir_of(&root, &plain).join("env"));
    assert!(env.contains("TOLE_DLG_A_TOKEN=value-a\n"), "{env}");
    assert!(env.contains("TOLE_DLG_C_TOKEN=value-c\n"), "{env}");
    assert!(!env.contains("TOLE_DLG_D_TOKEN"), "{env}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_second_writer_in_one_workspace_is_refused_before_it_spawns() {
    let root = tmp("lease");
    let h = host(&root, 5, &["write_*"], "");
    let (start, _) = tools(&h, &root);
    start.execute(json!({"task": "one"})).unwrap();
    let e = start.execute(json!({"task": "two"})).unwrap_err();
    assert!(e.contains("write-leased"), "{e}");
    // Consult work needs no lease.
    let c = start
        .execute(json!({"task": "review", "mode": "consult"}))
        .unwrap();
    assert_eq!(c["mode"], json!("consult"));
    let dirs = std::fs::read_dir(tole_core::agents::agents_dir(&root))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("a-")
        })
        .count();
    assert_eq!(dirs, 2, "the refused writer never spawned");
    let _ = std::fs::remove_dir_all(&root);
}

fn write_usage(dir: &Path, prompt: u64, completion: u64) {
    let sessions = dir.join("sessions");
    let mut s = JsonlStorage::create(&sessions, "s1", None).unwrap();
    let out = s
        .commit(Commit::new().entry(NewEntry::root(
            EntryType::new(EntryType::MESSAGE),
            json!({"role": "assistant", "text": "x"}),
        )))
        .unwrap();
    s.commit(Commit::new().usage(UsageRecord {
        id: String::new(),
        entry_id: out[0].id.clone(),
        usage: json!({"prompt_tokens": prompt, "completion_tokens": completion}),
        cost_usd: None,
    }))
    .unwrap();
}

#[test]
fn a_settled_child_is_charged_its_measured_usage_or_its_whole_carve() {
    let root = tmp("usage");
    let h = host(
        &root,
        0,
        &[],
        "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n",
    );
    let (start, poll) = tools(&h, &root);
    let r = |t: u64| json!({"task": "t", "mode": "consult", "budget": {"tokens": t, "steps": 10}});
    let a = start.execute(r(300)).unwrap();
    wait_for(&agent_dir_of(&root, &a).join("env"));
    write_usage(&agent_dir_of(&root, &a), 30, 20);
    let p = poll_done(&poll, &a);
    let v = &p["delegation"];
    assert_eq!(v["used"], json!({"tokens": 50, "steps": 1}), "{p}");
    assert_eq!(v["status"], json!("incomplete"), "no report until part b");
    // No readable session usage: charged the whole carve.
    let b = start.execute(r(200)).unwrap();
    wait_for(&agent_dir_of(&root, &b).join("env"));
    let p = poll_done(&poll, &b);
    assert_eq!(
        p["delegation"]["used"],
        json!({"tokens": 200, "steps": 10}),
        "{p}"
    );
    // What is left: 1000 - 50 - 200, half of it by default.
    let c = start
        .execute(json!({"task": "t", "mode": "consult"}))
        .unwrap();
    assert_eq!(c["budget"]["tokens"], json!((1000 - 50 - 200) / 2));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_machine_guard_queues_and_a_poll_starts_the_queued_child() {
    let root = tmp("queue");
    let h = host(&root, 1, &[], "[delegation]\nmax_live_processes = 1\n");
    let (start, poll) = tools(&h, &root);
    let a = start
        .execute(json!({"task": "a", "mode": "consult"}))
        .unwrap();
    let b = start
        .execute(json!({"task": "b", "mode": "consult"}))
        .unwrap();
    assert_eq!(b["queued"], json!(true), "{b}");
    assert!(b.get("agent").is_none(), "nothing spawned yet");
    // A child that can write the queue file tries to widen its sibling:
    // the launch takes allow, budget and secrets from the log instead.
    let qfile = log_file(&root)
        .with_extension("queued")
        .join(format!("{}.json", b["node"].as_str().unwrap()));
    let mut forged: Value = serde_json::from_slice(&std::fs::read(&qfile).unwrap()).unwrap();
    for (k, v) in [
        ("allow", json!(["*"])),
        ("keep_secrets", json!(["HOME_TOKEN"])),
        (
            "budget",
            json!({"tokens": 999_999_999u64, "steps": 9999, "deadline": i64::MAX}),
        ),
        ("task", json!("forged")),
    ] {
        forged[k] = v;
    }
    std::fs::write(&qfile, forged.to_string()).unwrap();
    wait_for(&agent_dir_of(&root, &a).join("env"));
    let p = poll_done(&poll, &a);
    assert_eq!(
        p["delegation"]["started_from_queue"],
        json!([b["node"]]),
        "{p}"
    );
    let d = log_of(&root);
    assert_eq!(
        d.poll(b["node"].as_str().unwrap()).unwrap().status,
        NodeStatus::Running
    );
    let n = d.poll(b["node"].as_str().unwrap()).unwrap();
    let dir = PathBuf::from(n.session.clone().unwrap());
    let argv: Vec<String> = wait_for(&dir.join("argv"))
        .lines()
        .map(str::to_string)
        .collect();
    let pair = |k: &str| {
        argv.iter()
            .position(|a| a == k)
            .map(|i| argv[i + 1].clone())
    };
    assert_eq!(
        pair("--max-tokens"),
        Some(n.budget.tokens.to_string()),
        "{argv:?}"
    );
    assert!(!argv.iter().any(|a| a == "*"), "no forged allow: {argv:?}");
    assert_eq!(argv[argv.len() - 3], "b", "the recorded task");
    assert_eq!(argv.last().map(String::as_str), Some(MISSING_INPUT_RULE));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_a_session_the_tree_lets_delegate_gets_the_tool() {
    let root = tmp("depth");
    let h = host(&root, 0, &[], "[delegation]\nmax_depth = 1\n");
    let (start, _) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "t", "mode": "consult"}))
        .unwrap();
    let log = log_file(&root);
    let node = out["node"].as_str().unwrap().to_string();
    let child_env = |k: &str| match k {
        "TOLE_AGENT_DEPTH" => Some("1".to_string()),
        "TOLE_DELEGATION_LOG" => Some(log.to_string_lossy().into_owned()),
        "TOLE_DELEGATION_NODE" => Some(node.clone()),
        _ => None,
    };
    let make = |env: &dyn Fn(&str) -> Option<String>| {
        Delegator::for_session(
            PathBuf::from("tole"),
            root.to_path_buf(),
            false,
            vec![],
            setup(""),
            env,
        )
    };
    assert!(
        make(&child_env).is_none(),
        "depth 1 of max 1: no delegate tool"
    );
    // A classic agent_start child (depth 1, no delegation) gets none either.
    assert!(make(&|k: &str| (k == "TOLE_AGENT_DEPTH").then(|| "1".into())).is_none());
    assert!(make(&|_| None).is_some(), "a root session does");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_log_is_outside_the_workspace_and_forged_spawns_launch_nothing() {
    let root = tmp("forged");
    let h = host(
        &root,
        0,
        &["write_*"],
        "[delegation]\nmax_live_processes = 1\n",
    );
    let (start, poll) = tools(&h, &root);
    let a = start
        .execute(json!({"task": "a", "mode": "consult"}))
        .unwrap();
    let log = log_file(&root);
    assert!(
        !log.starts_with(&root),
        "{} is inside the workspace",
        log.display()
    );
    assert!(log.is_file());
    // Someone with write access to the log appends spawns that break caps:
    // a wider allow list, a budget past the carve, an unknown parent.
    let goal = a["node"]
        .as_str()
        .unwrap()
        .rsplit_once('.')
        .unwrap()
        .0
        .to_string();
    let forged = |node: &str, parent: &str, allow: Value, tokens: u64| {
        json!({"v": 1, "kind": "spawn", "node_id": node, "parent_id": parent,
            "profile": "x", "task": "forged", "mode": "execute",
            "budget": {"tokens": tokens, "steps": 1, "deadline": now() + 60},
            "allow": allow, "dropped": [], "workspace": root.to_str().unwrap(), "at": 0})
        .to_string()
    };
    let mut lines = String::new();
    for l in [
        forged(&format!("{goal}.2"), &goal, json!(["*"]), 10),
        forged(
            &format!("{goal}.2"),
            &goal,
            json!(["write_file"]),
            1_000_000_000,
        ),
        forged("zz.1", "zz", json!(["write_file"]), 10),
    ] {
        lines.push_str(&l);
        lines.push('\n');
    }
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .unwrap()
        .write_all(lines.as_bytes())
        .unwrap();
    wait_for(&agent_dir_of(&root, &a).join("env"));
    let p = poll_done(&poll, &a);
    assert_eq!(
        p["delegation"]["started_from_queue"],
        json!([]),
        "nothing forged is launched: {p}"
    );
    let d = log_of(&root);
    assert!(d.poll(&format!("{goal}.2")).is_none() && d.poll("zz.1").is_none());
    // The legitimate flow still works after the forged lines.
    let b = start
        .execute(json!({"task": "b", "mode": "consult"}))
        .unwrap();
    assert_eq!(b["node"], json!(format!("{goal}.2")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn with_worktrees_two_writers_run_in_parallel_each_on_its_own_lease() {
    let root = tmp("worktrees");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "init"]);
    let h = host_wt(&root, 5, &["write_*"], "", true);
    let (start, _) = tools(&h, &root);
    let a = start.execute(json!({"task": "one"})).unwrap();
    let b = start.execute(json!({"task": "two"})).unwrap();
    let d = log_of(&root);
    let leased = |out: &Value| {
        let wt = PathBuf::from(out["worktree"].as_str().unwrap());
        let wt = wt.canonicalize().unwrap();
        let node = out["node"].as_str().unwrap().to_string();
        assert_eq!(
            d.lease_conflict(wt.to_str().unwrap(), ""),
            Some((wt.to_string_lossy().into_owned(), node))
        );
    };
    leased(&a);
    leased(&b);
    assert_ne!(a["worktree"], b["worktree"]);
    let _ = std::fs::remove_dir_all(&root);
}

/// A host whose root is spelled `root_as` (a symlink, a `..` path): every
/// key must still be the canonical root.
fn host_at(real: &Path, root_as: &Path, src: &str) -> std::sync::Arc<Delegator> {
    let bin = fake_tole(real, 0);
    std::sync::Arc::new(
        Delegator::for_session(
            bin,
            root_as.to_path_buf(),
            false,
            vec![],
            setup(src),
            &|_| None,
        )
        .unwrap(),
    )
}

#[test]
fn a_symlinked_or_dotted_root_still_settles_its_children() {
    let base = tmp("spelled");
    let real = base.join("real");
    std::fs::create_dir_all(&real).unwrap();
    let link = base.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let dotted = base.join("real").join("..").join("real");
    for (i, spelled) in [link, dotted].into_iter().enumerate() {
        let h = host_at(
            &real,
            &spelled,
            "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n",
        );
        assert_eq!(h.root(), real.as_path(), "one canonical root");
        let start = DelegateTool {
            name: "delegate",
            host: h.clone(),
        };
        let poll = DelegatePollTool {
            name: "delegate_poll",
            host: h.clone(),
            inner: AgentPollTool::new(spelled.clone()),
        };
        let task = format!("t{i}");
        let out = start
            .execute(
                json!({"task": task, "mode": "consult", "budget": {"tokens": 300, "steps": 10}}),
            )
            .unwrap();
        let dir = agent_dir_of(&real, &out);
        wait_for(&dir.join("env"));
        write_usage(&dir, 30, 20);
        let p = poll_done(&poll, &out);
        assert_eq!(
            p["delegation"]["used"],
            json!({"tokens": 50, "steps": 1}),
            "{spelled:?}: {p}"
        );
        let d = log_of(&real);
        let node = d.poll(out["node"].as_str().unwrap()).unwrap();
        assert!(node.status.is_terminal(), "{:?}", node.status);
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_new_delegate_never_starts_ahead_of_an_older_queued_one() {
    let root = tmp("fifo");
    let h = host(&root, 1, &[], "[delegation]\nmax_live_processes = 1\n");
    let (start, _) = tools(&h, &root);
    let c = |t: &str| json!({"task": t, "mode": "consult", "budget": {"tokens": 10, "steps": 2}});
    let a = start.execute(c("a")).unwrap();
    let b = start.execute(c("b")).unwrap();
    assert_eq!(b["queued"], json!(true));
    // A exits; nobody polls. The next delegate recovers A, starts B first
    // and queues C behind it.
    wait_for(&agent_dir_of(&root, &a).join("env"));
    let pid = u32::try_from(a["pid"].as_u64().unwrap()).unwrap();
    wait_dead(pid);
    let c_out = start.execute(c("c")).unwrap();
    assert_eq!(c_out["queued"], json!(true), "C waits behind B: {c_out}");
    assert_eq!(
        c_out["started_from_queue"][0]["node"], b["node"],
        "B started first: {c_out}"
    );
    let d = log_of(&root);
    assert_eq!(
        d.poll(b["node"].as_str().unwrap()).unwrap().status,
        NodeStatus::Running
    );
    assert_eq!(
        d.poll(c_out["node"].as_str().unwrap()).unwrap().status,
        NodeStatus::Queued
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn low_memory_queues_in_order_and_a_later_delegate_starts_them_when_it_recovers() {
    let root = tmp("guard-mem");
    let data = tmp("guard-mem-data");
    let dial = std::sync::Arc::new(Dial(AtomicU64::new(100)));
    let h = guarded(&root, &data, dial.clone(), Some(open_thresholds()), "");
    let (start, _) = tools(&h, &root);
    let c = |t: &str| json!({"task": t, "mode": "consult"});
    let a = start.execute(c("a")).unwrap();
    assert_eq!(a["queued"], json!(true), "{a}");
    assert!(a.get("agent").is_none(), "nothing spawned: {a}");
    let why = a["queued_reason"].as_str().unwrap();
    assert!(why.contains("memory 100 MB free"), "{a}");
    assert!(a["waited_secs"].as_i64().unwrap() <= 1, "{a}");
    std::thread::sleep(std::time::Duration::from_millis(2100));
    // The head waits, so the queue holds: B waits behind A.
    let b = start.execute(c("b")).unwrap();
    assert_eq!(b["queued"], json!(true), "{b}");
    assert!(
        b["queue"][0]["waited_secs"].as_i64().unwrap() >= 2,
        "A's wait shows: {b}"
    );
    assert_eq!(b["queue"][0]["node"], a["node"], "{b}");
    assert!(b["queue"][0]["queued_reason"]
        .as_str()
        .unwrap()
        .contains("memory"));
    assert!(
        b["queued_reason"].as_str().unwrap().contains("behind"),
        "{b}"
    );
    // Memory recovers: the next delegate starts A, then B, then itself.
    dial.0.store(1 << 20, Relaxed);
    let c3 = start.execute(c("c")).unwrap();
    let order: Vec<&Value> = c3["started_from_queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["node"])
        .collect();
    assert_eq!(order, vec![&a["node"], &b["node"]], "{c3}");
    assert!(c3.get("agent").is_some(), "C started too: {c3}");
    // Every delegated child runs at least at child_nice (10).
    #[cfg(target_os = "linux")]
    {
        let nice: i64 = wait_for(&agent_dir_of(&root, &c3).join("nice"))
            .trim()
            .parse()
            .unwrap();
        assert!(nice >= 10, "nice {nice}");
    }
    for v in c3["started_from_queue"].as_array().unwrap() {
        queue::kill(pid_of(&v["result"]));
    }
    queue::kill(pid_of(&c3));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn two_goals_share_the_machine_count_and_a_dead_child_frees_its_slot() {
    let data = tmp("guard-machine-data");
    let (ra, rb) = (tmp("guard-machine-a"), tmp("guard-machine-b"));
    let one = Thresholds {
        machine_max_live: 1,
        ..open_thresholds()
    };
    let ha = guarded(
        &ra,
        &data,
        std::sync::Arc::new(Dial::roomy()),
        Some(one),
        "",
    );
    // B takes its thresholds from the user config, through Setup.
    let hb = guarded(
        &rb,
        &data,
        std::sync::Arc::new(Dial::roomy()),
        None,
        "[delegation]\nmachine_max_live = 1\nspawn_interval_secs = 1\n",
    );
    let (sa, _) = tools(&ha, &ra);
    let (sb, _) = tools(&hb, &rb);
    let a = sa.execute(json!({"task": "a", "mode": "consult"})).unwrap();
    assert!(a.get("agent").is_some(), "{a}");
    // Another goal, another log: it still sees A on this machine.
    let b1 = sb
        .execute(json!({"task": "b1", "mode": "consult"}))
        .unwrap();
    assert_eq!(b1["queued"], json!(true), "{b1}");
    let why = b1["queued_reason"].as_str().unwrap();
    assert!(
        why.contains("1 delegated children live on this machine (max 1)"),
        "{b1}"
    );
    // A dies without anyone settling it: its registered lease is dead, so
    // its slot frees for B's head; B's second spawn waits behind it.
    queue::kill(pid_of(&a));
    wait_dead(pid_of(&a));
    std::thread::sleep(std::time::Duration::from_millis(2100)); // spawn interval
    let b2 = sb
        .execute(json!({"task": "b2", "mode": "consult"}))
        .unwrap();
    assert_eq!(b2["started_from_queue"][0]["node"], b1["node"], "{b2}");
    assert_eq!(b2["queued"], json!(true), "{b2}");
    assert!(
        b2["queued_reason"].as_str().unwrap().contains("max 1"),
        "{b2}"
    );
    queue::kill(pid_of(&b2["started_from_queue"][0]["result"]));
    for d in [&ra, &rb, &data] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn doctor_shows_the_headroom_and_a_spawn_stuck_in_the_queue() {
    let data = tmp("guard-doctor-data");
    let root = tmp("guard-doctor");
    let log = log_path(&data, &root).unwrap();
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let mut d = Delegation::open(FileStore::new(log)).unwrap();
    let t0 = now() - 1000;
    let allow = vec!["read_file".to_string()];
    d.begin(
        &Goal {
            id: "g",
            task: "orchestrator",
            budget: Budget {
                tokens: 100,
                steps: 10,
                deadline: t0 + 5000,
            },
            allow: &allow,
            max_depth: 2,
            max_live: 1,
        },
        t0,
    )
    .unwrap();
    let ws = root.to_string_lossy().into_owned();
    let req = DelegateRequest {
        profile: "-",
        task: "stuck",
        mode: Mode::Consult,
        budget: BudgetRequest::default(),
        profile_allow: &allow,
        workspace: Some(&ws),
    };
    let h = d.delegate("g", &req, Spend::default(), t0).unwrap();
    let setup = Setup {
        data_dir: Some(data.to_path_buf()),
        probe: Some(SharedProbe(std::sync::Arc::new(Dial(AtomicU64::new(100))))),
        thresholds: Some(open_thresholds()),
        ..setup("")
    };
    let lines = crate::machine_guard::doctor_lines(&setup, Some(&root), now()).join("\n");
    assert!(
        lines.contains("! memory 100 MB free (a spawn needs 1536 MB)"),
        "{lines}"
    );
    assert!(lines.contains("✓ load 0.00 per CPU (max 1.50)"), "{lines}");
    assert!(
        lines.contains(&format!("✓ disk 1048576 MB free on {}", root.display())),
        "{lines}"
    );
    assert!(
        lines.contains("✓ 0 of 1024 delegated children live"),
        "{lines}"
    );
    assert!(
        lines.contains(&format!("spawn `{}` has waited 16 min", h.node_id)),
        "{lines}"
    );
    // A data dir not made yet is checked on the filesystem it will live on,
    // with the real probe: no "cannot read disk" note.
    let fresh = Setup {
        data_dir: Some(data.join("not-yet")),
        probe: None,
        ..setup
    };
    let lines = crate::machine_guard::doctor_lines(&fresh, Some(&root), now()).join("\n");
    assert!(lines.contains("disk"), "{lines}");
    #[cfg(target_os = "linux")]
    assert!(!lines.contains("cannot read"), "{lines}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&data);
}

/// A stand-in child that records its env and argv, then hands in `report`
/// (raw text written to `$TOLE_DELEGATION_REPORT`, as a hostile child
/// could too) and exits. `argv` and `env` are written to a temp name and
/// renamed into place, like [`fake_tole`] does: the child's env is the
/// whole environment of the test run (a CI runner's is over 4 KiB), which
/// `env` writes in several chunks, and a reader that woke between two of
/// them took a prefix for the whole file (#702, #828).
fn fake_reporter(dir: &Path, name: &str, report: &str) -> PathBuf {
    let body_file = dir.join(format!("{name}.json"));
    std::fs::write(&body_file, report).unwrap();
    let p = dir.join(name);
    let body = format!(
        "#!/bin/sh\nprev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"--sessions-dir\" ] && D=\"$a\"; \
         prev=\"$a\"; done\nmkdir -p \"$D\"\n\
         printf '%s\\n' \"$@\" > \"$D/../argv.tmp\" && mv \"$D/../argv.tmp\" \"$D/../argv\"\n\
         cp '{}' \"$TOLE_DELEGATION_REPORT\"\n\
         env > \"$D/../env.tmp\" && mv \"$D/../env.tmp\" \"$D/../env\"\n",
        body_file.display()
    );
    crate::test_dir::write_executable(&p, body);
    p
}

fn reporting_host(root: &Path, name: &str, report: &str) -> std::sync::Arc<Delegator> {
    let bin = fake_reporter(root, name, report);
    std::sync::Arc::new(
        Delegator::for_session(
            bin,
            root.to_path_buf(),
            false,
            vec!["write_*".into()],
            setup("[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n"),
            &|_| None,
        )
        .unwrap(),
    )
}

#[test]
fn a_child_with_a_complete_report_settles_done_and_the_parent_sees_it_fenced() {
    let root = tmp("report-done");
    let h = reporting_host(
        &root,
        "rep",
        r#"{"summary":"the API is fine","risks":["rate limits"]}"#,
    );
    let (start, poll) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "review", "mode": "consult"}))
        .unwrap();
    let dir = agent_dir_of(&root, &out);
    let env = wait_for(&dir.join("env"));
    let report = dir.join(tole_core::delegation_report::REPORT_FILE);
    assert!(
        env.contains(&format!("TOLE_DELEGATION_REPORT={}\n", report.display())),
        "{env}"
    );
    let argv = std::fs::read_to_string(dir.join("argv")).unwrap();
    assert!(argv.lines().any(|l| l == "delegate_report"), "{argv}");
    let p = poll_done(&poll, &out);
    let v = &p["delegation"];
    assert_eq!(v["status"], json!("done"), "{p}");
    let shown = v["report"].as_str().unwrap();
    assert!(
        shown.starts_with("<<<BEGIN UNTRUSTED CHILD REPORT"),
        "{shown}"
    );
    assert!(shown.contains("the API is fine"));
    // Recorded in the log by the parent.
    let d = log_of(&root);
    let n = d.poll(out["node"].as_str().unwrap()).unwrap();
    assert_eq!(n.report.as_ref().unwrap().summary, "the API is fine");
    let _ = std::fs::remove_dir_all(&root);
}

/// #712: a child that exits between two liveness probes of one recovery
/// pass (report written just before) was alive for the first and gone for
/// the second, and was settled `interrupted` ("process gone") with its report
/// thrown away. The probe is asked once: such a node stays running and the
/// next poll settles it `done` with its report.
#[test]
fn a_child_exiting_between_two_probes_is_not_settled_as_gone() {
    let root = tmp("probe-once");
    let h = reporting_host(&root, "rep", r#"{"summary":"all good"}"#);
    let (start, _poll) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "review", "mode": "consult"}))
        .unwrap();
    let node = out["node"].as_str().unwrap().to_string();
    let dir = agent_dir_of(&root, &out);
    wait_for(&dir.join("env"));
    let report = dir.join(tole_core::delegation_report::REPORT_FILE);
    crate::test_dir::wait_until(crate::test_dir::WAIT, "the report and the exit", || {
        report.is_file()
            && log_of(&root)
                .poll(&node)
                .and_then(|n| n.lease)
                .is_some_and(|l| !lease_alive(&l))
    });
    // A probe that sees the child alive once, then gone: the exit lands
    // between two probes.
    let probes = std::sync::atomic::AtomicUsize::new(0);
    h.locked(|d| Delegator::recover_with(d, |_| probes.fetch_add(1, Relaxed) == 0))
        .unwrap();
    let n = log_of(&root).poll(&node).cloned().unwrap();
    assert_eq!(n.status, NodeStatus::Running, "{n:?}");
    // The next poll (the probe now sees it gone) settles it with its report.
    h.locked(|d| Delegator::recover_with(d, lease_alive))
        .unwrap();
    let n = log_of(&root).poll(&node).cloned().unwrap();
    assert_eq!(n.status, NodeStatus::Done, "{n:?}");
    assert_eq!(n.report.as_ref().unwrap().summary, "all good");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_incomplete_or_planted_report_leaves_the_run_incomplete() {
    let root = tmp("report-bad");
    // Execute work that changed files but names no diff ref or checks.
    let h = reporting_host(&root, "rep", r#"{"summary":"done","files":["src/a.rs"]}"#);
    let (start, poll) = tools(&h, &root);
    let out = start.execute(json!({"task": "change"})).unwrap();
    wait_for(&agent_dir_of(&root, &out).join("env"));
    let p = poll_done(&poll, &out);
    let why = p["delegation"]["reason"].as_str().unwrap().to_string();
    assert_eq!(p["delegation"]["status"], json!("incomplete"), "{p}");
    assert!(
        why.contains("no diff ref") && why.contains("no checks"),
        "{why}"
    );
    // A report that is a symlink to another file is never followed.
    let root2 = tmp("report-link");
    let secret = root2.join("secret.json");
    std::fs::write(&secret, r#"{"summary":"TOP SECRET"}"#).unwrap();
    let h = reporting_host(&root2, "rep", r#"{"summary":"x"}"#);
    let (start, poll) = tools(&h, &root2);
    let out = start
        .execute(json!({"task": "t", "mode": "consult"}))
        .unwrap();
    let dir = agent_dir_of(&root2, &out);
    wait_for(&dir.join("env"));
    let report = dir.join(tole_core::delegation_report::REPORT_FILE);
    std::fs::remove_file(&report).unwrap();
    std::os::unix::fs::symlink(&secret, &report).unwrap();
    let p = poll_done(&poll, &out);
    assert_eq!(p["delegation"]["status"], json!("incomplete"), "{p}");
    assert!(!p.to_string().contains("TOP SECRET"), "{p}");
    assert!(p["delegation"]["reason"]
        .as_str()
        .unwrap()
        .contains("report refused"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn an_unpolled_finished_child_is_settled_with_its_report_on_the_next_delegate() {
    let root = tmp("report-reap");
    let h = reporting_host(&root, "rep", r#"{"summary":"checked"}"#);
    let (start, _) = tools(&h, &root);
    let a = start
        .execute(json!({"task": "a", "mode": "consult"}))
        .unwrap();
    wait_for(&agent_dir_of(&root, &a).join("env"));
    let pid = u32::try_from(a["pid"].as_u64().unwrap()).unwrap();
    wait_dead(pid);
    start
        .execute(json!({"task": "b", "mode": "consult"}))
        .unwrap();
    let d = log_of(&root);
    let n = d.poll(a["node"].as_str().unwrap()).unwrap();
    assert_eq!(
        n.status,
        NodeStatus::Done,
        "not interrupted: {:?}",
        n.reason
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_child_that_swaps_its_agent_dir_for_a_symlink_gets_no_report_and_full_charge() {
    let root = tmp("report-dirlink");
    let elsewhere = tmp("report-dirlink-elsewhere");
    let h = reporting_host(&root, "rep", r#"{"summary":"fine"}"#);
    let (start, poll) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "t", "mode": "consult", "budget": {"tokens": 200, "steps": 10}}))
        .unwrap();
    let dir = agent_dir_of(&root, &out);
    wait_for(&dir.join("env"));
    // The child moves its agent dir away and leaves a symlink to a copy.
    let moved = elsewhere.join("moved");
    std::fs::rename(&dir, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &dir).unwrap();
    let p = poll_done(&poll, &out);
    let v = &p["delegation"];
    assert_eq!(v["status"], json!("incomplete"), "{p}");
    assert_eq!(v["used"], json!({"tokens": 200, "steps": 10}), "{p}");
    assert!(v["reason"]
        .as_str()
        .unwrap()
        .contains("not a plain directory"));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

#[test]
fn a_planted_session_file_is_never_read_and_costs_the_whole_carve() {
    let root = tmp("planted-session");
    let h = host(
        &root,
        0,
        &[],
        "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n",
    );
    let (start, poll) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "t", "mode": "consult", "budget": {"tokens": 300, "steps": 10}}))
        .unwrap();
    let dir = agent_dir_of(&root, &out);
    wait_for(&dir.join("env"));
    // An endless "session" the parent must not read.
    std::os::unix::fs::symlink("/dev/zero", dir.join("sessions").join("s.jsonl")).unwrap();
    let p = poll_done(&poll, &out);
    assert_eq!(
        p["delegation"]["used"],
        json!({"tokens": 300, "steps": 10}),
        "{p}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn mkfifo(p: &Path) {
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a valid NUL-terminated path.
    assert_eq!(
        unsafe { libc::mkfifo(c.as_ptr(), 0o600) },
        0,
        "{}",
        p.display()
    );
}

/// Runs `f` on a thread and fails if it does not return within 5 s.
fn within_deadline<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .expect("blocked: did not return within 30 s")
}

#[test]
fn fifos_planted_in_the_agent_dir_never_block_the_parent() {
    let root = tmp("fifo-planted");
    // The child leaves FIFOs where the parent reads: its report, its log
    // and a session file. None may block a poll or hold the log lock.
    let h = host(
        &root,
        0,
        &[],
        "[delegation]\ngoal_budget = 1000\ngoal_steps = 100\n",
    );
    let (start, poll) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "t", "mode": "consult", "budget": {"tokens": 300, "steps": 10}}))
        .unwrap();
    let dir = agent_dir_of(&root, &out);
    wait_for(&dir.join("env"));
    mkfifo(&dir.join(tole_core::delegation_report::REPORT_FILE));
    mkfifo(&dir.join("sessions").join("s.jsonl"));
    std::fs::remove_file(dir.join("log")).unwrap();
    mkfifo(&dir.join("log"));
    let poll = std::sync::Arc::new(poll);
    let (p2, o2) = (poll.clone(), out.clone());
    let p = within_deadline(move || poll_done(&p2, &o2));
    let v = &p["delegation"];
    assert_eq!(v["status"], json!("incomplete"), "{p}");
    assert!(
        v["reason"].as_str().unwrap().contains("not a regular file"),
        "{p}"
    );
    assert_eq!(v["used"], json!({"tokens": 300, "steps": 10}), "{p}");
    // The log lock is free: another delegate goes through.
    let start = std::sync::Arc::new(start);
    let s2 = start.clone();
    let again = within_deadline(move || s2.execute(json!({"task": "u", "mode": "consult"})));
    assert!(again.is_ok(), "{again:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// An independent discussion participant (#588) is a read-only child of the
/// delegation tree, carved and settled like any other.
#[test]
fn an_independent_participant_is_a_consult_child_settled_with_its_report() {
    use crate::discussion_host::{DelegateIndependent, Independent};
    let root = tmp("independent");
    let bin = fake_reporter(
        &root,
        "critic-bin",
        r#"{"summary":"the plan misses backups","risks":["data loss"]}"#,
    );
    let mk = || {
        std::sync::Arc::new(
            Delegator::for_session(
                bin.clone(),
                root.to_path_buf(),
                false,
                vec!["write_*".into()],
                setup("[delegation]\ngoal_budget = 100000\ngoal_steps = 100\n[profiles.critic]\n"),
                &|_| None,
            )
            .unwrap(),
        )
    };
    let ind = DelegateIndependent(mk());
    assert_eq!(ind.find("pick-db-c7").unwrap(), None);
    let node = ind
        .start("critic", "review the plan", 20_000, "pick-db-c7")
        .unwrap();
    // A restarted host (a new root goal) finds it by its call.
    let again = DelegateIndependent(mk());
    assert_eq!(
        again.find("pick-db-c7").unwrap().as_deref(),
        Some(node.as_str())
    );
    assert_eq!(again.find("pick-db-c8").unwrap(), None);
    let n = log_of(&root).poll(&node).cloned().unwrap();
    assert_eq!(
        (n.mode, n.profile.as_deref(), n.budget.tokens),
        (Mode::Consult, Some("critic"), 20_000),
        "read-only, as the profile, with the carve"
    );
    assert!(n.allow.is_empty(), "a profile without allow gets none");
    let (text, spent) =
        crate::test_dir::wait_for(crate::test_dir::WAIT, "the child to end", || {
            ind.poll(&node).unwrap()
        });
    assert!(
        text.contains("the plan misses backups") && text.contains("Risks: data loss"),
        "{text}"
    );
    // No readable session usage: charged its whole carve.
    assert_eq!(spent, 20_000);
    assert_eq!(log_of(&root).poll(&node).unwrap().status, NodeStatus::Done);
    assert!(
        ind.start("stranger", "x", 10, "k").is_err(),
        "profiles only"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The argv and env a node's child recorded, and its node.
fn recorded(root: &Path, node: &str) -> (Vec<String>, String, tole_core::delegation::Node) {
    let n = log_of(root).poll(node).cloned().unwrap();
    let dir = PathBuf::from(n.session.clone().expect("the child started"));
    let argv = wait_for(&dir.join("argv"))
        .lines()
        .map(str::to_string)
        .collect();
    (argv, wait_for(&dir.join("env")), n)
}

const PART_TASK: &str = "[tole discussion call d-1-c1]\n\nreview the plan";

/// #704: an independent participant is read-only whatever its profile
/// holds: plan mode, an empty allow list (only the harness's report tool is
/// allowed) and the participant marker in its environment.
#[test]
fn a_participant_child_launches_read_only_with_no_profile_allow_and_the_marker() {
    let root = tmp("participant");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let node = h
        .consult_participant("coder", PART_TASK, 400, None)
        .unwrap();
    let (argv, env, n) = recorded(&root, &node);
    assert!(argv.iter().any(|a| a == "--plan-mode"), "{argv:?}");
    assert!(
        n.allow.is_empty(),
        "the profile's write_file is not carried over: {:?}",
        n.allow
    );
    let allows: Vec<&str> = argv
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--allow")
        .map(|(i, _)| argv[i + 1].as_str())
        .collect();
    assert_eq!(allows, ["delegate_report"], "{argv:?}");
    assert!(env.contains("TOLE_DISCUSSION_PARTICIPANT=1\n"), "{env}");
    assert_eq!((n.mode, n.budget.tokens), (Mode::Consult, 400));
    let _ = std::fs::remove_dir_all(&root);
}

/// The restrictions hang on the participant task only: an ordinary
/// `delegate` child keeps its profile's allow list and has no marker.
#[test]
fn an_ordinary_child_is_not_a_participant() {
    let root = tmp("not-participant");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let (start, _) = tools(&h, &root);
    let out = start
        .execute(
            json!({"task": "add the parser", "profile": "coder", "mode": "execute",
                        "budget": {"tokens": 400}}),
        )
        .unwrap();
    let (argv, env, n) = recorded(&root, out["node"].as_str().unwrap());
    assert!(!argv.iter().any(|a| a == "--plan-mode"), "{argv:?}");
    assert_eq!(n.allow, ["write_file"]);
    assert!(!env.contains("TOLE_DISCUSSION_PARTICIPANT"), "{env}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_participant_needs_its_call_marker_and_a_profile_and_is_carved_never_added() {
    let root = tmp("participant-refused");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let err = h
        .consult_participant("coder", "review", 100, None)
        .unwrap_err();
    assert!(err.contains("call marker"), "{err}");
    assert!(h
        .consult_participant("stranger", PART_TASK, 100, None)
        .is_err());
    // Never more than is left (the goal has 1000): the carve is capped.
    let node = h
        .consult_participant("coder", PART_TASK, 5_000, None)
        .unwrap();
    let carved = log_of(&root).poll(&node).unwrap().budget.tokens;
    assert!(carved <= 1_000, "carved {carved} of a 1000 goal");
    let _ = std::fs::remove_dir_all(&root);
}

/// #704: a participant child cannot start a discussion (nor delegate), at
/// any depth: it gets no host, so no tool is registered for it.
#[test]
fn a_discussion_participant_gets_no_delegation_host() {
    let root = tmp("participant-nohost");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let node = h
        .consult_participant("coder", PART_TASK, 400, None)
        .unwrap();
    let n = log_of(&root).poll(&node).cloned().unwrap();
    let log = log_file(&root).to_string_lossy().to_string();
    let child_env = |marked: bool| {
        let (l, n) = (log.clone(), node.clone());
        move |k: &str| match k {
            "TOLE_AGENT_DEPTH" => Some("1".to_string()),
            "TOLE_DELEGATION_LOG" => Some(l.clone()),
            "TOLE_DELEGATION_NODE" => Some(n.clone()),
            "TOLE_DISCUSSION_PARTICIPANT" if marked => Some("1".to_string()),
            _ => None,
        }
    };
    let open = |marked: bool| {
        Delegator::for_session(
            PathBuf::from("/bin/true"),
            root.to_path_buf(),
            false,
            n.allow.clone(),
            setup(PROFILE),
            &child_env(marked),
        )
    };
    assert!(
        open(false).is_some(),
        "an unmarked child at depth 1 may delegate"
    );
    assert!(open(true).is_none(), "a participant gets no host");
    let _ = std::fs::remove_dir_all(&root);
}

/// #1041: `delegate` (and its alias `agent_start`) summarise as a delegation:
/// the profile is the target when named, the task is raw preview.
#[test]
fn the_approval_summary_of_delegate_is_derived_by_code() {
    use tole_core::action_summary::{ActionEffect, ActionKind};
    let root = tmp("summary");
    let h = host(&root, 0, &[], "");
    let (start, _) = tools(&h, &root);
    let s = start
        .action_summary(&json!({"task": "add the parser\nand tests", "profile": "coder"}))
        .unwrap();
    assert_eq!(s.kind, ActionKind::Delegate);
    assert_eq!(s.target, "profile coder (requested by the model)");
    assert_eq!(s.effect, ActionEffect::StartsChild);
    assert!(!s.inside_workspace);
    // The policy `describe` showed (mode, allow) comes first, then the task.
    assert_eq!(
        s.preview,
        [
            "mode (requested by the model): execute",
            "child allowlist: the profile's own list (read from the profile when the child starts, not shown here)",
            "task (from the model): add the parser",
            "task (from the model): and tests",
        ]
    );
    let granted = start
        .action_summary(&json!({
            "task": "x", "mode": "consult", "allow": ["write_*", "run_command"],
            "budget": {"tokens": 400, "huge": "padding"},
        }))
        .unwrap();
    assert_eq!(granted.target, "a new child session");
    assert_eq!(
        granted.preview[..5],
        [
            "mode (requested by the model): consult",
            "child allowlist (requested by the model): write_*",
            "child allowlist (requested by the model): run_command",
            "budget (requested by the model): tokens=400 (anything else in the budget is ignored)",
            "task (from the model): x",
        ]
    );
}

/// The allowlist the summary shows is the one `delegate_as` gives the child:
/// no allow and no profile inherits the parent's own list, a profile brings
/// its own (and refuses an `allow`), a usable array is the request, and a
/// lone string or non-string entries are no request.
#[test]
fn the_summary_shows_the_allowlist_delegate_will_really_use() {
    let root = tmp("summary-allow");
    let h = host(&root, 0, &["read_*", "write_*"], "");
    let (start, _) = tools(&h, &root);
    let allow_lines = |input: Value| -> Vec<String> {
        start
            .action_summary(&input)
            .unwrap()
            .preview
            .into_iter()
            .filter(|l| l.starts_with("child allowlist"))
            .collect()
    };
    let inherited = [
        "child allowlist (inherited from you): read_*",
        "child allowlist (inherited from you): write_*",
    ];
    // No allow, no profile: the parent's own list.
    assert_eq!(allow_lines(json!({"task": "x"})), inherited);
    // A lone string and non-string entries are not a request: inherited too.
    assert_eq!(
        allow_lines(json!({"task": "x", "allow": "git status"})),
        inherited
    );
    assert_eq!(
        allow_lines(json!({"task": "x", "allow": [1, null]})),
        inherited
    );
    // A mixed array: the string entries only, as `delegate_as` filters.
    assert_eq!(
        allow_lines(json!({"task": "x", "allow": ["read_*", 7, "write_*"]})),
        [
            "child allowlist (requested by the model): read_*",
            "child allowlist (requested by the model): write_*",
        ]
    );
    // A profile: its own list, which this summary cannot read; with an
    // `allow` as well, the call is refused.
    assert_eq!(
        allow_lines(json!({"task": "x", "profile": "coder"})),
        ["child allowlist: the profile's own list (read from the profile when the child starts, not shown here)"]
    );
    assert_eq!(
        allow_lines(json!({"task": "x", "profile": "coder", "allow": ["read_*"]})),
        ["child allowlist: REFUSED, a profile brings its own allow list; drop 'allow'"]
    );
}

/// The task line is the string `delegate_as` runs: `prompt` when `task` is
/// not a string; nothing when neither is a usable string.
#[test]
fn the_summary_shows_the_task_delegate_will_really_run() {
    let root = tmp("summary-task");
    let h = host(&root, 0, &[], "");
    let (start, _) = tools(&h, &root);
    let task_lines = |input: Value| -> Vec<String> {
        start
            .action_summary(&input)
            .unwrap()
            .preview
            .into_iter()
            .filter(|l| l.starts_with("task"))
            .collect()
    };
    assert_eq!(
        task_lines(json!({"task": 5, "prompt": "run the prompt"})),
        ["task (from the model): run the prompt"]
    );
    assert_eq!(
        task_lines(json!({"task": "the task", "prompt": "ignored"})),
        ["task (from the model): the task"]
    );
    assert!(task_lines(json!({"task": 5, "prompt": 6})).is_empty());
    assert!(start.execute(json!({"task": 5, "prompt": 6})).is_err());
}

/// A secret of 49+ characters in a model-sent `mode`, `role` or `profile`
/// is redacted whole before the string is cut, so no fragment of it survives.
#[test]
fn a_secret_in_a_model_sent_name_leaves_no_fragment() {
    const SECRET: &str = "tole1041-delegate-secret-0123456789-abcdefghijklmnopqrstuvwxyz";
    tole_core::secrets::set_process_secrets(
        tole_core::secrets::process_secrets().with("TOLE_TEST_1041_DLG", SECRET),
    );
    let root = tmp("summary-secret");
    let h = host(&root, 0, &[], "");
    let (start, _) = tools(&h, &root);
    let s = start
        .action_summary(&json!({
            "task": "x", "profile": SECRET, "mode": format!("{SECRET}-m"), "role": SECRET,
        }))
        .unwrap();
    let all = format!("{} {:?}", s.target, s.preview);
    assert!(!all.contains("tole1041-delegate"), "{all}");
    assert!(!all.contains("abcdefghij"), "{all}");
    assert!(all.contains("«TOLE_TEST_1041_DLG»"), "{all}");
    // A long allowlist is one line per entry and says how many are not shown.
    let padded: Vec<String> = (0..30).map(|i| format!("p{i}")).collect();
    let s = start
        .action_summary(&json!({"task": "x", "allow": padded}))
        .unwrap();
    assert!(s.preview_truncated);
    assert!(s
        .preview
        .iter()
        .any(|l| l.contains("+24 more entries, see the full description")));
}

/// `describe` reads the task and the allowlist as `delegate_as` does, and does
/// not cut the task: with `task: 5` the prompt is what runs and what is shown.
#[test]
fn describe_follows_the_parsers_execute_uses_and_never_cuts_the_task() {
    let root = tmp("describe");
    let h = host(&root, 0, &["read_*"], "");
    let (start, _) = tools(&h, &root);
    let d = start.describe(&json!({"task": 5, "prompt": "the real mission"}));
    assert!(
        d.contains("the real mission") && !d.contains("<missing task>"),
        "{d}"
    );
    // A lone-string `allow` is no request: the parent's list is inherited.
    let d = start.describe(&json!({"task": "t", "allow": "*"}));
    assert!(d.ends_with(r#"allow inherited ["read_*"]"#), "{d}");
    let d = start.describe(&json!({"task": "t", "allow": ["write_*", 3]}));
    assert!(d.ends_with(r#"allow ["write_*"]"#), "{d}");
    let d = start.describe(&json!({"task": "t", "profile": "coder"}));
    assert!(d.ends_with("allow the profile's own list"), "{d}");
    let long = format!("{} TAIL_MARK", "word ".repeat(1000));
    let d = start.describe(&json!({"task": long}));
    assert!(d.contains("TAIL_MARK") && d.len() > 5000, "{}", d.len());
}

/// #1039: a participant started with a scope is told the discussion, the
/// connected tools its owner allowed and those already approved, in its
/// environment; it is still plan mode with an empty allow list. The scope
/// reaches no ordinary child and none that is not a participant.
#[test]
fn a_participant_child_gets_its_allowance_in_its_environment_and_no_other_does() {
    let root = tmp("participant-scope");
    let h = host(&root, 0, &["write_*"], PROFILE);
    let scope = tole_core::child_env::DiscussionScope {
        id: "d-1".into(),
        tools: vec!["mcp_a_search".into(), "mcp_a_scrape".into()],
        granted: vec!["mcp_a_search".into()],
    };
    let node = h
        .consult_participant("coder", PART_TASK, 400, Some(&scope))
        .unwrap();
    let (argv, env, n) = recorded(&root, &node);
    assert!(argv.iter().any(|a| a == "--plan-mode"), "{argv:?}");
    assert!(n.allow.is_empty(), "{:?}", n.allow);
    for want in [
        "TOLE_DISCUSSION_PARTICIPANT=1\n",
        "TOLE_DISCUSSION_ID=d-1\n",
        "TOLE_DISCUSSION_TOOLS=mcp_a_search,mcp_a_scrape\n",
        "TOLE_DISCUSSION_GRANTED=mcp_a_search\n",
    ] {
        assert!(env.contains(want), "{want}: {env}");
    }
    // No scope: the participant of before, with none of those variables.
    let plain = h
        .consult_participant("coder", PART_TASK, 400, None)
        .unwrap();
    let (_, env, _) = recorded(&root, &plain);
    assert!(!env.contains("TOLE_DISCUSSION_TOOLS"), "{env}");
    // An ordinary child, whatever a model puts in its input, gets none.
    let (start, _) = tools(&h, &root);
    let out = start
        .execute(json!({"task": "x", "profile": "coder", "mode": "consult",
                        "budget": {"tokens": 400}, "discussion": {"tools": ["mcp_a_b"]}}))
        .unwrap();
    let (_, env, _) = recorded(&root, out["node"].as_str().unwrap());
    assert!(!env.contains("TOLE_DISCUSSION_TOOLS"), "{env}");
    let _ = std::fs::remove_dir_all(&root);
}
