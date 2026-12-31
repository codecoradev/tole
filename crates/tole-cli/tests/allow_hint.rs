//! #1538: `--allow` takes one pattern per flag. `--allow gh git 'git_*'` is a
//! usage error as before (exit 2, nothing runs), and the error now shows the
//! shape that works. The REAL binary, on every command with `--allow`.

mod common;
use common::TestDir;

/// `(exit code, stdout, stderr)` of `tole args` in an empty home.
fn tole(dir: &TestDir, args: &[&str]) -> (i32, String, String) {
    let mut cmd = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &dir.join("home"), &[]);
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let o = cmd
        .args(args)
        .current_dir(&work)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run tole");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

const HINT: &str = "hint: --allow takes one pattern per flag";

#[test]
fn a_multi_value_allow_is_refused_with_the_shape_that_works() {
    let dir = TestDir::new("tole-allow-hint");
    let cases: &[(&[&str], &str)] = &[
        // The launch line of the issue; the list ends at `cora`, which could be a goal.
        (
            &[
                "mission",
                "--trust",
                "workspace",
                "--allow",
                "gh",
                "git",
                "git_*",
                "run_command",
                "job_*",
                "cora",
                "write_file",
                "--max-steps",
                "10",
                "SECRET goal text",
            ],
            "--allow 'gh' --allow 'git' --allow 'git_*' --allow 'run_command' --allow 'job_*'\n",
        ),
        (
            &[
                "mission",
                "--allow=gh",
                "git",
                "--max-steps",
                "10",
                "SECRET",
            ],
            "--allow 'gh' --allow 'git'\n",
        ),
        // clap blames `--goal-file` here and names the word second.
        (
            &["mission", "--goal-file", "g.md", "--allow", "gh", "git"],
            "--allow 'gh' --allow 'git'\n",
        ),
        (
            &["run", "--allow", "todo_write", "job_*", "SECRET prompt"],
            "--allow 'todo_write' --allow 'job_*'\n",
        ),
        (
            &[
                "resume",
                "s-1",
                "--allow",
                "git",
                "write_*",
                "SECRET prompt",
            ],
            "--allow 'git' --allow 'write_*'\n",
        ),
        #[cfg(feature = "shell-tools")]
        (
            &[
                "cron",
                "create",
                "@daily",
                "--allow",
                "git",
                "write_*",
                "SECRET prompt",
            ],
            "--allow 'git' --allow 'write_*'\n",
        ),
    ];
    for (args, want) in cases {
        let (code, out, err) = tole(&dir, args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
        let hint = &err[err.find(HINT).unwrap_or_else(|| panic!("{args:?}: {err}"))..];
        assert!(hint.ends_with(want), "{args:?}: {hint}");
        assert!(!hint.contains("SECRET"), "{args:?}: {hint}");
    }
    assert!(!dir.join("work/.tole").exists(), "no session was made");
}

#[test]
fn an_unrelated_parse_error_gets_no_hint() {
    let dir = TestDir::new("tole-allow-hint-none");
    let cases: &[&[&str]] = &[
        &["mission", "--allow", "gh", "--bogus", "goal"],
        // The mistake clap reports is the flag, not the words after `--allow`.
        &["mission", "--allow", "gh", "git", "--bogus"],
        // An unquoted goal, and words that hold control characters.
        &["mission", "--allow", "gh", "fix", "the", "my_module", "bug"],
        &["run", "--allow", "gh", "git_\u{1b}[31m", "x"],
        &["run", "prompt", "extra"],
        // After `--` everything is positional.
        &["run", "--", "--allow", "gh", "git_*"],
        &["resume"],
        &["nonsense"],
    ];
    for args in cases {
        let (code, _, err) = tole(&dir, args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(!err.contains("hint: --allow"), "{args:?}: {err}");
    }
}

/// Help and version still go to stdout with exit 0.
#[test]
fn help_and_version_are_unchanged() {
    let dir = TestDir::new("tole-allow-hint-help");
    for args in [&["--version"][..], &["mission", "--help"][..]] {
        let (code, out, err) = tole(&dir, args);
        assert_eq!(code, 0, "{err}");
        assert!(!out.is_empty() && err.is_empty(), "{out}\n{err}");
    }
}
