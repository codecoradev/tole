//! Typed handoff between child agents (#383).
//!
//! The data channel between children is a small, validated JSON document a
//! child leaves in its own agent dir when it closes — not a free-text
//! summary the parent has to relay. Downstream children read the artifacts
//! it names BY REFERENCE (`path`, optionally pinned to a `rev`) with their
//! own file tools, so the parent is never the transport.
//!
//! Roles are a vocabulary, not a scheduler: `explore` (find out),
//! `implement` (build), `verify` (check someone else's work), `fix` (repair
//! after a failed verification). Anti-goal: there is no DAG engine, no
//! dependency resolution and no automatic spawning here — the parent model
//! still decides what to start; this module only defines the document and
//! the close gate.
//!
//! Close gate: an `implement` or `fix` child must report verification
//! evidence. [`Handoff::gate`] says whether the work may be treated as
//! closed; a missing or failed verification is never closed silently, and
//! [`Handoff::fix_prompt`] builds the prompt for the `fix` child that should
//! follow a failed one.
//!
//! Everything in a handoff is model-authored and therefore untrusted:
//! validation bounds every field, rejects path/ref shapes that escape the
//! workspace or look like command-line options, and the helpers that render
//! text for another model escape control characters.

use crate::tool::{Risk, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Schema version written and accepted.
pub const VERSION: u32 = 1;
/// Most artifacts one handoff may name.
pub const MAX_ARTIFACTS: usize = 32;
const MAX_SUMMARY: usize = 2000;
const MAX_PATH: usize = 512;
const MAX_REV: usize = 100;
const MAX_NOTE: usize = 300;
const MAX_COMMAND: usize = 1000;
const MAX_EVIDENCE: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Explore,
    Implement,
    Verify,
    Fix,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "explore" => Some(Role::Explore),
            "implement" => Some(Role::Implement),
            "verify" => Some(Role::Verify),
            "fix" => Some(Role::Fix),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Explore => "explore",
            Role::Implement => "implement",
            Role::Verify => "verify",
            Role::Fix => "fix",
        }
    }

    /// Must a child of this role report verification before it closes?
    pub fn requires_verification(self) -> bool {
        matches!(self, Role::Implement | Role::Fix)
    }
}

/// A file (or tree) another agent produced, by reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactRef {
    /// Workspace-relative path.
    pub path: String,
    /// Commit (or other stable ref) the artifact was built in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    /// One line on what it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What a child reports about its own verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyEvidence {
    pub command: String,
    pub exit_code: i32,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handoff {
    pub version: u32,
    pub role: Role,
    pub summary: String,
    #[serde(default)]
    pub artifacts: Vec<ArtifactRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<VerifyEvidence>,
}

/// Whether the work may be treated as closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    Closed,
    /// An implement/fix child reported no verification.
    Unverified,
    /// Verification ran and failed (non-zero exit).
    VerifyFailed {
        exit_code: i32,
    },
}

fn bad(msg: impl Into<String>) -> Result<(), String> {
    Err(msg.into())
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Workspace-relative, forward-slash, no `..`, no control characters.
fn check_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > MAX_PATH {
        return bad(format!("artifact path must be 1..={MAX_PATH} bytes"));
    }
    if has_control(path) || path.contains('\\') {
        return bad("artifact path has control characters or a backslash");
    }
    // A colon is a Windows drive prefix (`C:/x`, which `Path::join` treats
    // as replacing the base, escaping the workspace) or an NTFS alternate
    // data stream (`file:stream`); neither belongs in a workspace path.
    if path.contains(':') {
        return bad(format!("artifact path {path:?} must not contain ':'"));
    }
    if path.starts_with('/') || path.starts_with('~') {
        return bad(format!("artifact path {path:?} must be workspace-relative"));
    }
    if path.starts_with('-') {
        return bad(format!(
            "artifact path {path:?} must not look like an option"
        ));
    }
    if path.split('/').any(|c| c == "..") {
        return bad(format!("artifact path {path:?} must not contain '..'"));
    }
    Ok(())
}

/// A commit hash, tag or branch name: safe charset, starts alphanumeric
/// (so it can never be parsed as an option), no `..`.
fn check_rev(rev: &str) -> Result<(), String> {
    let first_ok = rev
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    let charset_ok = rev
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'));
    if rev.len() > MAX_REV || !first_ok || !charset_ok || rev.contains("..") || rev.contains("//") {
        return bad(format!(
            "artifact rev {rev:?} is not a plain commit or ref name"
        ));
    }
    Ok(())
}

fn check_text(what: &str, s: &str, max: usize, allow_empty: bool) -> Result<(), String> {
    if (!allow_empty && s.trim().is_empty()) || s.chars().count() > max {
        return bad(format!(
            "{what} must be {}..={max} characters",
            u8::from(!allow_empty)
        ));
    }
    Ok(())
}

impl ArtifactRef {
    /// Check one reference (also used for the `consumes` input of
    /// `agent_start`).
    pub fn validate(&self) -> Result<(), String> {
        check_path(&self.path)?;
        if let Some(rev) = &self.rev {
            check_rev(rev)?;
        }
        if let Some(note) = &self.note {
            check_text("artifact note", note, MAX_NOTE, true)?;
        }
        Ok(())
    }
}

impl Handoff {
    /// Check every field's bounds and shapes.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return bad(format!(
                "unsupported handoff version {} (expected {VERSION})",
                self.version
            ));
        }
        check_text("summary", &self.summary, MAX_SUMMARY, false)?;
        if self.artifacts.len() > MAX_ARTIFACTS {
            return bad(format!("at most {MAX_ARTIFACTS} artifacts"));
        }
        for a in &self.artifacts {
            a.validate()?;
        }
        if let Some(v) = &self.verify {
            check_text("verify command", &v.command, MAX_COMMAND, false)?;
            check_text("verify summary", &v.summary, MAX_EVIDENCE, true)?;
        }
        Ok(())
    }

    /// Parse and validate in one step (strict: unknown fields are errors).
    pub fn from_json(raw: &str) -> Result<Handoff, String> {
        let h: Handoff = serde_json::from_str(raw).map_err(|e| format!("invalid handoff: {e}"))?;
        h.validate()?;
        Ok(h)
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// The close gate (see the module doc).
    pub fn gate(&self) -> Gate {
        if !self.role.requires_verification() {
            return Gate::Closed;
        }
        match &self.verify {
            None => Gate::Unverified,
            Some(v) if v.exit_code != 0 => Gate::VerifyFailed {
                exit_code: v.exit_code,
            },
            Some(_) => Gate::Closed,
        }
    }

    /// Prompt for the `fix` child that should follow a failed or missing
    /// verification; `None` when the work is closed. It carries references
    /// and bounded evidence, never the parent's retelling.
    pub fn fix_prompt(&self) -> Option<String> {
        let why = match self.gate() {
            Gate::Closed => return None,
            Gate::Unverified => "it reported no verification".to_string(),
            Gate::VerifyFailed { exit_code } => {
                let cmd = self.verify.as_ref().map_or("", |v| v.command.as_str());
                format!(
                    "its verification `{}` failed (exit {exit_code})",
                    escape(cmd)
                )
            }
        };
        let evidence = self
            .verify
            .as_ref()
            .filter(|v| !v.summary.trim().is_empty())
            .map(|v| format!("\nEvidence it reported: {}", escape(&v.summary)))
            .unwrap_or_default();
        Some(format!(
            "The previous {} agent's work cannot be closed: {why}.{evidence}\n{}\n\
             Find the cause, fix it, run the verification yourself, and only then finish.",
            self.role.as_str(),
            consume_preamble(&self.artifacts)
        ))
    }
}

/// What a child of `role` is told at the top of its mission.
pub fn role_brief(role: Role) -> String {
    let job = match role {
        Role::Explore => "You are an `explore` agent: find out what is asked, change nothing.",
        Role::Implement => "You are an `implement` agent: build what is asked.",
        Role::Verify => {
            "You are a `verify` agent: check the work you are pointed at; do not change it."
        }
        Role::Fix => "You are a `fix` agent: repair what is broken, then prove it.",
    };
    let verify = if role.requires_verification() {
        " Run the verification yourself (tests, build, whatever proves the work) and \
          report its exact command, exit code and a one-line result in `verify` — \
          without passing verification your work is not closed."
    } else {
        ""
    };
    format!(
        "{job}{verify} Before you finish, call `handoff_submit` once with a short summary and \
         the files you produced or examined as `artifacts` (workspace-relative path, plus \
         the commit if there is one); the next agent reads them from there."
    )
}

/// Prompt for the `fix` child after an `implement`/`fix` child closed
/// without ever submitting a handoff.
pub fn missing_handoff_prompt(role: Role) -> String {
    format!(
        "The previous {} agent closed without submitting a handoff, so its work cannot be \
         verified or closed. Inspect what it left in the workspace, finish or repair it, run \
         the verification yourself, and only then finish.",
        role.as_str()
    )
}

/// Escape control characters so a model-authored string cannot break out of
/// a single line of text shown to another model.
fn escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            if c.is_control() {
                format!("\\u{{{:x}}}", c as u32).chars().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

/// The "inputs" block for a downstream child: the artifacts it should read
/// itself, by reference. Empty for no artifacts.
pub fn consume_preamble(artifacts: &[ArtifactRef]) -> String {
    if artifacts.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "Artifacts from earlier agents (read them yourself with your file tools; \
         do not rely on anyone's summary of them):",
    );
    for a in artifacts {
        out.push_str(&format!("\n- {}", escape(&a.path)));
        if let Some(rev) = &a.rev {
            out.push_str(&format!(" @ {}", escape(rev)));
        }
        if let Some(note) = a.note.as_deref().filter(|n| !n.trim().is_empty()) {
            out.push_str(&format!(" ({})", escape(note)));
        }
    }
    out
}

/// Child-side tool: validates and writes the handoff document to the path
/// the parent chose (`TOLE_AGENT_HANDOFF`). The role is fixed by the parent
/// at spawn time, never taken from the model. Write-tier: the parent adds
/// exactly this tool name to the child's allowlist, which is safe because it
/// can only write one validated, size-bounded file at a fixed location.
pub struct HandoffSubmitTool {
    path: PathBuf,
    role: Role,
}

impl HandoffSubmitTool {
    pub fn new(path: impl Into<PathBuf>, role: Role) -> Self {
        Self {
            path: path.into(),
            role,
        }
    }
}

impl Tool for HandoffSubmitTool {
    fn name(&self) -> &str {
        "handoff_submit"
    }
    fn risk(&self) -> Risk {
        Risk::Write
    }
    fn summary(&self) -> String {
        "Submit this agent's handoff: summary, artifact references and (for implement/fix) its verification result.".into()
    }
    fn describe(&self, _input: &Value) -> String {
        format!("submit the {} handoff", self.role.as_str())
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "summary": { "type": "string", "description": "What you did and found, briefly" },
                "artifacts": {
                    "type": "array",
                    "description": "Files you produced or examined, by reference",
                    "items": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string", "description": "Workspace-relative path" },
                            "rev": { "type": "string", "description": "Commit (or ref) it was built in" },
                            "note": { "type": "string", "description": "One line on what it is" }
                        },
                        "required": ["path"]
                    }
                },
                "verify": {
                    "type": "object",
                    "description": "Required for implement/fix: how you verified your work",
                    "properties": {
                        "command": { "type": "string" },
                        "exit_code": { "type": "integer" },
                        "summary": { "type": "string" }
                    },
                    "required": ["command", "exit_code"]
                }
            },
            "required": ["summary"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let mut doc = input;
        let obj = doc
            .as_object_mut()
            .ok_or("handoff_submit: input must be an object")?;
        // The parent decides the role and the version; the model does not.
        obj.insert("version".into(), json!(VERSION));
        obj.insert("role".into(), json!(self.role.as_str()));
        if let Some(v) = obj.get_mut("verify").and_then(Value::as_object_mut) {
            v.entry("summary").or_insert_with(|| json!(""));
        }
        let h: Handoff = serde_json::from_value(doc).map_err(|e| format!("handoff_submit: {e}"))?;
        let body = h.to_json().map_err(|e| format!("handoff_submit: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, body).map_err(|e| format!("handoff_submit: write: {e}"))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("handoff_submit: replace: {e}"))?;
        let gate = match h.gate() {
            Gate::Closed => "closed",
            Gate::Unverified => "unverified",
            Gate::VerifyFailed { .. } => "verify_failed",
        };
        Ok(json!({"submitted": true, "role": self.role.as_str(), "gate": gate}))
    }
}
