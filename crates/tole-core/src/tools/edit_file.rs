//! `edit_file` (E12): the hash-anchored exact-text edit, split out of
//! `file_tools` so both files stay under the size guard. The module doc
//! of the editing model lives with the tools' overview in `file_tools`.

use super::file_tools::{content_hash, jailed, summary_target, MAX_EDIT_BYTES};
use crate::action_summary::{diff_lines, refused, ActionEffect, ActionKind, ActionSummary};
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The `path` input resolved like [`jailed`], relative to the canonical root
/// and `/`-separated; `None` when it does not resolve inside the jail.
fn jailed_rel(root: &Path, input: &Value, tool: &str) -> Option<String> {
    let target = jailed(root, input.get("path")?.as_str()?, tool).ok()?;
    let root = root.canonicalize().ok()?;
    let rel = target.strip_prefix(&root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    let parts = parts?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Write `new` content to `target` atomically (temp + rename in the
/// target's directory), refusing symlinked targets. Atomicity matters:
/// a torn write would leave the on-disk hash inconsistent with what the
/// model believes it read.
fn atomic_write(target: &Path, new: &str) -> Result<(), String> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    // Temp name must not collide with anything the model could predict;
    // suffix with pid to keep concurrent sessions apart. A stale temp
    // from a crashed prior attempt would brick the tool (create_new
    // refuses overwrite), so an AlreadyExists temp is removed once and
    // the open retried — self-healing instead of session-bricking.
    // Legacy stale sweep: crashed attempts of the OLD pid-only naming
    // (`.tole-edit-{pid}.tmp`) are removed up front. A concurrent
    // nanos-unique temp can never match this exact name, so the sweep
    // cannot delete a live writer's file (CodeCora scan 2026-09-18).
    let _ = std::fs::remove_file(parent.join(format!(".tole-edit-{}.tmp", std::process::id())));
    // New names are unique per attempt (pid + subsec-nanos): create_new
    // can therefore never collide with a concurrent same-pid writer, and
    // the on-collision self-heal below only ever fires for a genuinely
    // stale exact match.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(".tole-edit-{}-{nanos}.tmp", std::process::id()));
    let open_fresh = |tmp: &Path| -> Result<std::fs::File, String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(tmp)
                .map_err(|e| format!("edit_file: open temp {}: {e}", tmp.display()))
        }
        #[cfg(not(unix))]
        {
            let is_symlink = tmp
                .symlink_metadata()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if is_symlink {
                return Err(format!("edit_file: refusing symlink {}", tmp.display()));
            }
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(tmp)
                .map_err(|e| format!("edit_file: open temp {}: {e}", tmp.display()))
        }
    };
    let mut file = match open_fresh(&tmp) {
        Ok(f) => f,
        Err(e) => {
            // Self-heal: clear a stale temp from a crashed attempt, then
            // retry exactly once. Any second failure is a real error.
            let _ = std::fs::remove_file(&tmp);
            open_fresh(&tmp).map_err(|_| e)?
        }
    };
    if let Err(e) = file.write_all(new.as_bytes()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("edit_file: write temp {}: {e}", tmp.display()));
    }
    drop(file);
    // Preserve the TARGET's permissions across the atomic rename (cora
    // scan-3 #60): the temp file was created with default permissions,
    // so a rename-over would silently drop exec bits and restrictive
    // modes (e.g. 0600 secrets) from the resulting inode.
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(target) {
        let perms = meta.permissions();
        if let Err(e) = std::fs::set_permissions(&tmp, perms) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!(
                "edit_file: preserve permissions on {}: {e}",
                tmp.display()
            ));
        }
    }
    if let Err(e) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "edit_file: rename into place {}: {e}",
            target.display()
        ));
    }
    Ok(())
}

/// Edit a file under a fixed root directory. Input:
/// `{ "path": "rel", "old_hash": "<16-hex from read_file>", "old_text": "...", "new_text": "..." }`.
#[derive(Debug, Clone)]
pub struct EditFileTool {
    root: PathBuf,
    /// The session's authored-path ledger (#1491): a successful edit
    /// records the file, so RC-1 lets the session clean it up again.
    authored: Option<crate::authored::AuthoredLedger>,
}

impl EditFileTool {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            authored: None,
        }
    }

    /// Give the session's authored-path ledger (#1491).
    pub fn with_authored(mut self, ledger: Option<crate::authored::AuthoredLedger>) -> Self {
        self.authored = ledger;
        self
    }
}

impl Tool for EditFileTool {
    fn name(&self) -> &str {
        "edit_file"
    }

    fn risk(&self) -> Risk {
        Risk::Write
    }

    fn summary(&self) -> String {
        "Edit a workspace file by replacing an exact text snippet with new text.".into()
    }

    fn describe(&self, input: &Value) -> String {
        let path = input
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("<missing path>");
        // The approver approves THIS string: show the actual change, not
        // just the file name (CodeCora scan 2026-09-18). Bounded previews
        // keep the approval line readable.
        fn preview(v: Option<&Value>, max: usize) -> String {
            let t = v
                .and_then(Value::as_str)
                .unwrap_or("<missing>")
                .replace('\n', "\\n");
            let mut out: String = t.chars().take(max).collect();
            if t.chars().count() > max {
                out.push('…');
            }
            out
        }
        format!(
            "edit file {path}: {:?} -> {:?}",
            preview(input.get("old_text"), 80),
            preview(input.get("new_text"), 80)
        )
    }

    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Workspace-relative file path (no ..; absolute only inside the workspace)" },
                "old_hash": { "type": "string", "description": "Content hash (16-hex) returned by read_file when you read this file. Refused if the file changed since." },
                "old_text": { "type": "string", "description": "Exact text to replace. Must match exactly once in the file." },
                "new_text": { "type": "string", "description": "Replacement text. Empty string deletes the matched text." }
            },
            "required": ["path", "old_hash", "old_text", "new_text"]
        }))
    }

    /// The resolved target relative to the canonical root (#437): the
    /// same [`jailed`] resolution `execute` uses, symlinks followed.
    fn approval_target(&self, input: &Value) -> Option<String> {
        jailed_rel(&self.root, input, "edit_file")
    }

    fn action_summary(&self, input: &Value) -> Option<ActionSummary> {
        let target = match summary_target(&self.root, input, "edit_file") {
            Ok(t) => t,
            Err(raw) => {
                return Some(refused(
                    "edit_file",
                    "refused or not found: the path does not resolve to an existing file inside the working folder",
                    &raw,
                ));
            }
        };
        let text = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
        Some(
            ActionSummary::new(
                ActionKind::ReplaceFile,
                target,
                ActionEffect::ReplacesNoBackup,
                true,
            )
            .with_preview(diff_lines(text("old_text"), text("new_text"))),
        )
    }

    fn execute(&self, input: Value) -> Result<Value, String> {
        let Some(path) = input.get("path").and_then(Value::as_str) else {
            return Err("edit_file: missing 'path'".into());
        };
        let Some(old_hash) = input.get("old_hash").and_then(Value::as_str) else {
            return Err("edit_file: missing 'old_hash' (read the file first)".into());
        };
        let Some(old_text) = input.get("old_text").and_then(Value::as_str) else {
            return Err("edit_file: missing 'old_text'".into());
        };
        let Some(new_text) = input.get("new_text").and_then(Value::as_str) else {
            return Err("edit_file: missing 'new_text'".into());
        };
        let target = jailed(&self.root, path, "edit_file")?;
        let meta = std::fs::metadata(&target)
            .map_err(|e| format!("edit_file: stat {}: {e}", target.display()))?;
        if meta.is_dir() {
            return Err(format!("edit_file: is a directory: {path}"));
        }
        if meta.len() > MAX_EDIT_BYTES {
            return Err(format!(
                "edit_file: {} is {} bytes (max {})",
                path,
                meta.len(),
                MAX_EDIT_BYTES
            ));
        }
        let original = std::fs::read_to_string(&target)
            .map_err(|e| format!("edit_file: read {}: {e}", target.display()))?;
        // Hash anchor: refuse stale context BEFORE looking at old_text.
        let live_hash = content_hash(&original);
        if live_hash != old_hash {
            return Err(format!(
                "edit_file: stale anchor for {path}: content hash is now {live_hash}, you quoted {old_hash}. \
                 The file changed since you read it. Re-read the file with read_file, quote its fresh hash, and retry."
            ));
        }
        // Exact-match count: 0 or 2+ are actionable errors.
        let matches = original.matches(old_text).count();
        match matches {
            0 => Err(format!(
                "edit_file: old_text not found in {path}. It may have moved or changed — re-read the file and retry with the exact current text."
            )),
            1 => {
                let updated = original.replacen(old_text, new_text, 1);
                atomic_write(&target, &updated)?;
                if let Some(ledger) = crate::authored::effective(&self.authored) {
                    // Recorded even for a file the session only edited
                    // (not created). That is safe BY CONSUMER CONTRACT: the
                    // ledger's only destructive-tier consumer is the #1491
                    // rm exception in subprocess, which resolves targets
                    // exclusively through the harness-set $TOLE_SCRATCH
                    // spelling — a pre-existing workspace file can never
                    // be spelled that way, so its entry grants nothing.
                    // Keep this contract if the ledger gains consumers.
                    ledger.record(&target);
                }
                Ok(json!({
                    "path": path,
                    "new_hash": content_hash(&updated),
                    "bytes": updated.len()
                }))
            }
            n => Err(format!(
                "edit_file: old_text matches {n} times in {path}. Make it unique (include surrounding lines) and retry."
            )),
        }
    }
}
