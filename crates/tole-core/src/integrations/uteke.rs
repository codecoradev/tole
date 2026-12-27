//! Uteke first-class tools (B4/B5): semantic memory recall + documents.
//!
//! Two tools, both shelling out to the local `uteke` CLI (reuse over
//! embedding — the memory engine already exists):
//!
//! - `uteke_recall` (B5 rename of `uteke_search`): ReadOnly semantic
//!   recall, optionally room-scoped. The old name promised "search" but
//!   the CLI op is `recall` — now the tool name matches the verb.
//! - `uteke_document` (B4): create-or-update a markdown document in the
//!   uteke store and optionally link it to a room. Risk::Write — it
//!   mutates the owner's memory store. This is the owner's
//!   markdown-to-room workflow (agent drafts → durable knowledge).
//!
//! Both tools are registered behind startup probing (see the host): if
//! the `uteke` binary is missing, they are skipped with a warning
//! instead of appearing as phantom tools that fail on every call.

use crate::subprocess::{run_with_timeout, run_with_timeout_stdin, SUBPROCESS_TIMEOUT};
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::process::Command;

/// Longest room id of uteke's `category:title` convention (uteke 0.24).
const MAX_CONVENTIONAL_ROOM_ID_LEN: usize = 64;

const ROOM_ID_ERR: &str = "room must be [a-zA-Z0-9-_] (not starting with a hyphen) or uteke's \
     category:title form (lowercase, exactly one colon, at most 64 characters)";

/// True for uteke's `category:title` room id, mirroring uteke 0.24
/// (`^[a-z][a-z0-9-]*:[a-z0-9][a-z0-9._-]*$`, at most 64 bytes, one colon).
fn is_category_title_room(id: &str) -> bool {
    if id.len() > MAX_CONVENTIONAL_ROOM_ID_LEN {
        return false;
    }
    let Some((category, title)) = id.split_once(':') else {
        return false;
    };
    let mut c = category.bytes();
    let category_ok = matches!(c.next(), Some(b'a'..=b'z'))
        && c.all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
    let mut t = title.bytes();
    let title_ok = matches!(t.next(), Some(b'a'..=b'z' | b'0'..=b'9'))
        && t.all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'));
    category_ok && title_ok
}

/// The one room-id check shared by `uteke_recall` and `uteke_document`.
///
/// Accepts the legacy charset `[a-zA-Z0-9-_]` (unchanged, no leading hyphen,
/// as `repo-*`, `profile-*` and `agent-*` rooms use) and uteke's
/// `category:title` form. Neither can start with `-`, so a room can never be
/// parsed as an argv flag; callers also pass it as a positional value after
/// `room <sub>`, never as a flag.
fn validate_room_id(room: &str) -> Result<(), String> {
    let legacy = !room.is_empty()
        && !room.starts_with('-')
        && room
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if legacy || is_category_title_room(room) {
        Ok(())
    } else {
        Err(ROOM_ID_ERR.into())
    }
}

/// ReadOnly semantic recall over the local uteke store (room-optional).
#[derive(Debug, Clone)]
pub struct UtekeRecallTool {
    /// Max results (passed as `--limit`).
    pub limit: u32,
}

impl UtekeRecallTool {
    pub fn new() -> Self {
        Self { limit: 5 }
    }
}

impl Default for UtekeRecallTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for UtekeRecallTool {
    fn name(&self) -> &str {
        "uteke_recall"
    }

    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }

    fn summary(&self) -> String {
        "Recall relevant long-term memories from uteke, optionally scoped to a room.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let q = input
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("<missing query>");
        match input.get("room").and_then(Value::as_str) {
            Some(room) => format!("uteke room recall {room:?}: {q}"),
            None => format!("uteke recall: {q}"),
        }
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Semantic query for the uteke memory index" },
                "room": { "type": "string", "description": "Optional room id to scope the recall" }
            },
            "required": ["query"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let query = input
            .get("query")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must be {\"query\": \"...\"}".to_owned())?;
        if query.trim().is_empty() {
            return Err("query must not be empty".into());
        }
        // A leading-dash query would reach the uteke binary as a CLI FLAG,
        // not as search text (`uteke recall "--store /elsewhere"`) — the
        // same argv-flag-injection defense as the room check below.
        // (CodeCora scan 2026-09-18, MAJOR.)
        if query.starts_with('-') {
            return Err("query must not start with '-'".into());
        }
        let mut cmd = Command::new("uteke");
        crate::subprocess::scrub_env_for(&mut cmd, "uteke");
        crate::subprocess::point_uteke_at_data_dir(&mut cmd)?;
        match input.get("room").and_then(Value::as_str) {
            Some(room) if !room.trim().is_empty() => {
                // Same argv-flag-injection defense as UtekeDocumentTool:
                // a room like "--json" must never reach the argv.
                validate_room_id(room)?;
                // Room-scoped: uteke room recall <room> "<query>" --limit N --json
                cmd.arg("room")
                    .arg("recall")
                    .arg(room)
                    .arg(query)
                    .arg("--limit")
                    .arg(self.limit.to_string())
                    .arg("--json");
            }
            _ => {
                cmd.arg("recall")
                    .arg(query)
                    .arg("--limit")
                    .arg(self.limit.to_string())
                    .arg("--json");
            }
        }
        let out = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let snippet: String = stderr.chars().take(500).collect();
            return Err(format!("uteke recall exited {}: {}", out.status, snippet));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let parsed: Value = serde_json::from_str(&stdout)
            .map_err(|e| format!("uteke recall output was not valid JSON: {e}"))?;
        Ok(parsed)
    }
}

/// Write-path document tool: create-or-update a markdown document in
/// uteke and (optionally) link it to a room.
#[derive(Debug, Clone)]
pub struct UtekeDocumentTool {
    /// Default room to link into when the caller does not specify one.
    /// When `None`, documents are created unlinked (host decides).
    pub default_room: Option<String>,
    /// Known secrets redacted from the markdown before it is stored (#595).
    secrets: crate::secrets::SecretSet,
    /// The uteke binary (`uteke` on PATH; a fake in tests).
    bin: String,
}

impl UtekeDocumentTool {
    pub fn new(default_room: Option<String>) -> Self {
        Self {
            default_room,
            secrets: crate::secrets::SecretSet::default(),
            bin: "uteke".into(),
        }
    }

    /// Redact these secrets from every document written (#595).
    pub fn with_secrets(mut self, secrets: &crate::secrets::SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }
}

impl Tool for UtekeDocumentTool {
    fn name(&self) -> &str {
        "uteke_document"
    }

    fn risk(&self) -> Risk {
        // Mutates the owner's memory store (doc upsert + room link).
        Risk::Write
    }

    fn summary(&self) -> String {
        "Create or update a uteke document and link it into a room.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let slug = input
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or("<missing slug>");
        let room = input
            .get("room")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.default_room.clone());
        let under = input
            .get("parent")
            .and_then(Value::as_str)
            .filter(|p| !p.trim().is_empty())
            .map(|p| format!(" under {p}"))
            .unwrap_or_default();
        match room {
            Some(r) => format!("uteke doc create {slug}{under} (linked to room {r})"),
            None => format!("uteke doc create {slug}{under} (unlinked)"),
        }
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "slug": { "type": "string", "description": "URL-friendly document identifier (kebab-case)" },
                // NO advertised `title`/`tags`: execute() passes slug +
                // markdown only (the uteke doc-create CLI derives the
                // title from the first '# ' heading). Advertising inputs
                // the tool silently drops is a spec lie (cora scan-3
                // #33) — models waste turns filling dead fields.
                "markdown": { "type": "string", "description": "Full markdown content of the document (title = first '# ' heading)" },
                "room": { "type": "string", "description": "Optional room id to link the document into" },
                "parent": { "type": "string", "description": "Optional slug of an existing document to nest this one under (a tree up to 10 deep)" }
            },
            "required": ["slug", "markdown"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let slug = input
            .get("slug")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must include \"slug\"".to_owned())?;
        if slug.trim().is_empty() {
            return Err("slug must not be empty".into());
        }
        // Slug charset: letters, digits, hyphen; must not START with a
        // hyphen — "--json" passes a charset check but would be parsed
        // as a flag by the CLI. Blocks argv flag injection.
        if slug.starts_with('-') || !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("slug must be [a-zA-Z0-9-] and not start with a hyphen".into());
        }
        // `parent` is a slug and is checked exactly like one: it reaches the
        // argv as the value of `--parent`. A blank one means none.
        let parent = input
            .get("parent")
            .and_then(Value::as_str)
            .filter(|p| !p.trim().is_empty());
        if let Some(p) = parent {
            if p.starts_with('-') || !p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err("parent must be [a-zA-Z0-9-] and not start with a hyphen".into());
            }
        }
        let markdown = input
            .get("markdown")
            .and_then(Value::as_str)
            .ok_or_else(|| "input must include \"markdown\"".to_owned())?;
        if markdown.trim().is_empty() {
            return Err("markdown must not be empty".into());
        }
        let room = input
            .get("room")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.default_room.clone())
            .filter(|r| !r.trim().is_empty());
        if let Some(r) = &room {
            validate_room_id(r)?;
        }

        // 1) Create/update the document (content via stdin: no argv
        //    length limits, no content ever visible in `ps` output).
        //    Uses run_with_timeout_stdin: drain threads on all three
        //    pipes — no deadlock on large documents — and the hard
        //    subprocess timeout every other invocation gets.
        let mut cmd = Command::new(&self.bin);
        crate::subprocess::scrub_env_for(&mut cmd, "uteke");
        crate::subprocess::point_uteke_at_data_dir(&mut cmd)?;
        cmd.arg("doc").arg("create").arg(slug);
        if let Some(p) = parent {
            // An unknown parent or a tree past 10 deep is uteke's error,
            // surfaced unchanged below: no client-side guessing.
            cmd.arg("--parent").arg(p);
        }
        cmd.arg("--file").arg("-");
        // #595: the document leaves the process (uteke cloud when
        // configured); a known secret value never does.
        let markdown = self.secrets.redact(markdown);
        let out = run_with_timeout_stdin(&mut cmd, SUBPROCESS_TIMEOUT, markdown.as_bytes())?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let snippet: String = stderr.chars().take(500).collect();
            return Err(format!(
                "uteke doc create exited {}: {}",
                out.status, snippet
            ));
        }

        // 2) Link to the room when one is resolved.
        let mut linked = false;
        if let Some(room) = &room {
            let mut link = Command::new(&self.bin);
            // ENV-1: same secret scrubbing as every other spawn point
            // (CodeCora scan 2026-09-18 — this spawn point missed it).
            crate::subprocess::scrub_env_for(&mut link, "uteke");
            crate::subprocess::point_uteke_at_data_dir(&mut link)?;
            link.arg("room")
                .arg("add-document")
                .arg(room)
                .arg(slug)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            let out = run_with_timeout(&mut link, SUBPROCESS_TIMEOUT)?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let snippet: String = stderr.chars().take(500).collect();
                return Err(format!(
                    "document created but room link '{room}' failed: {snippet}"
                ));
            }
            linked = true;
        }

        Ok(json!({
            "slug": slug,
            "parent": parent,
            "room": room,
            "linked": linked,
            "chars": markdown.chars().count(),
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/uteke_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/uteke_regression_tests.rs"]
mod regression_tests;
