//! Harness-level uteke memory loop: pre-turn recall + post-session
//! remember, both host-initiated.
//!
//! These are NOT model tools — the model cannot trigger or suppress
//! them. They are owner-configured behavior (the CLI `--memory uteke`
//! flag / `TOLE_MEMORY` env), the harness equivalent of Hermes' Mode C:
//!
//! - **Pre-turn recall**: on the first turn of a fresh session, memories
//!   relevant to the user's prompt are fetched from the owner's uteke
//!   store and injected into the user message inside a clearly marked,
//!   fenced block. The durable log stores exactly what the provider saw.
//! - **Post-session remember**: when a session settles with at least one
//!   completed turn, a compact summary lands in the room — the
//!   next session's recall can find it. Cross-session continuity is the
//!   whole point: the memory loop, not the model, makes tole durable.
//!
//! Failures degrade loudly-on-stderr and never break a turn: memory is
//! an enhancement, not a dependency. All subprocess discipline mirrors
//! `uteke.rs` (scrubbed env, hard timeout, argv-only — no shell).
//!
//! Storage layout (#422): memory lives in a uteke ROOM (`repo-<dir>`, or
//! `agent-<id>` for a child's mailbox), the replacement for namespaces,
//! which uteke 0.21 deprecates. Memory written by earlier tole versions
//! sits in the namespace of the same name; recall falls back to it while
//! the room is empty and uteke still has namespaces.

use crate::subprocess::{run_with_timeout, SUBPROCESS_TIMEOUT};
use serde_json::Value;
use std::process::Command;

/// Memory-loop configuration. `bin` is a single path element on PATH or
/// an absolute path; `room` follows the ecosystem `repo-<name>`
/// convention (sanitized with [`sanitize_namespace`]).
#[derive(Debug, Clone)]
pub struct MemoryConfig {
    pub bin: String,
    /// The uteke room memory is stored in and recalled from; also the
    /// name of the legacy namespace recall falls back to.
    pub room: String,
    /// Max recall hits injected per fresh session.
    pub limit: u32,
}

impl MemoryConfig {
    /// Config for `bin` with the ecosystem room convention:
    /// `repo-<directory name>` (e.g. a checkout at `…/riset-ai/tole`
    /// recalls from `repo-tole`). Names without a basename fall back to
    /// `repo-default`.
    pub fn for_cwd(bin: impl Into<String>, cwd: &std::path::Path) -> Self {
        let dir = cwd
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "default".to_string());
        Self {
            bin: bin.into(),
            room: format!("repo-{}", sanitize_namespace(&dir)),
            limit: 3,
        }
    }
}

/// Room / namespace charset for argv safety: `[a-zA-Z0-9._-]`, never
/// starting with a hyphen (a leading `-` would parse as a CLI flag).
/// Offending characters collapse to `_`. Public so hosts that override
/// the room (e.g. via env) apply the same rule.
pub fn sanitize_namespace(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.starts_with('-') {
        format!("_{cleaned}")
    } else {
        cleaned
    }
}

/// One recalled hit, already trimmed for injection.
#[derive(Debug, Clone, PartialEq)]
pub struct RecallHit {
    pub score: f64,
    /// Truncated to [`MAX_HIT_CHARS`].
    pub content: String,
}

const MAX_HIT_CHARS: usize = 400;

/// Hard cap on items per injection batch (#384). Enforced, never a
/// warning-only soft limit: `--limit` above this is clamped.
pub const MAX_BATCH_ITEMS: usize = 24;
/// Hard cap on the injected block's size in bytes (#384). A hit that would
/// cross it is left out whole — a hit is never cut mid-way.
pub const MAX_BATCH_BYTES: usize = 64 * 1024;

/// Semantic recall over the room. Returns hits best-first; an empty
/// store yields an empty vec (not an error). While the room is empty the
/// legacy namespace of the same name is tried (memory from before #422);
/// that fallback is soft, so it keeps working once uteke drops namespaces.
pub fn recall(cfg: &MemoryConfig, query: &str) -> Result<Vec<RecallHit>, String> {
    let limit = cfg.limit.min(MAX_BATCH_ITEMS as u32).to_string();
    // The user-controlled query goes AFTER `--`: a leading-hyphen prompt
    // must be a positional, never parsed as uteke flags (#280).
    let room = [
        "room", "recall", "--limit", &limit, "--json", "--", &cfg.room, query,
    ];
    let hits = run_recall(cfg, &room)?;
    if !hits.is_empty() {
        return Ok(hits);
    }
    let legacy = [
        "recall",
        "--namespace",
        &cfg.room,
        "--limit",
        &limit,
        "--json",
        "--",
        query,
    ];
    Ok(run_recall(cfg, &legacy).unwrap_or_default())
}

fn run_recall(cfg: &MemoryConfig, args: &[&str]) -> Result<Vec<RecallHit>, String> {
    let mut cmd = Command::new(&cfg.bin);
    crate::subprocess::scrub_env_for(&mut cmd, "memory");
    crate::subprocess::point_uteke_at_data_dir(&mut cmd)?;
    cmd.args(args);
    let out = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let snippet: String = stderr.chars().take(300).collect();
        return Err(format!("uteke recall exited {}: {}", out.status, snippet));
    }
    parse_hits(&String::from_utf8_lossy(&out.stdout))
}

/// Parse a uteke recall payload. Accepts the flat hit shape (`recall`,
/// `room recall` without a query) and the nested one (`room recall` with
/// a query: `{"memory": {...}, "score": ...}`).
fn parse_hits(stdout: &str) -> Result<Vec<RecallHit>, String> {
    let parsed: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("uteke recall output was not valid JSON: {e}"))?;
    // All-or-nothing (#384): a payload we cannot fully understand fails the
    // whole batch visibly instead of quietly injecting fewer items.
    let Some(arr) = parsed.as_array() else {
        return Err("uteke recall output was not a JSON array".into());
    };
    let mut seen = std::collections::HashSet::new();
    let mut hits = Vec::new();
    for (i, hit) in arr.iter().enumerate() {
        let record = hit.get("memory").unwrap_or(hit);
        let Some(content) = record.get("content").and_then(Value::as_str) else {
            return Err(format!("uteke recall hit #{} has no string content", i + 1));
        };
        if content.trim().is_empty() {
            continue;
        }
        // Dedup within the batch: the same fact stored twice is injected once.
        let key = content
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        hits.push(RecallHit {
            score: hit.get("score").and_then(Value::as_f64).unwrap_or(0.0),
            content: content.to_string(),
        });
    }
    hits.truncate(MAX_BATCH_ITEMS);
    Ok(hits)
}

/// The fenced block appended to the first user message. The markers are
/// explicit about origin and extent so the provider (and anyone reading
/// the durable log) can tell injected memory from the user's own words.
/// Content is truncated HERE — the single choke point before the prompt —
/// so every path into this function is bounded.
pub fn format_recall_block(cfg: &MemoryConfig, hits: &[RecallHit]) -> String {
    format_recall_block_bounded(cfg, hits, MAX_BATCH_ITEMS, MAX_BATCH_BYTES)
}

fn format_recall_block_bounded(
    cfg: &MemoryConfig,
    hits: &[RecallHit],
    max_items: usize,
    max_bytes: usize,
) -> String {
    if hits.is_empty() {
        return String::new();
    }
    let mut block = format!(
        "\n\n---\n[recalled memory · uteke room {} — injected by the host before this turn]\n",
        cfg.room
    );
    const FOOTER: &str = "[end recalled memory]";
    let mut included = 0usize;
    for hit in hits.iter().take(max_items) {
        let content: String = hit.content.chars().take(MAX_HIT_CHARS).collect();
        let line = format!("{}. ({:.2}) {}\n", included + 1, hit.score, content);
        if block.len() + line.len() + FOOTER.len() > max_bytes {
            break;
        }
        block.push_str(&line);
        included += 1;
    }
    if included == 0 {
        return String::new();
    }
    block.push_str(FOOTER);
    block
}

/// Convenience: recall + format in one call; `Ok(String::new())` when
/// nothing was found (callers append the empty string, a no-op).
pub fn recall_block(cfg: &MemoryConfig, query: &str) -> Result<String, String> {
    let hits = recall(cfg, query)?;
    Ok(format_recall_block(cfg, &hits))
}

/// Content cap for the remembered summary (the store is a knowledge
/// base, not a transcript dump — full logs stay in the JSONL session).
const MAX_REMEMBER_CHARS: usize = 2000;

/// Store the post-session summary. Returns the raw CLI output (id line)
/// on success. Known `secrets` are redacted from the summary before it
/// leaves the process (#595): the store may be a cloud one.
pub fn remember_session(
    cfg: &MemoryConfig,
    session_id: &str,
    first_prompt: &str,
    last_answer: &str,
    wrote: bool,
    secrets: &crate::secrets::SecretSet,
) -> Result<String, String> {
    fn cap(s: &str, max: usize) -> String {
        let t = s.trim();
        let one_line = t.replace('\n', " ");
        let mut out: String = one_line.chars().take(max).collect();
        if one_line.chars().count() > max {
            out.push('…');
        }
        out
    }
    // Redact before capping: a cap must never cut a secret in half and
    // leave a prefix the redactor no longer recognizes.
    let content = format!(
        "[tole session {}] {} → {}",
        session_id,
        cap(&secrets.redact(first_prompt), 300),
        cap(&secrets.redact(last_answer), 1200)
    );
    if content.chars().count() > MAX_REMEMBER_CHARS {
        // Belt-and-suspenders: never dump oversized payloads into the
        // store even if the caps above change.
        return Err("remember content exceeds cap".into());
    }
    // Issue #143: a session that executed a Write/Destructive tool is a
    // decision record, not plain context — type and tag it accordingly so
    // "every decision in this repo" is a first-class uteke retrieval.
    let (mem_type, tags): (&str, &str) = if wrote {
        ("decision", "tole,session,wrote")
    } else {
        ("context", "tole,session")
    };
    let mut cmd = Command::new(&cfg.bin);
    crate::subprocess::scrub_env_for(&mut cmd, "memory");
    crate::subprocess::point_uteke_at_data_dir(&mut cmd)?;
    cmd.arg("remember")
        .arg(&content)
        .arg("--room")
        .arg(&cfg.room)
        .arg("--type")
        .arg(mem_type)
        .arg("--tags")
        .arg(tags)
        .arg("--source")
        .arg("tole-harness")
        .arg("--source-type")
        .arg("system");
    let out = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let snippet: String = stderr.chars().take(300).collect();
        return Err(format!("uteke remember exited {}: {}", out.status, snippet));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
#[path = "../../tests/unit/memory_tests.rs"]
mod tests;
