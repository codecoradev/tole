//! What a mission's turns did, read from the durable ledger (#1539): whether a
//! turn made progress, what the model is told after a capped or looping turn,
//! and the work counts of the end-of-mission summary.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tole_core::entry::{Entry, EntryType};
use tole_core::file_tools::content_hash;
use tole_core::storage::{JsonlStorage, Storage};
use tole_core::tool::{Risk, ToolRegistry};

/// The native tools that write a file's text. `delete_file` (`Destructive`)
/// writes nothing and an MCP tool's effect is unknown, so neither counts.
const FILE_WRITERS: [&str; 2] = ["write_file", "edit_file"];
/// The tools that run a command line.
const COMMANDS: [&str; 2] = ["run_command", "job_start"];
/// Paths named in the summary; the rest is only counted.
const MAX_PATHS: usize = 20;
const MAX_PATH_CHARS: usize = 200;

/// A tool call and its successful result.
struct Done<'a> {
    tool: &'a str,
    input: &'a Value,
    output: &'a Value,
}

fn tool_of(e: &Entry) -> Option<&str> {
    (e.kind.as_str() == EntryType::INTENT).then(|| e.payload["tool"].as_str())?
}

/// The calls of `entries` that settled as successful, in order.
fn succeeded(entries: &[Entry]) -> Vec<Done<'_>> {
    let mut open: HashMap<&str, (&str, &Value)> = HashMap::new();
    let mut done = Vec::new();
    for e in entries {
        if let Some(tool) = tool_of(e) {
            open.insert(&e.id, (tool, &e.payload["input"]));
        } else if e.kind.as_str() == EntryType::TOOL_RESULT && e.payload["ok"] == json!(true) {
            if let Some((tool, input)) = e.parent_id.as_deref().and_then(|p| open.remove(p)) {
                let output = &e.payload["output"];
                done.push(Done {
                    tool,
                    input,
                    output,
                });
            }
        }
    }
    done
}

/// A successful file write; an `edit_file` whose new content hash is the one
/// it started from changed nothing and is none.
fn wrote(d: &Done) -> bool {
    let same = d.input["old_hash"].is_string() && d.input["old_hash"] == d.output["new_hash"];
    FILE_WRITERS.contains(&d.tool) && !same
}

/// One spelling per path: `./a`, `x//a` and `a` are the same file.
fn path_of(d: &Done) -> Option<PathBuf> {
    let path = Path::new(d.input["path"].as_str()?);
    Some(
        path.components()
            .filter(|c| *c != Component::CurDir)
            .collect(),
    )
}

/// Per call: a write that left its file in a state this session had not seen
/// there. Going back and forth between two texts is new only the first time.
fn new_writes(done: &[Done]) -> Vec<bool> {
    let mut seen: HashSet<(PathBuf, String)> = HashSet::new();
    let text = |v: &Value| v.as_str().map(str::to_string);
    let one = |d: &Done| {
        let (true, Some(path)) = (wrote(d), path_of(d)) else {
            return false;
        };
        if let Some(before) = text(&d.input["old_hash"]) {
            seen.insert((path.clone(), before));
        }
        let after = match d.tool {
            "write_file" => d.input["content"].as_str().map(content_hash),
            _ => text(&d.output["new_hash"]),
        };
        after.is_some_and(|h| seen.insert((path, h)))
    };
    done.iter().map(one).collect()
}

/// Completed tasks of the last task list written in these calls, if any.
fn completed_todos(done: &[Done]) -> Option<usize> {
    let last = done.iter().rev().find(|d| d.tool == "todo_write")?;
    let is_done = |t: &&Value| t["status"] == json!("completed");
    Some(last.output.as_array()?.iter().filter(is_done).count())
}

/// Did the turn that starts at `entries[from]` make progress: a file write
/// that succeeded, or more completed todos than before it? Reads, failed
/// edits, commands and a write that brings back a text the file already had in
/// this session do not count. After a loop trip on the tool `looped` the repeated call does not
/// count either, even its first time. It is that tool's last well-formed call:
/// a malformed one is recorded with its raw text and leaves the guard's count alone.
pub fn made(entries: &[Entry], from: usize, looped: Option<&str>) -> bool {
    let from = from.min(entries.len());
    let repeated = entries[from..]
        .iter()
        .rfind(|e| looped.is_some() && tool_of(e) == looped && e.payload["input"].is_object())
        .map(|e| &e.payload["input"]);
    let is_repeat = |d: &Done| looped == Some(d.tool) && repeated == Some(d.input);
    let mut done = succeeded(entries);
    let start = succeeded(&entries[..from]).len();
    let new = new_writes(&done);
    if (start..done.len()).any(|i| new[i] && !is_repeat(&done[i])) {
        return true;
    }
    let before = completed_todos(&done[..start]).unwrap_or(0);
    let others = done.drain(start..).filter(|d| !is_repeat(d));
    completed_todos(&others.collect::<Vec<_>>()).is_some_and(|now| now > before)
}

/// `tole-core`'s poll budget (120 polls in one turn) also settles as
/// `BudgetExhausted`; it is a wait, not a step cap, and its error entry says so.
pub fn poll_budget_spent(s: &JsonlStorage) -> bool {
    let detail = s
        .entries()
        .last()
        .and_then(|e| e.payload["detail"].as_str());
    detail.is_some_and(|d| d.starts_with("poll budget"))
}

/// The continuation after a turn that used its whole step limit.
pub fn capped_prompt(progress: bool) -> String {
    if progress {
        "Your last turn used its whole step limit while making progress. Go on with the next \
         open step of the plan, and verify the work if a verify gate exists."
    } else {
        "Your last turn used its whole step limit without finishing. Stop \
         gathering information and produce the deliverable now, then verify \
         it if a verify gate exists."
    }
    .into()
}

/// The one continuation after the loop guard ended a turn.
pub fn loop_prompt(tool: &str, count: usize) -> String {
    format!(
        "The loop guard ended your last turn: you called `{tool}` with identical input {count} \
         times in a row. Do not repeat that call. Re-read its target (the file as it is now, or \
         the last error), then change your approach. If this happens again without progress, \
         the mission stops."
    )
}

/// Tool calls by risk tier over the whole session (risk from the live registry).
pub fn tool_calls(entries: &[Entry], registry: &ToolRegistry) -> Value {
    let mut n = [0u64; 3];
    for tool in entries.iter().filter_map(tool_of) {
        n[match registry.get(tool).map_or(Risk::ReadOnly, |t| t.risk()) {
            Risk::ReadOnly => 0,
            Risk::Write => 1,
            Risk::Destructive => 2,
        }] += 1;
    }
    json!({"readonly": n[0], "write": n[1], "destructive": n[2]})
}

/// Files written and commands run over the whole session, for the coordinator
/// that takes over: `{files_written, paths, commands_run}`. The ledger is
/// already redacted; the paths are made one-line, terminal-safe and bounded.
pub fn work(entries: &[Entry]) -> Value {
    let done = succeeded(entries);
    let mut paths: Vec<String> = Vec::new();
    for raw in done
        .iter()
        .filter(|d| wrote(d))
        .filter_map(|d| d.input["path"].as_str())
    {
        let safe = tole_core::plugin_lock::terminal_safe(raw).replace(['\n', '\t'], " ");
        let path = safe
            .trim_start_matches("./")
            .chars()
            .take(MAX_PATH_CHARS)
            .collect();
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let files = paths.len();
    paths.truncate(MAX_PATHS);
    let commands = done.iter().filter(|d| COMMANDS.contains(&d.tool)).count();
    json!({"files_written": files, "paths": paths, "commands_run": commands})
}

/// The printed form of [`work`]; `None` when the session wrote and ran nothing.
pub fn work_line(work: &Value) -> Option<String> {
    let n = |k: &str| work[k].as_u64().unwrap_or(0);
    let (files, commands) = (n("files_written"), n("commands_run"));
    if files + commands == 0 {
        return None;
    }
    let named = work["paths"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut list: Vec<&str> = named.iter().filter_map(Value::as_str).collect();
    if files > list.len() as u64 {
        list.push("...");
    }
    let list = match list.is_empty() {
        true => String::new(),
        false => format!(" ({})", list.join(", ")),
    };
    Some(format!(
        "files written: {files}{list}  commands run: {commands}"
    ))
}

#[cfg(test)]
#[path = "../../tests/unit/mission_progress_tests.rs"]
mod tests;
