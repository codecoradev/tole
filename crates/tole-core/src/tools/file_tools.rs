//! File-mutation tools (E12): `edit_file` (in [`super::edit_file`],
//! Write risk, content-hash anchored) and `delete_file` (Destructive
//! risk). Together with `write_file` (create) and `read_file` (read)
//! this completes the agent's CRUD file capability.
//!
//! ## Hash anchoring (hashline concept, oh-my-pi MIT)
//!
//! `read_file` returns a content hash alongside the content. `edit_file`
//! requires the model to quote that hash: the live file's hash must match
//! before any mutation is applied. A stale anchor (file changed since the
//! model last read it) is refused with an error that instructs a re-read
//! — the loop-guard-compatible recovery path. This kills the classic
//! edit-by-LLM failure mode: patching from stale context, silently
//! corrupting code.
//!
//! ## Editing model
//!
//! `old_text` → `new_text` exact replacement (not line ranges): content
//! anchors are the same evidence as the hash anchor, and line numbers rot
//! the moment anything above them changes. `old_text` must match exactly
//! once — 0 or 2+ matches are actionable errors, not best-effort guesses.

use crate::action_summary::{refused, ActionEffect, ActionKind, ActionSummary};
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};

pub use super::edit_file::EditFileTool;

/// Hard cap on the file size `edit_file` will touch (bytes) — matches
/// `read_file`'s cap so a readable file is always editable.
pub(super) const MAX_EDIT_BYTES: u64 = 1_048_576; // 1 MiB

/// Stable 16-hex content hash used by `read_file`/`edit_file` anchoring.
/// Hash lifetime is a single session — std hasher is fine, no new deps.
pub fn content_hash(content: &str) -> String {
    let mut h = DefaultHasher::new();
    content.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The path to check as a workspace-relative one (#1285). A relative `path`
/// is returned as given. An absolute one only when it lies under `root` (as
/// given or canonical, compared as text, so no file is touched and nothing
/// outside the workspace can be probed); what remains after the root is then
/// held to the same rules as any relative path (no `..`, symlinks resolved).
/// `None`: not inside the workspace, or the workspace root itself.
pub fn within_workspace(root: &Path, path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Some(p.to_path_buf());
    }
    let canon = root.canonicalize().ok();
    let rest = [Some(root), canon.as_deref()]
        .into_iter()
        .flatten()
        .find_map(|base| {
            p.strip_prefix(base)
                .ok()
                .filter(|r| r.components().next().is_some())
        });
    rest.map(Path::to_path_buf)
}

/// The refusal text of a jail check, shared with `read_file` and `write_file`
/// (#1285): a path that names no place inside the workspace says where the
/// workspace is and how to write the path; `..` and a target that resolves
/// outside `root` stay "escapes the jail". Both name the workspace.
pub fn refusal(tool: &str, root: &Path, rel: &str) -> String {
    let w = root.display();
    let p = Path::new(rel);
    let rooted = matches!(
        p.components().next(),
        Some(Component::RootDir | Component::Prefix(_))
    );
    if rooted && (!p.is_absolute() || within_workspace(root, rel).is_none()) {
        format!(
            "{tool}: path is not inside the workspace ({w}): {rel} (use a path relative to {w}, or an absolute path under it; --workspace <dir> widens it)"
        )
    } else {
        format!(
            "{tool}: path escapes the jail: {rel} (use a path inside the workspace {w}; --workspace <dir> widens it)"
        )
    }
}

/// Resolve `rel` inside the jail. Shared shape with `WriteFileTool` /
/// `ReadFileTool`: `rel` is relative, or absolute under `root`; no `..`, and
/// the resolved target (through symlinks) must stay inside `root`.
pub(super) fn jailed(root: &Path, rel: &str, tool: &str) -> Result<PathBuf, String> {
    let rel_path = within_workspace(root, rel).ok_or_else(|| refusal(tool, root, rel))?;
    // Component-based validation (uniform with WriteFileTool; CodeCora
    // scan #6/#12): on Windows, drive-prefixed and rooted relatives are
    // NOT `is_absolute()` yet `Path::join` lets both escape the base, and
    // a substring `..` check falsely rejects benign names containing "..".
    // Require every component to be a normal name.
    let all_normal = rel_path
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    if !all_normal {
        return Err(refusal(tool, root, rel));
    }
    let target = root.join(&rel_path);
    if !target.exists() {
        return Err(format!("{tool}: not found in jail: {rel}"));
    }
    let canon_root = root
        .canonicalize()
        .map_err(|e| format!("{tool}: cannot resolve jail root: {e}"))?;
    let canon_target = target
        .canonicalize()
        .map_err(|_| format!("{tool}: not found in jail: {rel}"))?;
    if canon_target != canon_root && !canon_target.starts_with(&canon_root) {
        return Err(refusal(tool, root, rel));
    }
    Ok(canon_target)
}

/// [`jailed`] for `read_file`, which shares the jail.
pub(super) fn resolve_in_jail(root: &Path, rel: &str, tool: &str) -> Result<PathBuf, String> {
    jailed(root, rel, tool)
}

/// What an approval summary names: the path `execute` will really touch,
/// resolved by the same [`jailed`] call and shown relative to the root (lossy
/// for a name that is not UTF-8, which is still a path `execute` accepts).
/// `Err` carries the path as sent, only when `jailed` itself refuses it.
pub(super) fn summary_target(root: &Path, input: &Value, tool: &str) -> Result<String, String> {
    let raw = input
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("<missing path>");
    let target = jailed(root, raw, tool).map_err(|_| raw.to_string())?;
    let canon_root = root.canonicalize().map_err(|_| raw.to_string())?;
    Ok(crate::action_summary::relative_lossy(&target, &canon_root)
        .unwrap_or_else(|| raw.to_string()))
}

/// Delete a file under a fixed root directory. Input:
/// `{ "path": "rel" }`. Destructive risk: deletion is irreversible, so
/// the registry only accepts it behind an interactive approver and the
/// approver prompts on every call — allowlists and --yes never apply.
#[derive(Debug, Clone)]
pub struct DeleteFileTool {
    root: PathBuf,
}

impl DeleteFileTool {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl Tool for DeleteFileTool {
    fn name(&self) -> &str {
        "delete_file"
    }

    fn risk(&self) -> Risk {
        Risk::Destructive
    }

    fn summary(&self) -> String {
        "Delete one file inside the workspace.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let path = input
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("<missing path>");
        format!("delete file {path}")
    }

    fn action_summary(&self, input: &Value) -> Option<ActionSummary> {
        let target = match summary_target(&self.root, input, "delete_file") {
            Ok(t) => t,
            Err(raw) => {
                return Some(refused(
                    "delete_file",
                    "refused or not found: the path does not resolve to an existing file inside the working folder",
                    &raw,
                ));
            }
        };
        let mut summary = ActionSummary::new(
            ActionKind::DeleteFile,
            &target,
            ActionEffect::CannotBeUndone,
            true,
        );
        // `execute` removes the LINK when the path is a symlink, not what it
        // points to: name the path as sent and say so, instead of showing the
        // canonical referent.
        let sent = input.get("path").and_then(Value::as_str);
        if let Some(sent) = sent {
            let is_link = std::fs::symlink_metadata(self.root.join(sent))
                .is_ok_and(|m| m.file_type().is_symlink());
            if is_link {
                summary = ActionSummary::new(
                    ActionKind::DeleteFile,
                    sent,
                    ActionEffect::CannotBeUndone,
                    true,
                )
                .with_preview([format!(
                    "this path is a symbolic link to {target}: only the link is removed, not the file it points to"
                )]);
            }
        }
        Some(summary)
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Workspace-relative file path (no ..; absolute only inside the workspace). Files only." }
            },
            "required": ["path"]
        }))
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let Some(path) = input.get("path").and_then(Value::as_str) else {
            return Err("delete_file: missing 'path'".into());
        };
        let target = jailed(&self.root, path, "delete_file")?;
        // The jail canonicalizes, which FOLLOWS a symlink: deleting
        // `target` would remove the referent and leave a dangling link in
        // the workspace. Detect a symlinked path via the pre-canonical
        // location and remove the LINK itself instead (CodeCora scan
        // 2026-09-18).
        let direct = self.root.join(path);
        let meta = std::fs::symlink_metadata(&direct)
            .map_err(|e| format!("delete_file: stat {}: {e}", target.display()))?;
        if meta.is_dir() {
            return Err(format!(
                "delete_file: is a directory: {path} (directories are out of scope)"
            ));
        }
        let is_symlink = meta.file_type().is_symlink();
        let victim = if is_symlink { &direct } else { &target };
        std::fs::remove_file(victim)
            .map_err(|e| format!("delete_file: {}: {e}", victim.display()))?;
        Ok(json!({ "path": path, "deleted": true, "symlink": is_symlink }))
    }
}
