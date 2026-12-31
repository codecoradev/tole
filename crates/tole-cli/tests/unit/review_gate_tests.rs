use super::*;

fn argv(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

#[test]
fn recognizes_git_commit_in_its_common_spellings() {
    for yes in [
        "git commit -m x",
        "git commit",
        "/usr/bin/git commit -m x",
        "git -C sub commit -m x",
        "git -c user.name=a -c user.email=b commit -m x",
        "git --git-dir=/r/.git --work-tree=/r commit",
        "git --git-dir /r/.git commit",
        "git --no-pager commit",
        "env GIT_AUTHOR_NAME=a git commit -m x",
        "env -i git commit",
        "env -u HOME git commit",
        "GIT_AUTHOR_NAME=a git commit -m x",
        "git commit --no-verify -m x",
    ] {
        assert!(is_git_commit(&argv(yes)), "{yes}");
    }
}

#[test]
fn does_not_mistake_other_commands_for_a_commit() {
    for no in [
        "git status",
        "git log --oneline commit",
        "git add commit",
        "git diff --staged",
        "git -C commit status",
        "echo git commit",
        "cargo commit",
        "git",
        "",
        "env",
    ] {
        assert!(!is_git_commit(&argv(no)), "{no}");
    }
}

// ---- the gate itself, against a fake `cora hook verify` ---------------

#[cfg(unix)]
#[cfg(unix)]
use std::sync::atomic::AtomicUsize;

#[cfg(unix)]
struct Fake {
    dir: crate::test_dir::TestDir,
    bin: PathBuf,
}

/// A fake cora whose `hook verify` exits with whatever the `exit` file
/// says and counts its invocations in `calls`.
#[cfg(unix)]
fn fake_cora(tag: &str) -> Fake {
    let dir = crate::test_dir::TestDir::new(&format!("tole-gate-{tag}"));
    let bin = dir.join("cora");
    crate::test_dir::write_executable(
            &bin,
            format!(
                "#!/bin/sh\nd={}\necho x >> \"$d/calls\"\npwd >> \"$d/cwds\"\n[ \"$1 $2\" = \"hook verify\" ] && exit $(cat \"$d/exit\")\nexit 99\n",
                dir.display()
            ),
        );
    let f = Fake { dir, bin };
    f.exit(0);
    f
}

#[cfg(unix)]
impl Fake {
    fn exit(&self, code: i32) {
        std::fs::write(self.dir.join("exit"), code.to_string()).unwrap();
    }
    /// The directories `hook verify` was run in, in order.
    fn cwds(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("cwds"))
            .map(|s| s.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }
    fn calls(&self) -> usize {
        std::fs::read_to_string(self.dir.join("calls"))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }
    fn gate(&self, policy: Policy) -> Arc<Gate> {
        let g = Gate::with_cora_bin(policy, self.dir.to_path_buf(), self.bin.clone());
        g.activate();
        g
    }
}

#[cfg(unix)]
#[test]
fn an_inactive_or_off_gate_never_asks_cora() {
    let f = fake_cora("inactive");
    f.exit(11);
    let inactive = Gate::with_cora_bin(Policy::Block, f.dir.to_path_buf(), f.bin.clone());
    assert_eq!(inactive.check_commit(), Decision::Proceed);
    assert_eq!(f.gate(Policy::Off).check_commit(), Decision::Proceed);
    assert_eq!(
        f.calls(),
        0,
        "no review tools or policy off: cora is not run"
    );
}

#[cfg(unix)]
#[test]
fn block_refuses_an_unreviewed_or_blocked_diff_and_passes_a_validated_one() {
    let f = fake_cora("block");
    let g = f.gate(Policy::Block);
    f.exit(11);
    match g.check_commit() {
        Decision::Refuse(m) => {
            assert!(m.contains("has not been reviewed"), "{m}");
            assert!(m.contains("mcp_cora_cora_review_finalize"), "{m}");
            assert!(
                m.contains(ENV),
                "the operator can see how to change it: {m}"
            );
        }
        other => panic!("{other:?}"),
    }
    f.exit(10);
    match g.check_commit() {
        Decision::Refuse(m) => assert!(m.contains("BLOCKS"), "{m}"),
        other => panic!("{other:?}"),
    }
    f.exit(0);
    assert_eq!(g.check_commit(), Decision::Proceed);
}

#[cfg(unix)]
#[test]
fn warn_lets_the_commit_through_with_a_note() {
    let f = fake_cora("warn");
    f.exit(11);
    match f.gate(Policy::Warn).check_commit() {
        Decision::Note(n) => assert!(n.contains("would be refused"), "{n}"),
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn tooling_trouble_fails_open_with_one_note() {
    // An old cora: `hook verify` is a usage error (exit 2).
    let f = fake_cora("old");
    f.exit(2);
    let g = f.gate(Policy::Block);
    match g.check_commit() {
        Decision::Note(n) => assert!(n.contains("needs cora >= 0.20.0"), "{n}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        g.check_commit(),
        Decision::Proceed,
        "said once, not on every commit"
    );
    // A cora that is not there at all behaves the same.
    let gone = Gate::with_cora_bin(Policy::Block, f.dir.to_path_buf(), f.dir.join("nope"));
    gone.activate();
    assert!(matches!(gone.check_commit(), Decision::Note(_)));
}

#[cfg(unix)]
struct Probe(Arc<AtomicUsize>);
#[cfg(unix)]
impl Tool for Probe {
    fn name(&self) -> &str {
        "probe"
    }
    fn risk(&self) -> Risk {
        Risk::Write
    }
    fn execute(&self, _input: Value) -> Result<Value, String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(json!({ "ok": true }))
    }
}

#[cfg(unix)]
#[test]
fn the_decorator_gates_only_commits_and_only_in_the_two_input_shapes() {
    let f = fake_cora("deco");
    f.exit(11);
    let runs = Arc::new(AtomicUsize::new(0));
    let git = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Block),
        Kind::Git,
    );
    let cmd = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Block),
        Kind::Command,
    );

    // Commits are refused before the inner tool runs.
    assert!(git
        .execute(json!({"op": "commit", "message": "x"}))
        .is_err());
    assert!(cmd.execute(json!({"command": "git commit -m x"})).is_err());
    assert!(cmd
        .execute(json!({"command": "git -C . commit --no-verify -m x"}))
        .is_err());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    // Everything else passes straight through (and cora is not asked).
    let asked = f.calls();
    assert!(git.execute(json!({"op": "status"})).is_ok());
    assert!(git.execute(json!({"op": "diff", "staged": true})).is_ok());
    assert!(cmd.execute(json!({"command": "git status"})).is_ok());
    assert!(cmd.execute(json!({"command": "cargo test"})).is_ok());
    assert_eq!(runs.load(Ordering::SeqCst), 4);
    assert_eq!(f.calls(), asked);
    // A validated diff goes through.
    f.exit(0);
    assert!(git.execute(json!({"op": "commit", "message": "x"})).is_ok());
}

#[cfg(unix)]
#[test]
fn a_warning_is_attached_to_the_result_not_swallowed() {
    let f = fake_cora("note");
    f.exit(11);
    let runs = Arc::new(AtomicUsize::new(0));
    let git = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Warn),
        Kind::Git,
    );
    let out = git
        .execute(json!({"op": "commit", "message": "x"}))
        .unwrap();
    assert_eq!(out["ok"], json!(true));
    assert!(
        out["review_gate"]
            .as_str()
            .unwrap()
            .contains("would be refused"),
        "{out}"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

/// The real `git` tool in a real repository: an unreviewed commit does
/// not happen, and the same commit goes through once cora validates it.
#[cfg(unix)]
#[test]
fn the_real_git_tool_cannot_commit_an_unreviewed_staged_diff() {
    let f = fake_cora("realgit");
    let repo = f.dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "t"]);
    git(&["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("a.txt"), "hello\n").unwrap();
    git(&["add", "a.txt"]);

    let g = Gate::with_cora_bin(Policy::Block, repo.clone(), f.bin.clone());
    g.activate();
    let tool = Gated::new(
        Box::new(tole_core::git::GitTool::new().in_dir(&repo)),
        g,
        Kind::Git,
    );
    f.exit(11);
    let err = tool
        .execute(json!({"op": "commit", "message": "add a"}))
        .unwrap_err();
    assert!(err.contains("has not been reviewed"), "{err}");
    let log = Command::new("git")
        .args(["log", "--oneline"])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert!(
        !log.status.success() || log.stdout.is_empty(),
        "no commit was made"
    );

    f.exit(0);
    tool.execute(json!({"op": "commit", "message": "add a"}))
        .unwrap();
    assert_eq!(git(&["log", "--oneline"]).lines().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_commit_call_knows_where_it_commits_and_when_git_is_redirected() {
    let c = |s: &str| git_commit_call(&argv(s));
    assert_eq!(c("git commit -m x"), Some(CommitCall::In(vec![])));
    assert_eq!(
        c("git -C sub commit"),
        Some(CommitCall::In(vec!["sub".into()]))
    );
    assert_eq!(
        c("git -C a -C b commit"),
        Some(CommitCall::In(vec!["a".into(), "b".into()]))
    );
    assert_eq!(
        c("env GIT_AUTHOR_NAME=a git commit"),
        Some(CommitCall::In(vec![]))
    );
    assert_eq!(c("git -c user.name=a commit"), Some(CommitCall::In(vec![])));
    for redirected in [
        "git --git-dir=/r/.git commit",
        "git --git-dir /r/.git commit",
        "git --work-tree=/r commit",
        "git --work-tree /r commit",
        "env GIT_DIR=/r/.git git commit",
        "GIT_WORK_TREE=/r git commit",
        "GIT_INDEX_FILE=/tmp/i git commit",
        "git -c core.worktree=/r commit",
        "git -C sub --git-dir=/r/.git commit",
    ] {
        assert!(
            matches!(c(redirected), Some(CommitCall::Redirected(_))),
            "{redirected}: {:?}",
            c(redirected)
        );
    }
    assert_eq!(c("git status"), None);
    assert_eq!(c("git -C sub status"), None);
}

/// `git -C sub commit` commits in `sub`: cora must be asked about THAT
/// repository, not about the session one (a validated session repo must
/// not unlock a commit into a nested repo).
#[cfg(unix)]
#[test]
fn attached_c_and_env_chdir_forms_are_not_missed() {
    let v = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(
        git_commit_call(&v("git -Cnested commit -m x")),
        Some(CommitCall::In(vec!["nested".into()]))
    );
    for cmd in [
        "env -C nested git commit -m x",
        "env -Cnested git commit -m x",
        "env --chdir=nested git commit -m x",
        "env --chdir nested git commit -m x",
    ] {
        assert!(
            matches!(git_commit_call(&v(cmd)), Some(CommitCall::Redirected(_))),
            "{cmd}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_commit_in_another_directory_is_verified_there() {
    let f = fake_cora("cdir");
    std::fs::create_dir_all(f.dir.join("sub")).unwrap();
    let gate = f.gate(Policy::Block);
    let cmd = Gated::new(
        Box::new(Probe(Arc::new(AtomicUsize::new(0)))),
        gate,
        Kind::Command,
    );
    f.exit(0);
    assert!(cmd
        .execute(json!({"command": "git -C sub commit -m x"}))
        .is_ok());
    let cwds = f.cwds();
    assert!(cwds.last().unwrap().ends_with("/sub"), "{cwds:?}");
    // Same call, but that repository is not validated: refused.
    f.exit(11);
    assert!(cmd
        .execute(json!({"command": "git -C sub commit -m x"}))
        .is_err());
    assert!(f.cwds().last().unwrap().ends_with("/sub"));
    // Plain commit: the session directory.
    assert!(cmd.execute(json!({"command": "git commit -m x"})).is_err());
    assert!(!f.cwds().last().unwrap().ends_with("/sub"));
}

#[cfg(unix)]
#[test]
fn a_commit_that_redirects_git_cannot_be_verified_and_is_not_let_through() {
    let f = fake_cora("redir");
    f.exit(0); // even a "validated" answer for the session repo must not help
    let runs = Arc::new(AtomicUsize::new(0));
    let block = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Block),
        Kind::Command,
    );
    for line in [
        "git --git-dir=/elsewhere/.git commit -m x",
        "env GIT_DIR=/elsewhere/.git git commit -m x",
        "git -C sub --work-tree=/w commit -m x",
    ] {
        let e = block.execute(json!({ "command": line })).unwrap_err();
        assert!(e.contains("cannot be checked"), "{line}: {e}");
    }
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert_eq!(f.calls(), 0, "cora is not even asked");
    // warn: through, with a note.
    let warn = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Warn),
        Kind::Command,
    );
    let out = warn
        .execute(json!({"command": "git --git-dir=/e/.git commit -m x"}))
        .unwrap();
    assert!(
        out["review_gate"]
            .as_str()
            .unwrap()
            .contains("would be refused"),
        "{out}"
    );
    // off: untouched.
    let off = Gated::new(
        Box::new(Probe(runs.clone())),
        f.gate(Policy::Off),
        Kind::Command,
    );
    assert!(off
        .execute(json!({"command": "git --git-dir=/e/.git commit -m x"}))
        .is_ok());
}

#[test]
fn policy_from_env_defaults_to_block_and_refuses_junk() {
    let none = |_: &str| None;
    assert_eq!(Policy::from_env(&none), Ok(Policy::Block));
    let set = |v: &'static str| move |_: &str| Some(v.to_string());
    assert_eq!(Policy::from_env(&set("off")), Ok(Policy::Off));
    assert_eq!(Policy::from_env(&set(" WARN ")), Ok(Policy::Warn));
    assert_eq!(Policy::from_env(&set("")), Ok(Policy::Block));
    assert!(Policy::from_env(&set("maybe")).is_err());
}
