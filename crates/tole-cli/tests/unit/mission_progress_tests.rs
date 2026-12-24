//! Unit tests of `mission/progress.rs` (#1539), included by `#[path]`: what
//! counts as progress, from ledger entries alone.

use super::*;
use tole_core::entry::NewEntry;
use tole_core::storage::Commit;

/// A session ledger with the entries the turn loop writes for a tool call.
struct Log(JsonlStorage, usize);

impl Log {
    fn new(tag: &str) -> Self {
        let d = crate::test_dir::TestDir::new(&format!("tole-progress-{tag}"));
        Self(JsonlStorage::create(&d, "p", None).unwrap(), 0)
    }
    fn len(&self) -> usize {
        self.0.entries().len()
    }
    fn call(&mut self, tool: &str, input: Value, result: Result<Value, &str>) -> &mut Self {
        self.1 += 1;
        let id = format!("intent_{}", self.1);
        let intent = NewEntry {
            id: Some(id.clone()),
            parent_id: None,
            kind: EntryType::new(EntryType::INTENT),
            payload: json!({"tool": tool, "input": input}),
            timestamp: 0,
        };
        let (kind, payload) = match result {
            Ok(v) => (EntryType::TOOL_RESULT, json!({"ok": true, "output": v})),
            Err(e) => (EntryType::ERROR, json!({"ok": false, "error": e})),
        };
        let settled = NewEntry::with_parent(&id, EntryType::new(kind), payload);
        self.0.commit(Commit::new().entry(intent)).unwrap();
        self.0.commit(Commit::new().entry(settled)).unwrap();
        self
    }
    fn write(&mut self, path: &str, content: &str) -> &mut Self {
        self.call(
            "write_file",
            json!({"path": path, "content": content}),
            Ok(json!({"path": path})),
        )
    }
    fn todos(&mut self, statuses: &[&str]) -> &mut Self {
        let list: Vec<Value> = statuses.iter().map(|s| json!({"status": s})).collect();
        self.call("todo_write", json!({"todos": list}), Ok(json!(list)))
    }
    fn made(&self, from: usize, looped: bool) -> bool {
        made(self.0.entries(), from, looped.then_some("write_file"))
    }
}

#[test]
fn a_successful_file_write_is_progress_and_only_in_its_own_turn() {
    let mut l = Log::new("write");
    l.write("a.rs", "x");
    assert!(l.made(0, false));
    let next = l.len();
    assert!(
        !l.made(next, false),
        "an earlier turn's write is not this one's"
    );
    let edit = json!({"path": "a.rs", "old_hash": "h1", "old_text": "x", "new_text": "y"});
    l.call("edit_file", edit, Ok(json!({"new_hash": "h2"})));
    assert!(l.made(next, false));
}

#[test]
fn reads_commands_and_failed_or_empty_edits_are_not_progress() {
    let mut l = Log::new("none");
    l.call("read_file", json!({"path": "a.rs"}), Ok(json!("text")))
        .call(
            "run_command",
            json!({"argv": ["make"]}),
            Ok(json!({"status": 0})),
        )
        .call("edit_file", json!({"path": "a.rs"}), Err("stale anchor"))
        .call("write_file", json!({"path": "../x"}), Err("refused"))
        .call(
            "edit_file",
            json!({"path": "a.rs", "old_hash": "h1"}),
            Ok(json!({"new_hash": "h1"})),
        )
        .call("mcp_x_write", json!({"path": "a.rs"}), Ok(json!("ok")));
    assert!(!l.made(0, false));
}

#[test]
fn only_a_rise_of_the_completed_todos_is_progress() {
    let mut l = Log::new("todo");
    l.todos(&["in_progress", "pending"]);
    assert!(!l.made(0, false), "a plan alone is not progress");
    let turn2 = l.len();
    l.todos(&["completed", "in_progress"]);
    assert!(l.made(turn2, false));
    let turn3 = l.len();
    l.todos(&["completed", "pending"]);
    assert!(!l.made(turn3, false), "the same count did not rise");
    let turn4 = l.len();
    l.todos(&["completed", "completed"])
        .todos(&["pending", "completed"]);
    assert!(!l.made(turn4, false), "the turn's last list is what counts");
}

#[test]
fn the_repeated_call_of_a_loop_is_not_progress_but_other_work_is() {
    let mut l = Log::new("loop");
    l.write("a.rs", "x").write("a.rs", "x");
    assert!(!l.made(0, true));
    assert!(l.made(0, false), "without a trip the write counts");
    let turn2 = l.len();
    l.write("b.rs", "y").write("a.rs", "x").write("a.rs", "x");
    assert!(l.made(turn2, true));
}

/// A malformed call between the repeats is recorded too, with its raw text; it
/// must not pass for the repeated call and turn the loop into progress.
#[test]
fn a_malformed_call_inside_a_loop_does_not_hide_the_repeat() {
    let mut l = Log::new("malformed");
    l.write("a.rs", "x").write("a.rs", "x").call(
        "write_file",
        json!("{\"path\": "),
        Err("invalid arguments"),
    );
    assert!(!l.made(0, true));
}

/// A write that brings back a text the file already had is no progress, by
/// `write_file` or `edit_file` and however the path is spelled.
#[test]
fn a_text_the_file_already_had_is_not_progress() {
    let edit = |l: &mut Log, path: &str, from: &str, to: &str| {
        let (from, to) = (content_hash(from), content_hash(to));
        let input = json!({"path": path, "old_hash": from});
        l.call("edit_file", input, Ok(json!({"new_hash": to})));
    };
    let mut l = Log::new("rewrite");
    l.write("a.rs", "x").write("b.rs", "x");
    let mut from = l.len();
    l.write("./a.rs", "x");
    assert!(!l.made(from, false), "the same text again");
    from = l.len();
    edit(&mut l, "a.rs", "x", "y");
    assert!(l.made(from, false), "a new text");
    from = l.len();
    edit(&mut l, "a.rs", "y", "x");
    edit(&mut l, "./a.rs", "x", "y");
    l.write("a.rs", "x").write("a.rs", "y");
    assert!(!l.made(from, false), "back and forth between two texts");
    from = l.len();
    edit(&mut l, "c.rs", "before", "after");
    edit(&mut l, "c.rs", "after", "before");
    assert!(l.made(from, false), "the first change was new");
    from = l.len();
    l.write("c.rs", "before");
    assert!(
        !l.made(from, false),
        "the text it had before the first edit"
    );
}

/// The repeated call of a loop is never progress, a task list included.
#[test]
fn a_looping_todo_write_is_not_progress() {
    let mut l = Log::new("todo-loop");
    l.todos(&["pending", "pending"]);
    let from = l.len();
    l.todos(&["completed", "pending"])
        .todos(&["completed", "pending"]);
    assert!(!made(l.0.entries(), from, Some("todo_write")));
    assert!(l.made(from, false), "without a trip it counts");
    assert!(made(l.0.entries(), from, Some("read_file")));
}

#[test]
fn work_names_each_written_file_once_bounded_and_terminal_safe() {
    let mut l = Log::new("work");
    l.write("a.rs", "1")
        .write("./a.rs", "2")
        .write("ev\u{1b}[31mil\n\u{202e}.rs", "3")
        .call("write_file", json!({"path": "no.rs"}), Err("refused"))
        .call(
            "run_command",
            json!({"argv": ["false"]}),
            Ok(json!({"status": 1})),
        )
        .call("run_command", json!({"argv": ["rm"]}), Err("refused"))
        .call(
            "job_start",
            json!({"argv": ["make"]}),
            Ok(json!({"job": "j"})),
        );
    let w = work(l.0.entries());
    assert_eq!(
        w,
        json!({"files_written": 2, "paths": ["a.rs", "ev[31mil .rs"], "commands_run": 2})
    );
    assert_eq!(
        work_line(&w).unwrap(),
        "files written: 2 (a.rs, ev[31mil .rs)  commands run: 2"
    );
    for i in 0..30 {
        l.write(&format!("{i}{}", "z".repeat(300)), "x");
    }
    let w = work(l.0.entries());
    assert_eq!(w["files_written"], 32);
    let paths = w["paths"].as_array().unwrap();
    assert_eq!(paths.len(), MAX_PATHS);
    assert!(paths
        .iter()
        .all(|p| p.as_str().unwrap().len() <= MAX_PATH_CHARS));
    assert!(work_line(&w).unwrap().contains(", ...)  commands run: 2"));
    assert_eq!(work_line(&work(&[])), None, "nothing done, no line");
    let only_commands = json!({"files_written": 0, "paths": [], "commands_run": 1});
    assert_eq!(
        work_line(&only_commands).unwrap(),
        "files written: 0  commands run: 1"
    );
}
