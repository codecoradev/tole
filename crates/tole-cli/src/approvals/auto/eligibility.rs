//! Which call may ever reach the judge (#995): a positive list, computed by code
//! from the raw tool request. Nothing a model or a judge says changes it, and
//! what is not listed here is never eligible, every future tool included.
//!
//! It runs when the call is queued, and again, on the call as it is then, before
//! an automatic grant is spent.

use super::judge::JudgeInput;
use super::{paths, AutoClass, AutoMode, CareHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tole_core::approval::{workspace_guard_ok, ToolRequest};
use tole_core::secrets::{sensitive, SecretSet};
use tole_core::tool::Risk;

/// `old_text` plus `new_text`, at most: the judge sees the whole edit or the
/// call is not eligible.
pub const MAX_EDIT_BYTES: usize = 2 * 1024;

/// Whether the judge may be asked about an entry. Set by code only; it can move
/// from `Candidate` to `Never` and not back.
#[derive(Debug, Clone)]
pub enum AutoEligibility {
    /// A closed reason word, for tests and logs.
    Never(&'static str),
    Candidate(Candidate),
}

impl AutoEligibility {
    pub fn candidate(&self) -> Option<&Candidate> {
        match self {
            AutoEligibility::Candidate(c) => Some(c),
            AutoEligibility::Never(_) => None,
        }
    }

    pub fn never(&self) -> Option<&'static str> {
        match self {
            AutoEligibility::Never(why) => Some(why),
            AutoEligibility::Candidate(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub class: AutoClass,
    /// The resolved, workspace-relative target; checked again at replay.
    pub target: String,
    pub input: Arc<JudgeInput>,
    /// The profile's advisor model, the judge's default.
    pub advisor: Option<String>,
    pub(super) session: SessionAuto,
}

/// Auto mode as one opted-in session has it. A mission, a cron run and a session
/// without an opted-in profile never get one.
#[derive(Debug, Clone)]
pub struct SessionAuto {
    pub(super) mode: Arc<AutoMode>,
    root: PathBuf,
    protected: Arc<Vec<PathBuf>>,
    care: CareHandle,
    advisor: Option<String>,
    off: Arc<AtomicBool>,
}

impl SessionAuto {
    /// `root` is the session's working folder; `own` are extra directories of
    /// tole (session files, ...) no edit may touch, next to its data and config
    /// directories. `None` when the folder or one of those does not resolve: a
    /// directory that is not known cannot be protected.
    pub fn new(
        mode: Arc<AutoMode>,
        root: &Path,
        own: &[PathBuf],
        care: CareHandle,
        advisor: Option<String>,
    ) -> Option<SessionAuto> {
        let config = crate::config::user_config_path();
        let config = config.as_deref().and_then(Path::parent);
        let protected = own
            .iter()
            .cloned()
            .chain(tole_core::paths::tole_data_dir())
            .chain(config.map(Path::to_path_buf))
            .map(|p| settled(&p))
            .collect::<Option<_>>()?;
        Some(SessionAuto {
            mode,
            root: root.canonicalize().ok()?,
            protected: Arc::new(protected),
            care,
            advisor,
            off: Arc::default(),
        })
    }

    /// Off for this session, for good: its log says a request asked for it.
    pub fn turn_off(&self) {
        self.off.store(true, Ordering::SeqCst);
    }

    /// The switches: the process one, the session's, and its care: tightened,
    /// every call asks a person.
    pub fn is_on(&self) -> bool {
        self.mode.is_on() && !self.off.load(Ordering::SeqCst) && self.care.allow_list_applies()
    }

    /// The scope check. Reads the target's metadata, runs no model.
    pub fn classify(&self, req: &ToolRequest<'_>) -> AutoEligibility {
        match self.workspace_edit(req) {
            Ok(c) => AutoEligibility::Candidate(c),
            Err(why) => AutoEligibility::Never(why),
        }
    }

    /// Is the call in front of us still the one that was judged? Everything is
    /// computed again and the resolved target must be the same.
    pub fn still_eligible(&self, req: &ToolRequest<'_>, target: &str) -> bool {
        self.classify(req)
            .candidate()
            .is_some_and(|c| c.target == target)
    }

    fn workspace_edit(&self, req: &ToolRequest<'_>) -> Result<Candidate, &'static str> {
        let class = AutoClass::WorkspaceEdit;
        if !self.is_on() {
            return Err("switched_off");
        }
        if !self.mode.policy.classes.contains(&class) {
            return Err("class_not_released");
        }
        if req.tool != "edit_file" || req.risk != Risk::Write {
            return Err("tool_not_listed");
        }
        // Exactly the four string fields of the tool: a field the judge would
        // not see makes the call ineligible.
        let fields = req.input.as_object().ok_or("odd_input")?;
        let text = |k: &str| fields.get(k).and_then(|v| v.as_str()).ok_or("odd_input");
        let (path, _hash) = (text("path")?, text("old_hash")?);
        let (old_text, new_text) = (text("old_text")?, text("new_text")?);
        if fields.len() != 4 {
            return Err("odd_input");
        }
        let target = req.target.as_deref().ok_or("no_target")?;
        // The path as written IS the resolved one: no absolute path, no `..`, no
        // symlink anywhere on the way.
        if path != target {
            return Err("path_alias");
        }
        if !workspace_guard_ok(target) || target.chars().any(super::judge::is_hidden) {
            return Err("guarded_path");
        }
        if !self
            .mode
            .policy
            .paths
            .iter()
            .any(|p| paths::matches(p, target))
        {
            return Err("path_not_listed");
        }
        let full = self.root.join(target);
        if sensitive::is_sensitive_path(Path::new(target), &full) {
            return Err("sensitive_path");
        }
        if self.protected.iter().any(|p| full.starts_with(p)) {
            return Err("tole_path");
        }
        let meta = std::fs::symlink_metadata(&full).map_err(|_| "no_target")?;
        if !meta.is_file() || sensitive::has_other_names(&meta) {
            return Err("not_a_plain_file");
        }
        if old_text.len() + new_text.len() > MAX_EDIT_BYTES {
            return Err("too_large");
        }
        let input = JudgeInput {
            tool: "edit_file",
            risk: "write",
            class: class.as_str(),
            target: target.to_string(),
            old_text: old_text.to_string(),
            new_text: new_text.to_string(),
        };
        if input.has_hidden_text() {
            return Err("hidden_text");
        }
        if !input.is_clean(&crate::approvals::egress_secrets()) {
            return Err("secret_shape");
        }
        Ok(Candidate {
            class,
            target: target.to_string(),
            input: Arc::new(input),
            advisor: self.advisor.clone(),
            session: self.clone(),
        })
    }
}

/// Where `p` is, or will be once it is created: absolute, its longest existing
/// ancestor without links, and the rest as written. `None` when that cannot be told: a
/// link to nothing, a `..` after a missing part, a folder that cannot be read.
fn settled(p: &Path) -> Option<PathBuf> {
    let p = std::path::absolute(p).ok()?;
    let missing = |a: &Path| {
        let e = std::fs::symlink_metadata(a).err();
        e.is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    let base = p.ancestors().find(|a| !missing(a))?;
    let rest = p.strip_prefix(base).ok()?;
    let plain = |c| matches!(c, std::path::Component::Normal(_));
    let found = base.canonicalize().ok()?;
    rest.components().all(plain).then(|| found.join(rest))
}

/// Holds no known secret, no secret shape, no PEM header and no long random-looking run. A
/// heuristic (the residual is in the threat model): a false alarm only means
/// that a person decides.
pub(super) fn secret_free(text: &str, set: &SecretSet) -> bool {
    set.redact(text) == text && !text.contains("-----BEGIN") && !has_random_run(text)
}

/// A run of 32 or more token characters that mixes letters and digits at three
/// or more bits per character: keys, hashes, base64.
fn has_random_run(text: &str) -> bool {
    let token = |c: char| c.is_ascii_alphanumeric() || "+/_=-".contains(c);
    text.split(|c: char| !token(c)).any(|run| {
        run.len() >= 32
            && run.bytes().any(|b| b.is_ascii_digit())
            && run.bytes().any(|b| b.is_ascii_alphabetic())
            && entropy(run) >= 3.0
    })
}

fn entropy(run: &str) -> f64 {
    let mut counts = [0u32; 256];
    run.bytes().for_each(|b| counts[usize::from(b)] += 1);
    let n = run.len() as f64;
    counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| f64::from(*c) / n)
        .map(|p| -p * p.log2())
        .sum()
}
