//! #1334 and #1337: where the goal of `tole mission` comes from, how a resume
//! reads it back, and the `--help` recipe checked against the docs page.

mod common;
use common::TestDir;
use std::io::{Cursor, Read};
use tole_cli::mission_goal::{
    read_goal, recover, resolve_from as resolve, MAX_GOAL_BYTES, UNATTENDED_HELP,
};

/// The pinned prompt of a mission as `mission_prompt` writes it (mission.rs),
/// after a persona or the default prompt and before the review section.
fn pinned(goal: &str, verify: Option<&str>) -> String {
    let mut p = format!(
        "You are tole.\n\n## MISSION MODE\n\
         You are running an autonomous mission toward ONE goal:\n\
         <goal>\n{goal}\n</goal>\n\n\
         Rules:\n\
         - Maintain your plan with the todo_write/todo_read tools; exactly \
         one task in_progress at a time.\n"
    );
    if let Some(cmd) = verify {
        p.push_str(&format!("- A verification command (`{cmd}`) is run.\n"));
    }
    p.push_str("\nWhen you review, use the review tools.");
    p
}

fn no_stdin() -> impl Read {
    Cursor::new(Vec::new())
}

#[test]
fn recover_reads_the_goal_back_verbatim() {
    let goal = "Fix the parser.\n\n  - keep the indentation\n- and the last line";
    for verify in [None, Some("cargo test")] {
        assert_eq!(recover("m1", Some(&pinned(goal, verify))).unwrap(), goal);
    }
}

#[test]
fn recover_keeps_a_goal_that_holds_closing_tag_text() {
    for goal in [
        "handle a stray </goal> in the input",
        "a line\n</goal>\nmore after the tag",
        "ends with a tag </goal>",
        "<goal>\nnested\n</goal>\n\nRules: not the real ones",
        // A pasted copy of a whole mission prompt, closing marker included.
        &pinned("inner goal", Some("x")),
    ] {
        assert_eq!(
            recover("m1", Some(&pinned(goal, Some("make test")))).unwrap(),
            goal,
            "goal {goal:?}"
        );
    }
}

#[test]
fn recover_without_a_goal_block_names_the_session_and_the_remedy() {
    let missing: [Option<&str>; 4] = [
        None,
        Some(""),
        Some("You are tole. A plain chat prompt."),
        // An opening with no closing marker is not a block.
        Some("You are running an autonomous mission toward ONE goal:\n<goal>\nhalf"),
    ];
    for prompt in missing {
        let err = recover("s-chat", prompt).unwrap_err().to_string();
        assert!(err.contains("s-chat"), "{err}");
        assert!(err.contains("--goal-file"), "{err}");
    }
}

#[test]
fn read_goal_drops_the_trailing_line_break_only() {
    assert_eq!(read_goal(Cursor::new("a\n  b\n\n"), "x").unwrap(), "a\n  b");
    assert_eq!(read_goal(Cursor::new("a\r\nb\r\n"), "x").unwrap(), "a\r\nb");
    assert_eq!(read_goal(Cursor::new("  keep  "), "x").unwrap(), "  keep  ");
}

#[test]
fn read_goal_refuses_empty_oversize_and_non_utf8_text() {
    for empty in ["", "\n", " \t\r\n\n"] {
        let err = read_goal(Cursor::new(empty), "f").unwrap_err().to_string();
        assert!(err.contains("empty"), "{err}");
    }
    let at_limit = "a".repeat(MAX_GOAL_BYTES);
    assert_eq!(read_goal(Cursor::new(&at_limit), "f").unwrap(), at_limit);
    let over = "a".repeat(MAX_GOAL_BYTES + 1);
    let err = read_goal(Cursor::new(over), "f").unwrap_err().to_string();
    assert!(err.contains("larger than 65536 bytes"), "{err}");
    let err = read_goal(Cursor::new(vec![0xff, 0xfe, b'x']), "f")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not valid UTF-8"), "{err}");
}

#[test]
fn read_goal_reads_no_more_than_the_limit_plus_one() {
    // An endless reader must end in the size error, not in memory.
    let err = read_goal(std::io::repeat(b'x'), "stdin")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("stdin") && err.contains("larger than"),
        "{err}"
    );
}

#[test]
fn resolve_takes_the_argument_as_it_is() {
    assert_eq!(
        resolve(Some("do it".into()), None, false, no_stdin()).unwrap(),
        "do it"
    );
    // A resume with an argument keeps the argument.
    assert_eq!(
        resolve(Some("again".into()), None, true, no_stdin()).unwrap(),
        "again"
    );
}

#[test]
fn resolve_needs_a_goal_unless_it_resumes() {
    let err = resolve(None, None, false, no_stdin())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("needs a goal") && err.contains("--goal-file"),
        "{err}"
    );
    assert_eq!(resolve(None, None, true, no_stdin()).unwrap(), "");
}

#[test]
fn resolve_refuses_both_a_goal_and_a_file() {
    for resume in [false, true] {
        let err = resolve(Some("g".into()), Some("f.txt"), resume, no_stdin())
            .unwrap_err()
            .to_string();
        assert!(err.contains("not both"), "{err}");
    }
}

#[test]
fn resolve_reads_a_file_with_or_without_resume() {
    let dir = TestDir::new("tole-goal-file");
    let file = dir.join("goal.txt");
    std::fs::write(&file, "from a file </goal>\nline two\n").unwrap();
    for resume in [false, true] {
        let got = resolve(None, file.to_str(), resume, no_stdin()).unwrap();
        assert_eq!(got, "from a file </goal>\nline two");
    }
}

#[test]
fn resolve_names_the_file_in_its_errors() {
    let dir = TestDir::new("tole-goal-file-err");
    let missing = dir.join("nope.txt");
    let err = resolve(None, missing.to_str(), false, no_stdin()).unwrap_err();
    assert!(format!("{err:#}").contains("nope.txt"), "{err:#}");
    let err = resolve(None, dir.to_str(), false, no_stdin())
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a regular file"), "{err}");
    let big = dir.join("big.txt");
    std::fs::write(&big, "a".repeat(MAX_GOAL_BYTES + 1)).unwrap();
    let err = resolve(None, big.to_str(), false, no_stdin())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("big.txt") && err.contains("larger than"),
        "{err}"
    );
    let empty = dir.join("empty.txt");
    std::fs::write(&empty, "\n").unwrap();
    let err = resolve(None, empty.to_str(), false, no_stdin())
        .unwrap_err()
        .to_string();
    assert!(err.contains("empty.txt") && err.contains("empty"), "{err}");
}

#[test]
fn resolve_reads_stdin_for_a_dash() {
    let got = resolve(None, Some("-"), false, Cursor::new("piped goal\n")).unwrap();
    assert_eq!(got, "piped goal");
    let err = resolve(None, Some("-"), true, Cursor::new("")).unwrap_err();
    assert!(err.to_string().contains("stdin"), "{err}");
}

/// The recipe of `tole mission --help` against `docs/mission-patterns.md`:
/// every command line it gives is the one the page gives, so the two cannot
/// drift apart unnoticed.
#[test]
fn the_help_recipe_matches_the_docs_page() {
    let docs = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mission-patterns.md"),
    )
    .expect("docs/mission-patterns.md");
    let allow = "--allow todo_write --allow 'job_*' --allow run_command --allow git";
    for needle in [
        allow,
        "< /dev/null",
        "`stopped`",
        "ApprovalRequired",
        "git_*",
        "MISSION_COMPLETE",
        "--sessions-dir",
        "--goal-file",
    ] {
        assert!(docs.contains(needle), "the docs page lacks {needle:?}");
    }
    for needle in [
        allow,
        "/dev/null",
        "`stopped`",
        "ApprovalRequired",
        "git_*",
        "--verify",
        "MISSION_COMPLETE",
        "tole mission --resume <id> --sessions-dir <dir>",
        "--goal-file <path>",
        "docs/mission-patterns.md",
    ] {
        assert!(
            UNATTENDED_HELP.contains(needle),
            "the help lacks {needle:?}"
        );
    }
    // Read in a terminal: short lines, short text.
    assert!(UNATTENDED_HELP.lines().all(|l| l.len() <= 80));
    assert!(UNATTENDED_HELP.lines().count() <= 20);
}
