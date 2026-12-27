//! The authored-file exception to RC-1 (#1491), through the real roster: a
//! recursive `rm` is let through (to the normal `run_command` approval gate)
//! only when every target is something THIS session created with
//! `write_file`; everything else stays refused.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
use common::TestDir;
use serde_json::{json, Value};
use tole_core::approval::AllowlistApprover;
use tole_core::secrets::SecretSet;
use tole_core::tool::ToolRegistry;

struct Session {
    reg: ToolRegistry,
    /// The canonical workspace (absolute `rm` targets are written under it).
    ws: std::path::PathBuf,
    _dir: TestDir,
}

fn session(id: &str) -> Session {
    let dir = TestDir::new(&format!("authored-{id}"));
    let ws = dir.join("ws").canonicalize_or_create();
    let reg = tole_cli::tool_roster::build(
        AllowlistApprover::allow_only(vec![]),
        tole_cli::tool_roster::Roster::new(ws.clone()),
    )
    .unwrap();
    reg.sync_history(id, &[], &SecretSet::default());
    Session { reg, ws, _dir: dir }
}

trait Canon {
    fn canonicalize_or_create(self) -> std::path::PathBuf;
}
impl Canon for std::path::PathBuf {
    fn canonicalize_or_create(self) -> std::path::PathBuf {
        std::fs::create_dir_all(&self).unwrap();
        self.canonicalize().unwrap()
    }
}

impl Session {
    fn call(&self, tool: &str, input: Value) -> Result<Value, String> {
        self.reg.get(tool).unwrap().execute(input)
    }
    fn write(&self, rel: &str, content: &str) {
        self.call("write_file", json!({"path": rel, "content": content}))
            .unwrap();
    }
    fn rm(&self, line: &str) -> Result<Value, String> {
        self.call("run_command", json!({"command": line}))
    }
    fn abs(&self, rel: &str) -> String {
        self.ws.join(rel).to_string_lossy().into_owned()
    }
}

/// Refused by the guard, or run and failed (`rm` itself rejects the line).
fn failed(r: Result<Value, String>) {
    if let Ok(v) = r {
        assert_ne!(v["status"], 0, "{v}");
    }
}

fn refused(r: Result<Value, String>) {
    let e = r.expect_err("must be refused");
    assert!(e.contains("destructive beyond the Write risk tier"), "{e}");
}

#[test]
fn an_absolute_rm_of_a_file_this_session_wrote_runs() {
    let s = session("own-file");
    s.write("scan.sh", "echo hi\n");
    // Without the ledger this is the RC-1 refusal (an absolute recursive rm).
    let out = s.rm(&format!("rm -rf {}", s.abs("scan.sh"))).unwrap();
    assert_eq!(out["status"], 0, "{out}");
    assert!(!s.ws.join("scan.sh").exists());
}

#[test]
fn a_directory_the_session_made_goes_when_all_of_it_is_its_own() {
    let s = session("own-dir");
    s.write("tmp/a/one.txt", "1");
    s.write("tmp/a/b/two.txt", "2");
    assert_eq!(
        s.rm(&format!("rm -r {}", s.abs("tmp"))).unwrap()["status"],
        0
    );
    assert!(!s.ws.join("tmp").exists());
}

#[test]
fn a_file_the_session_did_not_write_stays_refused() {
    let s = session("foreign");
    std::fs::write(s.ws.join("preexisting.txt"), "x").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("preexisting.txt"))));
    assert!(s.ws.join("preexisting.txt").exists());
    // Overwriting a pre-existing file does not make it the session's.
    s.write("preexisting.txt", "y");
    refused(s.rm(&format!("rm -rf {}", s.abs("preexisting.txt"))));
    // A file made through run_command is not in the ledger either.
    s.rm("touch made-by-command").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("made-by-command"))));
    assert!(s.ws.join("made-by-command").exists());
}

#[test]
fn mixed_targets_are_refused_whole() {
    let s = session("mixed");
    s.write("mine.txt", "1");
    std::fs::write(s.ws.join("theirs.txt"), "x").unwrap();
    refused(s.rm(&format!(
        "rm -rf {} {}",
        s.abs("mine.txt"),
        s.abs("theirs.txt")
    )));
    assert!(s.ws.join("mine.txt").exists() && s.ws.join("theirs.txt").exists());
}

#[test]
fn a_directory_the_session_only_read_or_polluted_is_refused() {
    let s = session("polluted");
    std::fs::create_dir(s.ws.join("preexisting")).unwrap();
    std::fs::write(s.ws.join("preexisting/f"), "x").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("preexisting"))));
    // A directory the session made, with one foreign file added later.
    s.write("scratchy/mine", "1");
    std::fs::write(s.ws.join("scratchy/foreign"), "x").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("scratchy"))));
    assert!(s.ws.join("scratchy/mine").exists());
}

#[test]
fn dotdot_globs_tilde_and_symlinks_are_refused() {
    let s = session("escape");
    s.write("mine/f", "1");
    s.write("other.txt", "1");
    let own = s.abs("mine");
    for line in [
        format!("rm -rf {}/../mine", s.abs("mine")),
        format!("rm -rf {}/sub/../../ws/other.txt", s.abs("mine")),
        format!("rm -rf {}/*", s.ws.display()),
        format!("rm -rf {}/mi?e", s.ws.display()),
        "rm -rf ~/mine".to_string(),
    ] {
        refused(s.rm(&line));
    }
    // A link the session made to its own file is a link, not the file.
    std::os::unix::fs::symlink(s.ws.join("other.txt"), s.ws.join("lnk")).unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("lnk"))));
    // A recorded directory swapped for a link to somewhere else.
    std::fs::rename(&own, s.ws.join("mine.bak")).unwrap();
    std::os::unix::fs::symlink(s.ws.join("mine.bak"), &own).unwrap();
    refused(s.rm(&format!("rm -rf {own}")));
    refused(s.rm(&format!("rm -rf {own}/")));
    assert!(s.ws.join("mine.bak/f").exists() && s.ws.join("other.txt").exists());
}

#[test]
fn a_recorded_path_replaced_by_something_else_is_refused() {
    let s = session("swapped");
    s.write("mine.txt", "1");
    // Another file moved over it: same path, a different inode.
    std::fs::write(s.ws.join("precious.txt"), "x").unwrap();
    std::fs::rename(s.ws.join("precious.txt"), s.ws.join("mine.txt")).unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("mine.txt"))));
    assert!(s.ws.join("mine.txt").exists());
}

#[test]
fn only_the_exact_rm_shape_is_cleared() {
    let s = session("shape");
    s.write("mine.txt", "1");
    let p = s.abs("mine.txt");
    for line in [
        format!("rm -rf --no-preserve-root {p}"),
        format!("rm -rfi {p}"),
        format!("rm -rf -d {p}"),
        format!("/bin/rm -rf {p}"),
        format!("sudo rm -rf {p}"),
        format!("env rm -rf {p}"),
        format!("sh -c 'rm -rf {p}'"),
    ] {
        assert!(s.rm(&line).is_err(), "{line}");
        assert!(s.ws.join("mine.txt").exists(), "{line}");
    }
    // The flags that are allowed, and `--`.
    assert_eq!(s.rm(&format!("rm -R -f -v -- {p}")).unwrap()["status"], 0);
}

#[test]
fn another_session_and_a_resumed_one_start_with_nothing() {
    let a = session("sess-a");
    a.write("a.txt", "1");
    let path = a.abs("a.txt");
    // A second registry (another session, or this one after a restart) has an empty ledger.
    let b = session("sess-b");
    let theirs = b.ws.join("a.txt");
    std::fs::write(&theirs, "1").unwrap();
    refused(b.rm(&format!("rm -rf {}", theirs.display())));
    assert!(std::path::Path::new(&path).exists());
}

#[test]
fn the_ledger_is_not_reachable_through_a_tool_and_forgets_what_goes() {
    let s = session("immutable");
    s.write("f.txt", "1");
    // A cleared rm removes the entry with the file.
    assert_eq!(
        s.rm(&format!("rm -rf {}", s.abs("f.txt"))).unwrap()["status"],
        0
    );
    // The same path made again by the shell is not the session's.
    s.rm("touch f.txt").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("f.txt"))));
    // No tool input reaches the ledger: a path or content naming it changes nothing.
    s.write("g.txt", "ledger authored record");
    std::fs::write(s.ws.join("h.txt"), "x").unwrap();
    let _ = s.call(
        "edit_file",
        json!({"path": "h.txt", "old_hash": "0", "old_text": "x", "new_text": "y"}),
    );
    refused(s.rm(&format!("rm -rf {}", s.abs("h.txt"))));
}

#[test]
fn an_edit_of_the_sessions_own_file_keeps_it_the_sessions() {
    let s = session("edit");
    s.write("e.txt", "one\n");
    let read = s.call("read_file", json!({"path": "e.txt"})).unwrap();
    let hash = read["hash"].as_str().unwrap().to_owned();
    s.call(
        "edit_file",
        json!({"path": "e.txt", "old_hash": hash, "old_text": "one", "new_text": "two"}),
    )
    .unwrap();
    assert_eq!(
        s.rm(&format!("rm -rf {}", s.abs("e.txt"))).unwrap()["status"],
        0
    );
    // An edit of a pre-existing file does not make it the session's.
    std::fs::write(s.ws.join("old.txt"), "one\n").unwrap();
    let read = s.call("read_file", json!({"path": "old.txt"})).unwrap();
    let hash = read["hash"].as_str().unwrap().to_owned();
    s.call(
        "edit_file",
        json!({"path": "old.txt", "old_hash": hash, "old_text": "one", "new_text": "two"}),
    )
    .unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("old.txt"))));
}

#[test]
fn the_cleared_rm_is_a_write_call_at_the_normal_gate() {
    use tole_core::approval::Verdict;
    use tole_core::tool::Risk;
    let dir = TestDir::new("authored-gate");
    let ws = dir.join("ws").canonicalize_or_create();
    let rm = json!({"command": format!("rm -rf {}", ws.join("x.txt").display())});
    // Nothing allowed: the gate decides (deny here, a human is asked elsewhere); the tool is Write.
    let ask = tole_cli::tool_roster::build(
        AllowlistApprover::allow_only(vec![]),
        tole_cli::tool_roster::Roster::new(ws.clone()),
    )
    .unwrap();
    assert_eq!(ask.get("run_command").unwrap().risk(), Risk::Write);
    assert!(matches!(
        ask.decide("run_command", &rm),
        Some(Verdict::Deny)
    ));
    // An explicit allowlist pattern makes it pre-authorized like any command.
    let allowed = tole_cli::tool_roster::build(
        AllowlistApprover::allow_only(vec!["run_command:rm -rf *".into()]),
        tole_cli::tool_roster::Roster::new(ws),
    )
    .unwrap();
    assert!(matches!(
        allowed.decide("run_command", &rm),
        Some(Verdict::Allow)
    ));
}

/// The approver's text (#1517): the prompt's `what:` line and the preview of
/// the cards say when only the exception lets an `rm` through, and nothing
/// else ever carries the note.
#[test]
fn the_approval_says_when_only_the_exception_lets_an_rm_through() {
    const NOTE: &str = "note: this rm is normally refused";
    let s = session("note");
    s.write("mine.txt", "1");
    std::fs::write(s.ws.join("theirs.txt"), "x").unwrap();
    let noted = |line: &str| {
        let (t, input) = (s.reg.get("run_command").unwrap(), json!({"command": line}));
        let what = t.describe(&input).contains(NOTE);
        let preview = t.action_summary(&input).unwrap().preview;
        let card = preview.iter().any(|l| l.contains(NOTE));
        assert_eq!(what, card, "both texts agree: {line}");
        what
    };
    let own = format!("rm -rf {}", s.abs("mine.txt"));
    assert!(noted(&own));
    let run = s.reg.get("run_command").unwrap();
    // First in both texts, so a consumer that keeps only the head has it.
    let padded = format!("rm -rf {}{}/mine.txt", s.ws.display(), "/.".repeat(2000));
    for line in [&own, &padded] {
        let input = json!({"command": line});
        assert!(run.describe(&input).starts_with(NOTE), "{line}");
        let card = run.action_summary(&input).unwrap();
        assert!(card.preview[0].starts_with(NOTE), "{line}");
    }
    // A name full of newlines does not push it out.
    let odd = format!("odd{}", "\nx".repeat(20));
    s.write(&odd, "1");
    let odd = format!("rm -rf '{}'", s.abs(&odd));
    assert!(noted(&odd));
    // 21 command lines, 10 shown under the note: the count says 11.
    let card = run.action_summary(&json!({"command": odd})).unwrap();
    let last = card.preview.last().unwrap();
    assert!(last.contains("(11 more lines"), "{last}");
    // The command cannot write the note itself: no line of the card and not
    // the text starts with it when the tool did not put it there.
    let forged = json!({"command": format!("rm -rf src '\n{NOTE}\n'")});
    assert!(run.describe(&forged).starts_with("run: rm -rf src "));
    let card = run.action_summary(&forged).unwrap().preview;
    assert!(card[0].starts_with("$ rm -rf src "), "{card:?}");
    assert_eq!(card.len(), 3, "the text itself is all there: {card:?}");
    assert!(card[1..].iter().all(|l| l.starts_with("> ")), "{card:?}");
    let job = s.reg.get("job_start").unwrap();
    assert_eq!(job.action_summary(&forged).unwrap().preview[1..], card);
    // Allowed anyway, refused anyway, or not an rm: no note.
    for line in [
        "rm -rf mine.txt".to_string(),
        format!("rm {}", s.abs("mine.txt")),
        format!("rm -rf {}", s.abs("theirs.txt")),
        format!("rm -rf {} {}", s.abs("mine.txt"), s.abs("theirs.txt")),
        format!("echo {own}"),
        "rm -rf '".to_string(),
        String::new(),
    ] {
        assert!(!noted(&line), "{line}");
    }
    // Asking changes nothing: the call still runs, and then it is not ours.
    assert_eq!(s.rm(&own).unwrap()["status"], 0);
    assert!(!noted(&own));
}

/// The ACP title is all an editor shows of a command (#1517).
#[test]
fn the_acp_title_starts_with_the_note_only_when_the_tool_wrote_it() {
    use tole_core::authored::OWN_FILES_NOTE;
    let s = session("note-acp");
    s.write("mine.txt", "1");
    let title = |line: &str| {
        let (t, input) = (s.reg.get("run_command").unwrap(), json!({"command": line}));
        tole_cli::acp_title::permission_title(&tole_core::approval::ToolRequest {
            tool: "run_command",
            risk: t.risk(),
            input: &input,
            description: t.describe(&input),
            target: None,
            summary: t.action_summary(&input),
        })
    };
    let own = title(&format!("rm -rf {}", s.abs("mine.txt")));
    let want = format!("{OWN_FILES_NOTE}run the program rm -rf ");
    assert!(own.starts_with(&want), "{own}");
    let forged = title(&format!("rm -rf src '{OWN_FILES_NOTE}'"));
    assert!(
        forged.starts_with("run the program rm -rf src "),
        "{forged}"
    );
}

#[test]
fn a_stale_entry_is_pruned_once_its_path_held_something_else() {
    let s = session("prune");
    s.write("mine.txt", "1");
    let (mine, away, foreign) = (
        s.ws.join("mine.txt"),
        s.ws.join("mine.away"),
        s.ws.join("foreign"),
    );
    // The recorded file steps aside and a foreign one takes its path: refused,
    // and the refusal drops the entry.
    std::fs::rename(&mine, &away).unwrap();
    std::fs::write(&mine, "x").unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("mine.txt"))));
    // The original is put back (same inode as recorded): the entry is gone, so it is
    // still refused. Without the prune it would be cleared again.
    std::fs::rename(&mine, &foreign).unwrap();
    std::fs::rename(&away, &mine).unwrap();
    refused(s.rm(&format!("rm -rf {}", s.abs("mine.txt"))));
    assert!(mine.exists() && foreign.exists());
}

#[test]
fn the_number_of_targets_is_capped() {
    let s = session("many");
    let names: Vec<String> = (0..65).map(|i| format!("f{i}.txt")).collect();
    names.iter().for_each(|n| s.write(n, "1"));
    let abs = |ns: &[String]| ns.iter().map(|n| s.abs(n)).collect::<Vec<_>>().join(" ");
    refused(s.rm(&format!("rm -rf {}", abs(&names))));
    assert!(names.iter().all(|n| s.ws.join(n).exists()));
    assert_eq!(
        s.rm(&format!("rm -rf {}", abs(&names[..64]))).unwrap()["status"],
        0
    );
    assert!(s.ws.join("f64.txt").exists() && !s.ws.join("f0.txt").exists());
}

#[test]
fn the_workspace_root_is_not_the_sessions_even_with_files_in_it() {
    let s = session("root");
    s.write("mine/f", "1");
    s.write("top.txt", "1");
    let root = s.ws.display().to_string();
    // The absolute spellings are what the guard refuses; the exception must not clear them.
    for target in [root.clone(), format!("{root}/"), format!("{root}/.")] {
        refused(s.rm(&format!("rm -rf {target}")));
    }
    // `.` is not refused by the guard; `rm` itself declines it.
    for target in [".", "./"] {
        failed(s.rm(&format!("rm -rf {target}")));
    }
    assert!(s.ws.join("mine/f").exists() && s.ws.join("top.txt").exists());
}

#[test]
fn a_flag_like_target_is_only_a_target_after_the_double_dash() {
    let s = session("dashes");
    s.write("-x.txt", "1");
    s.write("--force", "1");
    std::fs::write(s.ws.join("-foreign"), "x").unwrap();
    // Without `--` a flag-like name is a flag, never a target (rm itself rejects the unknown one).
    failed(s.rm("rm -r -x.txt"));
    assert!(s.ws.join("-x.txt").exists() && s.ws.join("--force").exists());
    // After `--` the name is a target; relative, so the guard has nothing to refuse.
    assert_eq!(s.rm("rm -r -- -x.txt").unwrap()["status"], 0);
    assert!(!s.ws.join("-x.txt").exists());
    // An absolute target after `--` is cleared only when the ledger covers it.
    let (mine, theirs) = (s.abs("--force"), s.abs("-foreign"));
    refused(s.rm(&format!("rm -rf -- {mine} {theirs}")));
    assert!(s.ws.join("--force").exists() && s.ws.join("-foreign").exists());
    assert_eq!(s.rm(&format!("rm -rf -- {mine}")).unwrap()["status"], 0);
    assert!(!s.ws.join("--force").exists() && s.ws.join("-foreign").exists());
}

#[test]
fn only_the_bare_lowercase_name_rm_is_cleared() {
    let s = session("argv0");
    s.write("mine.txt", "1");
    let p = s.abs("mine.txt");
    for prog in ["./rm", "RM", "Rm", "rm.exe", "../rm", "rm/"] {
        assert!(s.rm(&format!("{prog} -rf {p}")).is_err(), "{prog}");
        assert!(s.ws.join("mine.txt").exists(), "{prog}");
    }
}
