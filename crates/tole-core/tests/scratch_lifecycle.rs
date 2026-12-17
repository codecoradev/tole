//! #1491: the session scratch lifecycle and RC-1's self-authored rm
//! exception. The lifecycle functions are pure harness work; the tier tests
//! drive `check_destructive_argv` with a ledger, and the file-tool tests
//! prove that `write_file` / `edit_file` feed it (and that nothing else
//! can).

use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tole_core::authored::AuthoredLedger;
use tole_core::scratch;
use tole_core::subprocess::check_destructive_argv;

/// The tests here touch `CODECORA_HOME` (the scratch root hangs off it);
/// serialize them against each other.
static ENV: Mutex<()> = Mutex::new(());

#[path = "support/test_dir.rs"]
mod test_dir;
use test_dir::TestDir;

fn with_codecora_home<R>(home: &Path, f: impl FnOnce() -> R) -> R {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let saved = std::env::var("CODECORA_HOME").ok();
    std::env::set_var("CODECORA_HOME", home);
    let out = f();
    match saved {
        Some(v) => std::env::set_var("CODECORA_HOME", v),
        None => std::env::remove_var("CODECORA_HOME"),
    }
    out
}

fn s(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

#[test]
fn scratch_dir_points_into_the_data_dir_and_the_lifecycle_works() {
    let home = TestDir::new("tole-scratch-1491");
    with_codecora_home(&home, || {
        let dir = scratch::scratch_dir("mission-1-a1b2").expect("resolvable");
        assert_eq!(
            dir,
            home.join("tole").join("scratch").join("mission-1-a1b2")
        );
        assert!(!dir.exists());
        let ensured = scratch::ensure("mission-1-a1b2").expect("created");
        assert!(ensured.is_dir());
        scratch::remove("mission-1-a1b2");
        assert!(!ensured.exists());
    });
}

#[test]
fn the_sweep_reaps_orphaned_and_expired_dirs_only() {
    let home = TestDir::new("tole-scratch-sweep");
    let sessions = home.join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    write(&sessions.join("live.jsonl"), "{}");
    with_codecora_home(&home, || {
        scratch::ensure("live").expect("dir");
        scratch::ensure("orphan").expect("dir");
        // Its session file is gone: reaped regardless of age.
        scratch::sweep(Some(&sessions), scratch::ORPHAN_TTL);
        assert!(scratch::scratch_dir("live").unwrap().is_dir());
        assert!(!scratch::scratch_dir("orphan").unwrap().exists());
        // Without a sessions dir, only the TTL judges (zero here): the
        // live session's dir goes too.
        scratch::sweep(None, std::time::Duration::ZERO);
        assert!(!scratch::scratch_dir("live").unwrap().exists());
    });
}

#[test]
fn serve_stop_removes_exactly_the_registered_dirs() {
    let home = TestDir::new("tole-scratch-registered");
    with_codecora_home(&home, || {
        scratch::ensure("mine").expect("dir");
        scratch::ensure("foreign").expect("dir");
        scratch::register("mine");
        scratch::remove_registered();
        assert!(!scratch::scratch_dir("mine").unwrap().exists());
        assert!(scratch::scratch_dir("foreign").unwrap().is_dir());
        scratch::remove("foreign"); // tidy the shared root for peers
    });
}

fn ledger_with(paths: &[&Path]) -> AuthoredLedger {
    let l = AuthoredLedger::new();
    for p in paths {
        l.record(p);
    }
    l
}

/// The ONLY escape-spelling the exception accepts is the literal
/// `$TOLE_SCRATCH/...` form (the harness exports the variable); absolute,
/// tilde, glob and other-variable spellings keep the RC-1 refusal — a
/// missing literal can never stand in for a path the shell would expand
/// into foreign content (cora review 2026-12-17).
#[test]
fn recursive_rm_of_own_authored_paths_is_reclassified_to_write_tier() {
    let dir = TestDir::new("tole-authored-rm");
    let scratch = dir.join("scratch").join("mission-1-rm0k");
    let own = scratch.join("own.sh");
    write(&own, "x");
    let ledger = ledger_with(&[&own]);
    assert!(
        check_destructive_argv(
            &s(&["rm", "-rf", "$TOLE_SCRATCH/own.sh"]),
            Some(&ledger),
            Some(&scratch)
        )
        .is_ok(),
        "own-authored scratch path falls to the Write tier"
    );
    // Without the scratch dir handed to the check, the same spelling refuses.
    assert!(
        check_destructive_argv(&s(&["rm", "-rf", "$TOLE_SCRATCH/own.sh"]), Some(&ledger), None)
            .is_err()
    );
}

#[test]
fn recursive_rm_of_foreign_paths_keeps_the_refusal() {
    let dir = TestDir::new("tole-foreign-rm");
    let scratch = dir.join("scratch").join("mission-1-rm0f");
    std::fs::create_dir_all(&scratch).unwrap();
    let own = scratch.join("own.sh");
    write(&own, "x");
    let ledger = ledger_with(&[&own]);
    for foreign in ["/etc", "~", "/e*", "$HOME/x", "$OTHER/x"] {
        let err = check_destructive_argv(
            &s(&["rm", "-rf", foreign]),
            Some(&ledger),
            Some(&scratch),
        )
        .err()
        .unwrap_or_else(|| panic!("must refuse: {foreign}"));
        assert!(err.contains("destructive"), "{foreign}");
        // No ledger (a face that never had a session): always refused.
        assert!(check_destructive_argv(&s(&["rm", "-rf", foreign]), None, None).is_err());
    }
    // The nested-shell form of the critical case: a populated ledger must
    // not let a home-directory sweep through the inner scan.
    let argv = s(&["bash", "-c", "rm -rf ~"]);
    assert!(check_destructive_argv(&argv, Some(&ledger), Some(&scratch)).is_err());
}

#[test]
fn mixed_owned_and_foreign_targets_are_refused() {
    let dir = TestDir::new("tole-mixed-rm");
    let scratch = dir.join("scratch").join("mission-1-rm0m");
    let own = scratch.join("own.sh");
    write(&own, "x");
    let ledger = ledger_with(&[&own]);
    let argv = s(&["rm", "-r", "$TOLE_SCRATCH/own.sh", "/etc"]);
    assert!(check_destructive_argv(&argv, Some(&ledger), Some(&scratch)).is_err());
    assert!(check_destructive_argv(&argv, None, None).is_err());
}

#[test]
fn directory_sweep_with_foreign_content_is_refused() {
    let dir = TestDir::new("tole-dir-sweep");
    let scratch = dir.join("scratch").join("mission-1-rm0d");
    let tree = scratch.join("tree");
    write(&tree.join("a.txt"), "x");
    write(&tree.join("sub").join("foreign.txt"), "x");
    let ledger = ledger_with(&[&tree.join("a.txt"), &tree.join("sub").join("foreign.txt")]);
    assert!(
        check_destructive_argv(
            &s(&["rm", "-rf", "$TOLE_SCRATCH/tree"]),
            Some(&ledger),
            Some(&scratch)
        )
        .is_ok(),
        "every file under the sweep is authored"
    );
    // One foreign file anywhere under it: refused.
    write(&tree.join("sub").join("b.txt"), "x");
    assert!(
        check_destructive_argv(
            &s(&["rm", "-rf", "$TOLE_SCRATCH/tree"]),
            Some(&ledger),
            Some(&scratch)
        )
        .is_err()
    );
}

#[test]
fn missing_spellings_and_the_bare_dir_are_judged_fully() {
    let dir = TestDir::new("tole-missing-rm");
    let scratch = dir.join("scratch").join("mission-1-rm0g");
    let own = scratch.join("own.sh");
    write(&own, "x");
    let ledger = ledger_with(&[&own]);
    // A missing literal is refused even though the spelling is right:
    // removing it would be a no-op and refusing costs nothing (a lookalike
    // spelling may expand into foreign content).
    assert!(check_destructive_argv(
        &s(&["rm", "-rf", "$TOLE_SCRATCH/missing.txt"]),
        Some(&ledger),
        Some(&scratch)
    )
    .is_err());
    // The bare dir sweep: own.sh is authored and the dir holds nothing
    // else, so the whole-dir removal passes the sweep.
    assert!(check_destructive_argv(
        &s(&["rm", "-rf", "$TOLE_SCRATCH"]),
        Some(&ledger),
        Some(&scratch)
    )
    .is_ok());
    // The entries form is the same sweep.
    assert!(check_destructive_argv(
        &s(&["rm", "-rf", "$TOLE_SCRATCH/*"]),
        Some(&ledger),
        Some(&scratch)
    )
    .is_ok());
}

/// The ledger is fed by the file tools and by nothing an agent controls:
/// a successful `edit_file` records the file; failed edits do not.
#[test]
fn edit_file_records_into_the_ledger() {
    use tole_core::file_tools::content_hash;
    use tole_core::tool::Tool;
    use tole_core::tools::file_tools::EditFileTool;

    let dir = TestDir::new("tole-edit-ledger");
    let rel = "note.md";
    write(&dir.join(rel), "hello");
    let ledger = AuthoredLedger::new();
    let t = EditFileTool::new(dir.to_path_buf()).with_authored(Some(ledger.clone()));
    let hash = content_hash("hello");
    let ok = t.execute(json!({
        "path": rel, "old_hash": hash, "old_text": "hello", "new_text": "world"
    }));
    assert!(ok.is_ok(), "{ok:?}");
    assert!(
        ledger.contains(&dir.join(rel)),
        "successful edit is recorded"
    );
    // A failed edit records nothing new: an unknown hash is refused.
    let before = ledger.contains(&dir.join(rel));
    let stale = t.execute(json!({
        "path": rel, "old_hash": "deadbeefdeadbeef", "old_text": "world", "new_text": "x"
    }));
    assert!(stale.is_err());
    assert_eq!(ledger.contains(&dir.join(rel)), before);
}

/// AC1: `run_command` children see `TOLE_SCRATCH` pointing at the dir the
/// tool was given.
#[cfg(feature = "shell-tools")]
#[test]
fn run_command_children_get_tole_scratch() {
    use tole_core::run_command::RunCommandTool;
    use tole_core::tool::Tool;

    let dir = TestDir::new("tole-scratch-env");
    let scratch = dir.join("scratch").join("mission-9-f00d");
    std::fs::create_dir_all(&scratch).unwrap();
    let t = RunCommandTool::new(dir.to_path_buf()).with_scratch(Some(scratch.clone()));
    let out = t
        .execute(json!({ "command": "printenv TOLE_SCRATCH" }))
        .expect("runs")["stdout"]
        .as_str()
        .unwrap()
        .trim()
        .to_string();
    assert_eq!(PathBuf::from(&out), scratch);
}

#[cfg(feature = "shell-tools")]
#[test]
fn run_command_without_a_session_sets_no_tole_scratch() {
    use tole_core::run_command::RunCommandTool;
    use tole_core::tool::Tool;

    let dir = TestDir::new("tole-scratch-none");
    let t = RunCommandTool::new(dir.to_path_buf());
    let out = t
        .execute(json!({ "command": "printenv TOLE_SCRATCH" }))
        .expect("runs")["stdout"]
        .as_str()
        .unwrap()
        .trim()
        .to_string();
    assert_eq!(out, "", "no session, no TOLE_SCRATCH");
}
