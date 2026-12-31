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
