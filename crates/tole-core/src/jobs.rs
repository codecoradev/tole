//! Long-running job tools (issue #59): formalize the improvised
//! nohup-background + poll pattern that agents assembled unprompted for
//! CPU-bound work (30-60s renders) that exceeds the 30s subprocess
//! ceiling of `run_command`.
//!
//! - `job_start` — spawn a command DETACHED (own process group, stdin
//!   null, stdout+stderr appended to a log inside the workspace) and
//!   return immediately with a job id. No shell is involved: the input
//!   is argv-split exactly like `run_command` (a shell script can be
//!   run explicitly as `bash -c "..."`, which the argv split quotes
//!   correctly).
//! - `job_poll`  — report liveness (`ps -p <pid>`) and the last 2000
//!   chars of the log. ReadOnly: the poll loop must be frictionless.
//!
//! The log lives INSIDE the file-tools workspace so the agent can
//! `read_file` the full log through the normal jail.
//!
//! Out of scope (documented, not accidentally missing): killing a job,
//! job listing, and completion predicates — the poll loop plus
//! `read_file` covers the observed workflows; add only with a real use
//! case.

use crate::action_summary::ActionSummary;
use crate::run_command::RunCommandTool;
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const JOBS_DIR: &str = "tole-jobs";
const LOG_TAIL_CHARS: usize = 2000;

/// `[a-z0-9-]` — path-safe by construction; no `/`, no `..`.
fn valid_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn jobs_root(root: &Path) -> PathBuf {
    root.join(JOBS_DIR)
}

/// `j-<hex ms>-<hex pid>-<hex n>` — same time-ordered shape as session
/// ids, plus a process-wide counter segment so two job_start calls in
/// the SAME millisecond can never collide (cora full-scan #34).
fn new_job_id() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("j-{ms:x}-{:x}-{n:x}", std::process::id())
}

/// Direct children of `parent`, from `/proc` (Linux; empty elsewhere).
fn children_of(parent: u32) -> Vec<u32> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            // `pid (comm) state ppid ...`: comm may hold spaces and parens,
            // so split after the LAST `)`.
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| {
                    let rest = s.rsplit_once(')')?.1.to_owned();
                    rest.split_whitespace().nth(1)?.parse::<u32>().ok()
                })
                == Some(parent)
        })
        .collect()
}

/// Stops a job that was just spawned detached (its own process group) and
/// reaps it, with what it started: the group, and on Linux the direct
/// children of the first process too. A sandboxed job (`bwrap`, #748) has a
/// first process that is only the launcher: its child is the sandbox's init,
/// in a session of its own, and the death of the init takes every process of
/// the PID namespace with it, while killing the launcher alone would leave
/// them all running (a job's sandbox does not die with its parent).
#[allow(unsafe_code)] // SAFETY: kill/killpg of a process this function started; see the blocks.
pub fn kill_detached(mut child: std::process::Child) {
    #[cfg(unix)]
    {
        let pid = child.id();
        for c in children_of(pid) {
            // SAFETY: kill takes two integers.
            unsafe { libc::kill(c as libc::pid_t, libc::SIGKILL) };
        }
        // SAFETY: killpg takes two integers; the child's pid is its group id
        // because the job was spawned with `process_group(0)`.
        unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Read-only introspection of a detached job: running? log tail?
pub struct JobPollTool {
    root: PathBuf,
}

impl JobPollTool {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// True when `ps` reports the pid alive AND not a zombie. Spawned
    /// children are never waited on (the host may outlive them), so an
    /// exited job stays a zombie of the CLI process; `stat=` starting
    /// with `Z` means dead, not running.
    fn pid_alive(pid: u32) -> Result<bool, String> {
        let out = crate::subprocess::run_with_timeout(
            Command::new("ps")
                .arg("-p")
                .arg(pid.to_string())
                .arg("-o")
                .arg("stat="),
            crate::subprocess::SUBPROCESS_TIMEOUT,
        )?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let state = stdout.trim();
        Ok(!state.is_empty() && !state.starts_with('Z'))
    }
}

impl Tool for JobPollTool {
    fn name(&self) -> &str {
        "job_poll"
    }

    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }

    fn is_poll(&self) -> bool {
        true
    }

    fn summary(&self) -> String {
        "Poll a background job started with job_start for its status and output.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let job = input
            .get("job")
            .and_then(Value::as_str)
            .unwrap_or("<missing job>");
        format!("poll job {job}")
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "job": { "type": "string", "description": "Job id returned by job_start." }
            },
            "required": ["job"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let job = input
            .get("job")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must be {\"job\": \"<id>\"}".to_string())?;
        if !valid_job_id(job) {
            return Err(format!(
                "job_poll: invalid job id {job:?} (allowed: [a-z0-9-], max 64)"
            ));
        }
        let dir = jobs_root(&self.root).join(job);
        let pid: u32 = std::fs::read_to_string(dir.join("pid"))
            .map_err(|_| format!("job_poll: unknown job {job}"))?
            .trim()
            .parse()
            .map_err(|_| format!("job_poll: corrupt pid file for {job}"))?;
        let running = Self::pid_alive(pid)?;
        // JOB-2 (threat model): a chatty/unpolled job can grow its log
        // without bound — but the bound is enforced on the READ side only:
        // seek near the end and read a bounded slice, so a multi-GiB log
        // can never OOM the host on poll. The previous poll-time
        // truncate-to-10-MiB write-back is GONE (CodeCora scan
        // 2026-09-18): job_poll is Risk::ReadOnly and a read must never
        // mutate the job's log — the risk-tier invariant outweighs the
        // disk-space convenience. Log growth is bounded by the job's own
        // lifetime; clearing a runaway log is an operator action.
        const READ_WINDOW: u64 = 8 * 1024;
        let path = dir.join("log");
        let mut log_file =
            std::fs::File::open(&path).map_err(|_| format!("job_poll: no log for {job}"))?;
        let len = log_file
            .metadata()
            .map_err(|e| format!("job_poll: stat log: {e}"))?
            .len();
        let start = len.saturating_sub(READ_WINDOW);
        use std::io::{Read, Seek, SeekFrom};
        log_file
            .seek(SeekFrom::Start(start))
            .map_err(|e| format!("job_poll: seek log: {e}"))?;
        let mut bytes = Vec::new();
        log_file
            .take(READ_WINDOW)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("job_poll: read log: {e}"))?;
        // Lossy: the seek can land mid-multibyte-char; that one glyph
        // never matters for a tail.
        let buf = String::from_utf8_lossy(&bytes).into_owned();
        let tail: String = if buf.chars().count() > LOG_TAIL_CHARS {
            buf.chars()
                .skip(buf.chars().count() - LOG_TAIL_CHARS)
                .collect()
        } else {
            buf
        };
        Ok(json!({
            "job": job,
            "running": running,
            "log_tail": tail,
            "log_path": format!("{JOBS_DIR}/{job}/log"),
        }))
    }
}

/// Spawn a detached long-running command; returns the job id at once.
pub struct JobStartTool {
    root: PathBuf,
    /// Child-agent mode (#171): refuse spawning the tole binary —
    /// closes the depth-cap bypass via detached jobs.
    child_agent_mode: bool,
    /// Where to nudge when a job exits (#217): the session's soft-interrupt
    /// queue, so the finished job surfaces at the next safe point.
    notify: Option<crate::interrupt::InterruptQueue>,
    /// The session's authored-path ledger (#1491), consulted by RC-1.
    authored: Option<crate::authored::AuthoredLedger>,
}

impl JobStartTool {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            child_agent_mode: false,
            notify: None,
            authored: None,
        }
    }

    /// Give the session's authored-path ledger (#1491).
    pub fn with_authored(mut self, ledger: Option<crate::authored::AuthoredLedger>) -> Self {
        self.authored = ledger;
        self
    }

    /// Queue a notice on `q` when a started job exits (#217).
    pub fn with_completion_notice(mut self, q: crate::interrupt::InterruptQueue) -> Self {
        self.notify = Some(q);
        self
    }

    pub fn in_child_agent_mode(mut self) -> Self {
        self.child_agent_mode = true;
        self
    }
}

impl Tool for JobStartTool {
    fn name(&self) -> &str {
        "job_start"
    }

    fn risk(&self) -> Risk {
        // Spawns arbitrary processes: at least Write, like run_command.
        // Destructive stays reserved for explicit delete-like tools.
        Risk::Write
    }

    fn action_summary(&self, input: &Value) -> Option<ActionSummary> {
        // The same program summary as `run_command`, plus the one fact that
        // makes it different: it starts detached and outlives this turn.
        let mut s = crate::run_command::command_summary(input);
        s.preview
            .push("STARTS A BACKGROUND JOB: it keeps running after this turn".into());
        Some(s)
    }

    fn summary(&self) -> String {
        let mut s = String::from(
            "Start a long-running command as a background job; returns a job id to poll with job_poll.",
        );
        if crate::sandbox::command::consumers().job_start != crate::sandbox::Mode::Off {
            s.push_str(crate::run_command::GIT_NOTE);
        }
        s
    }

    fn describe(&self, input: &Value) -> String {
        let line = input
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("<missing command>");
        match RunCommandTool::split_argv(line) {
            Ok(argv) => format!("start job: {}", argv.join(" ")),
            Err(e) => format!("start job: <unparsable command: {e}>"),
        }
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Command line for the long-running job. Split to argv like run_command (no shell); run shell scripts explicitly as 'bash -c \"...\"'. Runs detached in the workspace directory; stdout+stderr go to the job log. Returns the job id immediately — poll with job_poll."
                }
            },
            "required": ["command"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let line = input
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must be {\"command\": \"...\"}".to_string())?;
        if line.trim().is_empty() {
            return Err("job_start: command must not be empty".into());
        }
        let argv = RunCommandTool::split_argv(line)?;
        let program = argv
            .first()
            .ok_or_else(|| "job_start: command produced an empty argv".to_owned())?;
        if program.is_empty() {
            return Err("job_start: program name must not be empty".into());
        }
        // RC-1 (threat model): the SAME destructive-argv refusal as
        // run_command — detached execution is not an exemption.
        crate::program_path::check_command_argv(
            &argv,
            &self.root,
            crate::authored::effective(&self.authored),
            None,
        )?;
        if self.child_agent_mode {
            crate::agents::check_child_agent_argv(&argv)?;
        }
        // #684, every session kind: never the tole binary, never the
        // session marker.
        crate::session_guard::check_session_argv(&argv, &self.root)?;

        // The plain command, or `bwrap ... -- command` when the owner opted
        // in (`[sandbox.consumers] job_start`, #748). Decided before anything
        // is created, so a refusal leaves no job directory behind. A job
        // outlives the call by design: its sandbox does not die with tole.
        let mut cmd = crate::sandbox::command::command_for(
            crate::sandbox::command::Consumer::JobStart,
            &self.root,
            program,
            &argv[1..],
        )
        .map_err(|e| format!("job_start: {e}"))?;

        let id = new_job_id();
        let dir = jobs_root(&self.root).join(&id);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("job_start: creating {}: {e}", dir.display()))?;
        // Job logs can contain arbitrary child output — keep the dir
        // owner-only (threat model: tole-jobs exposure).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        let log_path = dir.join("log");
        // Append mode (threat-model JOB-2): the child's writes always
        // land at current EOF, so poll-side truncation cannot create
        // sparse NUL holes behind the child's file offset.
        let log_out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| format!("job_start: log: {e}"))?;
        let log_err = log_out
            .try_clone()
            .map_err(|e| format!("job_start: log: {e}"))?;

        // Secret env never reaches children (threat-model ENV-1).
        crate::subprocess::scrub_env_for(&mut cmd, "job_start");
        crate::session_guard::mark(&mut cmd);
        cmd.current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_out))
            .stderr(Stdio::from(log_err));
        // Detach into its own process group/session: survives the host
        // CLI exiting and terminal hangup (the nohup property, without
        // a shell). Non-unix hosts keep the plain spawn (best effort).
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("job_start: failed to spawn (is it on PATH?): {e}"))?;
        let pid = child.id();
        if let Err(e) = std::fs::write(dir.join("pid"), pid.to_string()) {
            // Without the pid file the job is untrackable — a spawn that
            // reports failure must not leave a live orphan behind
            // (CodeCora scan 2026-09-18).
            kill_detached(child);
            return Err(format!("job_start: pid file: {e}"));
        }
        if let Some(q) = self.notify.clone() {
            let id = id.clone();
            // One polling thread per job (lives as long as the job):
            // job); a shared watcher if job counts ever matter.
            std::thread::spawn(move || {
                while JobPollTool::pid_alive(pid).unwrap_or(false) {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                // A full queue drops the nudge; job_poll still has the result.
                let _ = q.push_notice(&format!(
                    "[tole] background job {id} finished; read {JOBS_DIR}/{id}/log or job_poll it"
                ));
            });
        }
        Ok(json!({
            "job": id,
            "pid": pid,
            "log_path": format!("{JOBS_DIR}/{id}/log"),
            "note": "running detached; poll with job_poll, read the full log with read_file",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_dir::TestDir;
    fn tmpdir(name: &str) -> TestDir {
        TestDir::new(&format!("tole-jobs-{name}"))
    }

    #[test]
    fn poll_runaway_log_reads_tail_without_mutating() {
        let dir = tmpdir("logcap");
        // Craft an oversized log + pid for a live process (this test
        // process itself is alive, so running=true is deterministic).
        let job_dir = dir.join(JOBS_DIR).join("j-logcap-test");
        std::fs::create_dir_all(&job_dir).unwrap();
        std::fs::write(job_dir.join("pid"), std::process::id().to_string()).unwrap();
        let blob = "x".repeat(10 * 1024 * 1024 + 4096);
        std::fs::write(job_dir.join("log"), blob).unwrap();

        let poll = JobPollTool::new(dir.to_path_buf());
        let out = poll.execute(json!({ "job": "j-logcap-test" })).unwrap();
        assert_eq!(out["running"], json!(true));
        // job_poll is Risk::ReadOnly: the bounded tail read must NOT
        // truncate/rewrite the log file (CodeCora scan 2026-09-18).
        let len = std::fs::metadata(job_dir.join("log")).unwrap().len();
        assert_eq!(
            len,
            10 * 1024 * 1024 + 4096,
            "a read-only poll must not mutate the log"
        );
        // The tail the poll returns comes from the END of the log.
        let tail = out["log_tail"].as_str().unwrap_or_default();
        assert!(!tail.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_then_poll_completes_with_log() {
        let dir = tmpdir("cycle");
        let start = JobStartTool::new(dir.to_path_buf());
        let out = start
            .execute(json!({ "command": "sh -c 'echo job-done; sleep 0.4'" }))
            .unwrap();
        let job = out["job"].as_str().unwrap().to_string();
        assert!(out["pid"].is_u64(), "spawn must return the pid");
        // Poll immediately: whatever the state, the shape must hold.
        let poll = JobPollTool::new(dir.to_path_buf());
        let first = poll.execute(json!({ "job": job })).unwrap();
        assert_eq!(first["job"], json!(job));
        // Wait for the job to finish, then: not running, log captured.
        let second = crate::test_dir::wait_for(crate::test_dir::WAIT, "the job to finish", || {
            let r = poll.execute(json!({ "job": job })).unwrap();
            (r["running"] == json!(false)).then_some(r)
        });
        assert!(second["log_tail"].as_str().unwrap().contains("job-done"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_rejects_unspawnable_program() {
        let dir = tmpdir("badprog");
        let start = JobStartTool::new(dir.to_path_buf());
        let err = start
            .execute(json!({ "command": "definitely-not-a-program-xyz --flag" }))
            .unwrap_err();
        assert!(err.contains("failed to spawn"));
    }

    #[test]
    fn poll_rejects_unknown_job() {
        let dir = tmpdir("unknown");
        let poll = JobPollTool::new(dir.to_path_buf());
        let err = poll.execute(json!({ "job": "j-nope" })).unwrap_err();
        assert!(err.contains("unknown job"));
    }

    #[test]
    fn poll_rejects_path_tricks() {
        let dir = tmpdir("tricks");
        let poll = JobPollTool::new(dir.to_path_buf());
        assert!(poll.execute(json!({ "job": "../escape" })).is_err());
        assert!(poll.execute(json!({ "job": "j/BAD" })).is_err());
        assert!(poll.execute(json!({ "job": "" })).is_err());
    }

    #[test]
    fn start_rejects_empty_command() {
        let dir = tmpdir("empty");
        let start = JobStartTool::new(dir.to_path_buf());
        assert!(start.execute(json!({ "command": "   " })).is_err());
    }

    #[test]
    fn start_is_write_and_poll_is_read_only() {
        let dir = tmpdir("risk");
        assert_eq!(JobStartTool::new(dir.to_path_buf()).risk(), Risk::Write);
        assert_eq!(JobPollTool::new(dir.to_path_buf()).risk(), Risk::ReadOnly);
    }

    #[test]
    fn completion_notice_is_queued_when_the_job_exits() {
        let dir = tmpdir("notice");
        let q = crate::interrupt::InterruptQueue::default();
        let start = JobStartTool::new(dir.to_path_buf()).with_completion_notice(q.clone());
        let out = start
            .execute(json!({ "command": "sh -c 'sleep 0.3'" }))
            .unwrap();
        let job = out["job"].as_str().unwrap().to_string();
        // Nothing yet: the job is still running.
        assert!(q.is_empty());
        crate::test_dir::wait_until(crate::test_dir::WAIT, "the completion notice", || {
            !q.is_empty()
        });
        let got = q.drain();
        assert_eq!(got.len(), 1, "exactly one notice per job");
        assert_eq!(got[0].source, crate::interrupt::Source::Notice);
        assert!(got[0].text.contains(&job), "{}", got[0].text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #684: `job_start` refuses the tole binary in every session kind and
    /// marks what it starts.
    #[cfg(unix)]
    #[test]
    fn job_start_refuses_tole_and_marks_jobs() {
        let dir = tmpdir("owner-684");
        let start = JobStartTool::new(dir.to_path_buf());
        for line in ["tole cron resume job-1", "nohup tole config trust --yes"] {
            let err = start
                .execute(json!({ "command": line }))
                .err()
                .unwrap_or_else(|| panic!("must refuse: {line}"));
            assert!(err.contains("#684"), "{line}: {err}");
        }
        let r = start
            .execute(json!({ "command": "sh -c 'printenv | grep ^TOLE_UNDER'" }))
            .unwrap();
        let id = r["job"].as_str().unwrap().to_string();
        let log = dir.join(JOBS_DIR).join(&id).join("log");
        let text = crate::test_dir::wait_for(crate::test_dir::WAIT, "the job's log", || {
            std::fs::read_to_string(&log).ok().filter(|t| !t.is_empty())
        });
        assert!(text.lines().any(|l| l == "TOLE_UNDER_SESSION=1"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
