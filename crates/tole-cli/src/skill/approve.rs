//! Owner approval of skill content (#591): the `TOLE_SKILL_APPROVAL`
//! setting and `tole skills approve|revoke|list`.
//!
//! - `required` (the default, owner decision 2026-11-11): a session loads a
//!   skill only when its package (SKILL.md plus every other file of its
//!   directory) hashes to the owner's approval in
//!   `$CODECORA_HOME/tole/skill-approvals.json`. Any other skill is listed
//!   by name as unavailable and `load_skill` refuses it. A malformed
//!   approvals file fails startup.
//! - `TOLE_SKILL_APPROVAL=off`: every skill on disk loads (the pre-default
//!   behavior). Only the environment can opt out: there is no config key,
//!   and the config schema refuses unknown keys, so a project config can
//!   never loosen the gate.
//!
//! Skills the owner names directly (`--skill <file>`, a profile's `skills`)
//! are not gated: naming the file is the approval.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use tole_core::skill_approval::{format_time, read_package, Approvals, Gate, Source};

pub const APPROVAL_ENV: &str = "TOLE_SKILL_APPROVAL";

/// The session's gate from `TOLE_SKILL_APPROVAL`, reading the approvals at
/// `path` (`None` = the CodeCora home is unresolvable: nothing is
/// approved). Returns the gate and the startup notes.
pub fn gate_from(
    env: &dyn Fn(&str) -> Option<String>,
    path: Option<&Path>,
) -> Result<(Gate, Vec<String>), String> {
    let mode = env(APPROVAL_ENV).map(|v| v.trim().to_string());
    match mode.as_deref() {
        Some("off") => Ok((Gate::Open, Vec::new())),
        None | Some("") | Some("required") => match path {
            Some(p) => {
                let (approvals, notes) = load_checked(p)?;
                Ok((Gate::Approved(Arc::new(approvals)), notes))
            }
            None => Ok((
                Gate::Approved(Arc::new(Approvals::default())),
                vec![format!(
                    "skill approval is required but the CodeCora home is unresolvable: \
                     no skill can be approved (set CODECORA_HOME or HOME, or \
                     {APPROVAL_ENV}=off)"
                )],
            )),
        },
        Some(v) => Err(format!("{APPROVAL_ENV}={v:?}: expected off or required")),
    }
}

/// What [`load_verified`] found.
#[derive(Debug)]
pub struct Loaded {
    /// The approvals that may load (empty after a ledger fault).
    pub approvals: Approvals,
    /// Startup notes, one line each.
    pub notes: Vec<String>,
    /// The ledger fails its checkpoint (#879): why, with the remedy. Every
    /// approval is ignored and no owner command may write until the owner
    /// accepts the ledger (`tole skills recheckpoint`).
    pub ledger_fault: Option<String>,
}

/// The approvals at `path` minus every approval the append-only skill
/// ledger next to it does not allow (a revoke recorded after it, or another
/// hash): a hand-edited approvals file cannot approve what the ledger shows
/// the owner revoked or never approved at that hash (#600). One note per
/// dropped approval. An unreadable ledger is an error, never "no history".
/// A ledger that fails the checkpoint in the approvals file (#879: deleted,
/// truncated or rewritten) makes every approval blocked, with one error
/// note naming what is wrong and the remedy.
pub fn load_verified(path: &Path) -> Result<Loaded, String> {
    use tole_core::skill_approval as sa;
    let (mut approvals, checkpoint) = Approvals::load_with_checkpoint(path)?;
    // One read of the ledger: the same bytes are verified and parsed.
    let raw = sa::read_ledger_bytes(path)?;
    let one_line = |s: &str| tole_core::plugin_lock::terminal_safe(s).replace(['\n', '\t'], " ");
    if let Some(why) = checkpoint.as_ref().and_then(|c| c.verify(&raw).err()) {
        let msg = sa::fault_message(path, &why);
        return Ok(Loaded {
            approvals: Approvals::default(),
            notes: vec![one_line(&format!("ERROR: {msg}"))],
            ledger_fault: Some(msg),
        });
    }
    let ledger = String::from_utf8_lossy(&raw);
    let check = sa::check_against_ledger(&approvals, &ledger);
    let mut notes = Vec::new();
    for (name, why) in &check.blocked {
        approvals.skills.remove(name);
        notes.push(one_line(&format!(
            "skill {name:?}: approval ignored, {why}; review it and run `tole skills approve {name}`"
        )));
    }
    // Still loaded: approved before the ledger existed, or the ledger was
    // deleted (which forgets every revoke). Said once, not per skill.
    if !check.unrecorded.is_empty() {
        notes.push(one_line(&format!(
            "{} approved skill(s) are not in the skill ledger ({}): they still load; \
             `tole skills adopt --all` records them (or `tole skills approve <name>` one)",
            check.unrecorded.len(),
            check.unrecorded.join(", ")
        )));
    }
    // Only worth saying when there is a ledger whose deletion would go
    // unnoticed.
    if checkpoint.is_none() && !raw.is_empty() && !approvals.skills.is_empty() {
        notes.push(
            "the skill approvals carry no ledger checkpoint (written before #879): deleting the \
             ledger would go unnoticed; the next `tole skills approve|revoke|adopt` adds one"
                .into(),
        );
    }
    Ok(Loaded {
        approvals,
        notes,
        ledger_fault: None,
    })
}

/// [`load_verified`] as `(approvals, notes)`; after a ledger fault the
/// approvals are empty and the error is the one note.
pub fn load_checked(path: &Path) -> Result<(Approvals, Vec<String>), String> {
    load_verified(path).map(|l| (l.approvals, l.notes))
}

/// Appends one line to the skill ledger next to `approvals_path`. The
/// ledger is written BEFORE the approvals file, so a crash in between leaves
/// a skill unapproved, never approved without a record.
///
/// A ledger whose last line was cut short (a crash in the middle of a write)
/// does not end in a newline: a newline is written first, so the torn
/// fragment stays one unparseable line and the new line is its own.
pub(crate) fn record(approvals_path: &Path, line: &str) -> Result<(), String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    use tole_core::ledger::LedgerStore as _;
    let dir = approvals_path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(tole_core::skill_approval::LEDGER_FILE);
    let torn = std::fs::File::open(&path).is_ok_and(|mut f| {
        let mut last = [0u8; 1];
        f.seek(SeekFrom::End(-1)).is_ok() && f.read_exact(&mut last).is_ok() && last[0] != b'\n'
    });
    let mut text = String::new();
    if torn {
        text.push('\n');
    }
    text.push_str(line);
    crate::ledger_file::FileStore::new(path)
        .append(text.as_bytes())
        .map_err(|e| format!("skill ledger: {e}"))
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How many discovered skills `gate` refuses as not approved.
pub fn unapproved_count(workspace: Option<&Path>, gate: &Gate) -> usize {
    if *gate == Gate::Open {
        return 0;
    }
    tole_core::skills::skill_names(workspace)
        .iter()
        .filter(|n| {
            matches!(
                gate.load(workspace, n),
                Err(tole_core::skills::LoadError::NotApproved { .. })
            )
        })
        .count()
}

/// The fix an owner runs for unapproved skills.
pub const APPROVE_HINT: &str = "tole skills list; tole skills approve <name> --hash <h>";

/// The one startup note for unapproved skills (`None` when there are
/// none). It never names a description.
pub fn startup_note(workspace: Option<&Path>, gate: &Gate) -> Option<String> {
    match unapproved_count(workspace, gate) {
        0 => None,
        n => Some(format!(
            "{n} skill(s) unavailable until approved ({APPROVE_HINT})"
        )),
    }
}

/// `tole doctor` lines for skill approval.
pub fn doctor_lines(
    env: &dyn Fn(&str) -> Option<String>,
    path: Option<&Path>,
    workspace: Option<&Path>,
) -> Vec<String> {
    let (gate, notes) = match gate_from(env, path) {
        Ok(x) => x,
        Err(e) => return vec![format!("  ! skills: {e}")],
    };
    // A ledger that fails its checkpoint (#879) refuses every approval.
    if let Some(n) = notes.iter().find(|n| n.starts_with("ERROR: ")) {
        return vec![format!("  ! skills: {n}")];
    }
    if gate == Gate::Open {
        return vec![format!(
            "  skills: approval off ({APPROVAL_ENV}=off): every discovered skill loads"
        )];
    }
    if path.is_none() {
        return vec![format!(
            "  ! skills: approval is required but the CodeCora home is unresolvable, so no \
             skill can ever be approved (set CODECORA_HOME or HOME, or {APPROVAL_ENV}=off)"
        )];
    }
    let total = tole_core::skills::skill_names(workspace).len();
    match unapproved_count(workspace, &gate) {
        0 => vec![format!(
            "  skills: approval required, all {total} discovered skill(s) approved"
        )],
        n => vec![format!(
            "  ! skills: {n} skill(s) unavailable until approved ({APPROVE_HINT})"
        )],
    }
}

/// [`gate_from`] with the process environment and the default approvals
/// path.
pub fn gate_from_env() -> Result<(Gate, Vec<String>), String> {
    gate_from(
        &crate::config_apply::real_env,
        Approvals::default_path().as_deref(),
    )
}

/// `tole skills <action>`: the owner's approvals of skill content, and in
/// shell-tools builds the uteke skill index (#590).
#[derive(Debug, clap::Subcommand)]
pub enum SkillsAction {
    #[cfg(feature = "shell-tools")]
    #[command(flatten)]
    Index(crate::skill_recall::IndexAction),
    /// Approve a skill as it is on disk now: shows every file in its
    /// directory with its size and the package hash, then asks. Without a
    /// terminal (a script), --hash is required. Any later change to any
    /// file needs a new approval.
    Approve {
        name: String,
        /// Approve only if the content hash is still this one (the hash
        /// `tole skills list` showed when you reviewed it).
        #[arg(long)]
        hash: Option<String>,
        /// Discovery root (default: the current directory).
        #[arg(long)]
        workspace: Option<String>,
        /// Where a third-party skill was pulled from. Recorded as data in
        /// the approval and the ledger; never fetched or verified.
        #[arg(long)]
        source_url: Option<String>,
        /// The skill's id in the registry that listed it (data only).
        #[arg(long)]
        registry_id: Option<String>,
        /// The commit the skill was pinned at, 40 or 64 lowercase hex
        /// digits (data only: the approved hash is what is enforced).
        #[arg(long)]
        pinned_sha: Option<String>,
    },
    #[cfg(feature = "shell-tools")]
    /// Approve a third-party skill the owner already placed in a skills
    /// directory, after checking its bytes against the pinned package hash
    /// and the hash the uteke library recorded for the registry id (#878).
    /// Fetches nothing: see `docs/skills-registry-design.md`. Owner only,
    /// at a terminal. The pin must come from a source you trust apart from
    /// the directory: uteke records its hash from that same directory.
    Fetch(crate::skill::fetch::FetchArgs),
    /// Skill drafts the agent proposed with `skill_propose` (#592): list,
    /// show, reject, record a reviewer's verdict. A draft never loads.
    Drafts {
        #[command(subcommand)]
        action: Option<crate::skill_drafts_cli::DraftsAction>,
    },
    /// Remove a skill's approval; it stays on disk.
    Revoke { name: String },
    /// Record in the skill ledger the approvals it does not name (made
    /// before the ledger existed, or while it was missing), as they are
    /// stored, and refresh the ledger checkpoint. Shows what it adopts;
    /// skills the ledger already records are left alone. Owner only.
    Adopt {
        /// Skills to adopt (default: none; use --all for every unrecorded one).
        #[arg(required_unless_present = "all")]
        names: Vec<String>,
        /// Adopt every approval the ledger does not name.
        #[arg(long, conflicts_with = "names")]
        all: bool,
    },
    /// After the skill ledger failed its checkpoint (deleted, truncated or
    /// rewritten): show the ledger as it is and, once you confirm, record it
    /// as the new checkpoint. It brings back no revoke the old ledger held:
    /// review `tole skills list` after. Owner only.
    Recheckpoint {
        /// Confirm without a prompt: the `sha256:` digest shown for the
        /// ledger you inspected (refused if the ledger is different now).
        #[arg(long)]
        sha256: Option<String>,
    },
    /// Every discovered skill with its approval status, content hash and
    /// approval time.
    List {
        /// Discovery root (default: the current directory).
        #[arg(long)]
        workspace: Option<String>,
    },
}

/// The status of one skill against the approvals, for `list`.
pub fn status_line(ws: Option<&Path>, name: &str, approvals: &Approvals) -> String {
    let pkg = match read_package(ws, name) {
        Ok(p) => p,
        Err(e) => return format!("{name}  unreadable  {e}"),
    };
    let from = approvals
        .skills
        .get(name)
        .map(|a| source_text(a.source.as_ref()))
        .unwrap_or_default();
    match approvals.skills.get(name) {
        Some(a) if a.hash == pkg.hash => format!(
            "{name}  approved  {}  {}{from}",
            pkg.hash,
            format_time(a.approved_at)
        ),
        Some(a) => format!(
            "{name}  changed since approval  {}  (approved {} at {})",
            pkg.hash,
            a.hash,
            format_time(a.approved_at)
        ),
        None => format!("{name}  not approved  {}", pkg.hash),
    }
}

/// `  source <url> registry <id> pinned <sha>` of a recorded source (empty
/// when none), terminal-safe: it is text from a file.
pub fn source_text(s: Option<&Source>) -> String {
    let Some(s) = s.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let mut out = String::new();
    for (label, v) in [
        ("source", &s.url),
        ("registry", &s.registry_id),
        ("pinned", &s.sha),
    ] {
        if let Some(v) = v {
            out.push_str(&format!("  {label} {v}"));
        }
    }
    tole_core::plugin_lock::terminal_safe(&out).replace(['\n', '\t'], " ")
}

/// One audit row (`tole plugin audit`) per discovered skill: status, the
/// package hash on disk against the approved one, the stated source and the
/// last ledger lines. Read-only; unreadable approvals or ledger are an error.
pub fn audit_rows(ws: Option<&Path>) -> Result<Vec<serde_json::Value>, String> {
    let path = Approvals::default_path()
        .ok_or("the CodeCora home is unresolvable (set CODECORA_HOME or HOME)")?;
    audit_rows_at(ws, &path)
}

fn audit_rows_at(ws: Option<&Path>, path: &Path) -> Result<Vec<serde_json::Value>, String> {
    use tole_core::skill_approval as sa;
    // A ledger that fails its checkpoint is an error, not a report built on
    // a ledger that lost history.
    sa::verify_checkpoint_at(path)?;
    let approvals = Approvals::load(path)?;
    let ledger = sa::read_ledger(path)?;
    let check = sa::check_against_ledger(&approvals, &ledger);
    let unrecorded = check.unrecorded;
    let blocked: std::collections::BTreeMap<String, String> = check.blocked.into_iter().collect();
    let mut rows = Vec::new();
    for name in tole_core::skills::skill_names(ws) {
        let pkg = read_package(ws, &name);
        let approved = approvals.skills.get(&name);
        // `state` is the closed word a client switches on; `status` is the
        // sentence the terminal prints.
        let (state, status) = match (&pkg, approved) {
            (Err(e), _) => ("unreadable", format!("unreadable: {e}")),
            (Ok(_), Some(_)) if blocked.contains_key(&name) => (
                "refused",
                format!("refused: approval ignored, {}", blocked[&name]),
            ),
            (Ok(p), Some(a)) if a.hash == p.hash && unrecorded.contains(&name) => (
                "approved",
                "approved, unrecorded in the ledger (loads; approve again to record it)"
                    .to_string(),
            ),
            (Ok(p), Some(a)) if a.hash == p.hash => ("approved", "approved".to_string()),
            (Ok(_), Some(_)) => (
                "changed",
                "changed since approval: refused until approved again".to_string(),
            ),
            (Ok(_), None) => ("not_approved", "not approved: refused".to_string()),
        };
        rows.push(serde_json::json!({
            "name": name,
            "state": state,
            "status": status,
            "hash": pkg.as_ref().ok().map(|p| p.hash.clone()),
            "approved_hash": approved.map(|a| a.hash.clone()),
            "approved_at": approved.map(|a| format_time(a.approved_at)),
            "source": approved.and_then(|a| a.source.clone()),
            "source_text": source_text(approved.and_then(|a| a.source.as_ref())),
            "history": sa::ledger_history(&ledger, &name, 3)
                .into_iter()
                .map(|(at, event, hash)| serde_json::json!({
                    "at": format_time(at), "event": event, "hash": hash,
                }))
                .collect::<Vec<_>>(),
        }));
    }
    Ok(rows)
}

/// Whether the owner consents to approving a package with hash `hash`:
/// `--hash` must match it; without `--hash` an interactive owner is asked
/// (`ask` returns their answer) and a non-interactive run is refused.
pub fn consent(
    hash: &str,
    expect: Option<&str>,
    interactive: bool,
    ask: impl FnOnce() -> Option<String>,
) -> Result<(), String> {
    match expect.map(str::trim) {
        Some(want) if want == hash => Ok(()),
        Some(want) => Err(format!(
            "the package is now {hash}, not the reviewed {want}: review it again"
        )),
        None if !interactive => Err(format!(
            "stdin is not a terminal, so nobody can confirm: pass --hash {hash} \
             (the hash `tole skills list` shows) after reviewing the files above"
        )),
        None => match ask().as_deref().map(str::trim) {
            Some("y" | "Y" | "yes" | "YES" | "Yes") => Ok(()),
            _ => Err("not approved".into()),
        },
    }
}

/// Print the package the owner is about to approve: directory, each file
/// with its size, and the hash.
fn show_package(pkg: &tole_core::skill_approval::SkillPackage) {
    for l in package_listing(pkg) {
        println!("{l}");
    }
}

/// A line of text from a file or directory name, safe to print to the owner's
/// terminal: no escape, carriage return, newline or other control character
/// survives, so a name cannot overwrite, hide or forge a line of the listing.
pub(crate) fn safe_text(s: &str) -> String {
    tole_core::plugin_lock::terminal_safe(s)
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// The lines shown before an approval: directory, each file with its size,
/// the hash. Names are file-system text (a model can write them), so they go
/// through [`safe_text`].
pub(crate) fn package_listing(pkg: &tole_core::skill_approval::SkillPackage) -> Vec<String> {
    let mut out = vec![format!(
        "skill {} in {}",
        safe_text(&pkg.name),
        safe_text(&pkg.dir.display().to_string())
    )];
    for (f, bytes) in &pkg.files {
        out.push(format!("  {} ({} bytes)", safe_text(f), bytes.len()));
    }
    out.push(format!("hash {}", pkg.hash));
    out
}

/// Approve `name` in `approvals` (not saved). Refuses when `expect` is
/// given and is not the hash on disk.
pub fn approve(
    ws: Option<&Path>,
    name: &str,
    expect: Option<&str>,
    approvals: &mut Approvals,
    now: u64,
) -> Result<tole_core::skill_approval::SkillPackage, String> {
    approve_from(ws, name, expect, approvals, now, None)
}

/// [`approve`] recording the stated source of a third-party skill (checked,
/// stored as data, never fetched).
pub fn approve_from(
    ws: Option<&Path>,
    name: &str,
    expect: Option<&str>,
    approvals: &mut Approvals,
    now: u64,
    source: Option<Source>,
) -> Result<tole_core::skill_approval::SkillPackage, String> {
    if let Some(s) = &source {
        s.validate()?;
    }
    let pkg = read_package(ws, name)?;
    if let Some(want) = expect.map(str::trim) {
        if want != pkg.hash {
            return Err(format!(
                "skill {name:?} is now {}, not the reviewed {want}: review it again",
                pkg.hash
            ));
        }
    }
    tole_core::skills::parse_skill(
        std::str::from_utf8(pkg.skill_md()).map_err(|_| "SKILL.md is not UTF-8".to_string())?,
        name,
    )?;
    approvals.approve_from(&pkg, now, source);
    Ok(pkg)
}

/// Approve `name` as it is on disk now (it must still hash to `expect`),
/// write the ledger line, then save the approvals with a fresh checkpoint.
/// The ledger first: a crash between the two leaves the skill unapproved,
/// never approved without a record. Shared by `approve` and `fetch` so both
/// write the same ledger line shape (#591, #878).
pub(crate) fn approve_and_record(
    path: &Path,
    approvals: &mut Approvals,
    ws: Option<&Path>,
    name: &str,
    expect: &str,
    source: Option<Source>,
    now: u64,
) -> Result<tole_core::skill_approval::SkillPackage, String> {
    let pkg = approve_from(ws, name, Some(expect), approvals, now, source)?;
    let src = approvals.skills.get(name).and_then(|a| a.source.as_ref());
    record(
        path,
        &tole_core::skill_approval::ledger_line("approve", name, &pkg.hash, src, now),
    )?;
    approvals.save_checkpointed(path)?;
    Ok(pkg)
}

/// `tole skills adopt` (#879): appends an `approve` line (hash and source as
/// stored, noted as adopted) for each approval the ledger does not name that
/// the owner selected, then refreshes the checkpoint. Skills the ledger
/// already records are not touched. Returns the lines to print.
pub fn adopt(
    path: &Path,
    approvals: &Approvals,
    names: &[String],
    all: bool,
    now: u64,
) -> Result<Vec<String>, String> {
    use tole_core::skill_approval as sa;
    let ledger = sa::read_ledger(path)?;
    let unrecorded = sa::check_against_ledger(approvals, &ledger).unrecorded;
    let mut out = Vec::new();
    let chosen: Vec<&String> = if all {
        unrecorded.iter().collect()
    } else {
        if let Some(n) = names.iter().find(|n| !approvals.skills.contains_key(*n)) {
            return Err(format!("skill {n:?} has no approval to adopt"));
        }
        let mut c = Vec::new();
        for n in names {
            if !unrecorded.contains(n) {
                out.push(format!("{n}: already recorded in the ledger, left alone"));
            } else if !c.contains(&n) {
                c.push(n);
            }
        }
        c
    };
    let mut text = String::new();
    for name in &chosen {
        let a = &approvals.skills[*name];
        out.push(format!(
            "adopt {name}  {}  approved {}{}",
            a.hash,
            format_time(a.approved_at),
            source_text(a.source.as_ref())
        ));
        text.push_str(&sa::adopted_ledger_line(
            name,
            &a.hash,
            a.source.as_ref(),
            now,
        ));
    }
    let mut out: Vec<String> = out
        .into_iter()
        .map(|l| tole_core::plugin_lock::terminal_safe(&l).replace(['\n', '\t'], " "))
        .collect();
    // The ledger first, then the approvals file with the new checkpoint.
    if !text.is_empty() {
        record(path, &text)?;
    }
    if !chosen.is_empty() || !approvals.skills.is_empty() {
        approvals.save_checkpointed(path)?;
        out.push(format!(
            "adopted {} skill(s); ledger checkpoint refreshed",
            chosen.len()
        ));
    } else {
        out.push("nothing to adopt".into());
    }
    Ok(out)
}

/// What `tole skills recheckpoint` shows before it asks: the ledger as it
/// is (path, size, digest), whether the old checkpoint holds, and what the
/// ledger says about each approval. Returns the digest to confirm.
fn review_ledger(
    path: &Path,
) -> Result<(tole_core::skill_approval::LedgerCheckpoint, Vec<String>), String> {
    use tole_core::skill_approval as sa;
    if !path.exists() {
        return Err(format!(
            "{}: no skill approvals recorded, nothing to checkpoint",
            path.display()
        ));
    }
    let (approvals, old) = Approvals::load_with_checkpoint(path)?;
    let raw = sa::read_ledger_bytes(path)?;
    let cp = sa::LedgerCheckpoint::of(&raw);
    let text = String::from_utf8_lossy(&raw);
    let check = sa::check_against_ledger(&approvals, &text);
    let mut lines = vec![
        format!(
            "skill ledger {}: {} bytes, {} line(s), {}",
            sa::ledger_path(path).display(),
            cp.bytes,
            text.lines().count(),
            cp.sha256
        ),
        match old.as_ref().map(|o| o.verify(&raw)) {
            None => "checkpoint: none recorded yet".to_string(),
            Some(Ok(())) => "checkpoint: holds (nothing to accept)".to_string(),
            Some(Err(why)) => format!("checkpoint: FAILS, the ledger {why}"),
        },
        format!(
            "{} approval(s); the ledger blocks {}, does not name {}",
            approvals.skills.len(),
            check.blocked.len(),
            check.unrecorded.len()
        ),
    ];
    lines.extend(
        check
            .blocked
            .iter()
            .map(|(n, why)| format!("  blocked {n}: {why}")),
    );
    lines.extend(check.unrecorded.iter().map(|n| format!("  unrecorded {n}")));
    let lines = lines
        .into_iter()
        .map(|l| tole_core::plugin_lock::terminal_safe(&l).replace(['\n', '\t'], " "))
        .collect();
    Ok((cp, lines))
}

pub fn cli(action: SkillsAction) -> anyhow::Result<()> {
    use anyhow::Context as _;
    // `write`: the caller is about to change the approvals, so a ledger that
    // fails its checkpoint (#879) is an error, never a quiet re-record.
    let store = |write: bool| -> anyhow::Result<(PathBuf, Approvals)> {
        let path = Approvals::default_path()
            .context("the CodeCora home is unresolvable (set CODECORA_HOME or HOME)")?;
        let loaded = load_verified(&path).map_err(anyhow::Error::msg)?;
        if let (true, Some(fault)) = (write, &loaded.ledger_fault) {
            anyhow::bail!("{fault}");
        }
        for n in loaded.notes {
            eprintln!("tole: {n}");
        }
        Ok((path, loaded.approvals))
    };
    let root = |ws: Option<String>| -> anyhow::Result<PathBuf> {
        match ws {
            Some(p) => Ok(PathBuf::from(p)),
            None => std::env::current_dir().context("reading the current directory"),
        }
    };
    match action {
        #[cfg(feature = "shell-tools")]
        SkillsAction::Index(a) => return crate::skill_recall::cli(a),
        SkillsAction::Approve {
            name,
            hash,
            workspace,
            source_url,
            registry_id,
            pinned_sha,
        } => {
            use std::io::{BufRead as _, IsTerminal as _, Write as _};
            crate::owner_only::refuse_under_session("tole skills approve")
                .map_err(anyhow::Error::msg)?;
            let ws = root(workspace)?;
            let (path, mut approvals) = store(true)?;
            // Show what would be approved first, then ask (or require the
            // reviewed --hash when nobody is at a terminal).
            let shown = read_package(Some(&ws), &name).map_err(anyhow::Error::msg)?;
            show_package(&shown);
            let interactive = std::io::stdin().is_terminal();
            consent(&shown.hash, hash.as_deref(), interactive, || {
                print!("approve these exact bytes? [y/N] ");
                let _ = std::io::stdout().flush();
                let mut line = String::new();
                std::io::stdin().lock().read_line(&mut line).ok()?;
                Some(line)
            })
            .map_err(anyhow::Error::msg)?;
            let now = now();
            let source = Source {
                url: source_url,
                registry_id,
                sha: pinned_sha,
            };
            // Approve exactly what was shown: the package read again must
            // still hash to it.
            let pkg = approve_and_record(
                &path,
                &mut approvals,
                Some(&ws),
                &name,
                &shown.hash,
                Some(source),
                now,
            )
            .map_err(anyhow::Error::msg)?;
            println!("approved {name} ({})", pkg.hash);
        }
        #[cfg(feature = "shell-tools")]
        SkillsAction::Fetch(a) => return crate::skill::fetch::cli(a),
        SkillsAction::Drafts { action } => {
            let store = tole_core::skill_draft::DraftStore::default_store()
                .context("the CodeCora home is unresolvable (set CODECORA_HOME or HOME)")?;
            return crate::skill_drafts_cli::run(action, &store);
        }
        SkillsAction::Revoke { name } => {
            crate::owner_only::refuse_under_session("tole skills revoke")
                .map_err(anyhow::Error::msg)?;
            let (path, mut approvals) = store(true)?;
            let Some(hash) = approvals.skills.get(&name).map(|a| a.hash.clone()) else {
                anyhow::bail!("skill {name:?} has no approval");
            };
            record(
                &path,
                &tole_core::skill_approval::ledger_line("revoke", &name, &hash, None, now()),
            )
            .map_err(anyhow::Error::msg)?;
            approvals.revoke(&name);
            approvals
                .save_checkpointed(&path)
                .map_err(anyhow::Error::msg)?;
            println!(
                "revoked {name}: it stays on disk and no longer loads when approval is required"
            );
        }
        SkillsAction::Adopt { names, all } => {
            crate::owner_only::refuse_under_session("tole skills adopt")
                .map_err(anyhow::Error::msg)?;
            let (path, approvals) = store(true)?;
            for l in adopt(&path, &approvals, &names, all, now()).map_err(anyhow::Error::msg)? {
                println!("{l}");
            }
        }
        SkillsAction::Recheckpoint { sha256 } => {
            use std::io::{BufRead as _, IsTerminal as _, Write as _};
            crate::owner_only::refuse_under_session("tole skills recheckpoint")
                .map_err(anyhow::Error::msg)?;
            let path = Approvals::default_path()
                .context("the CodeCora home is unresolvable (set CODECORA_HOME or HOME)")?;
            let (cp, lines) = review_ledger(&path).map_err(anyhow::Error::msg)?;
            for l in lines {
                println!("{l}");
            }
            let interactive = std::io::stdin().is_terminal();
            match sha256.as_deref().map(str::trim) {
                Some(want) if want == cp.sha256 => {}
                Some(want) => anyhow::bail!(
                    "the ledger is now {}, not the reviewed {want}: review it again",
                    cp.sha256
                ),
                None if !interactive => anyhow::bail!(
                    "stdin is not a terminal, so nobody can confirm: pass --sha256 {} after \
                     inspecting the ledger above",
                    cp.sha256
                ),
                None => {
                    print!("record this ledger as the checkpoint? [y/N] ");
                    let _ = std::io::stdout().flush();
                    let mut line = String::new();
                    std::io::stdin().lock().read_line(&mut line).ok();
                    if !matches!(line.trim(), "y" | "Y" | "yes" | "YES" | "Yes") {
                        anyhow::bail!("not recorded");
                    }
                }
            }
            Approvals::accept_ledger(&path, &cp).map_err(anyhow::Error::msg)?;
            println!(
                "ledger checkpoint recorded; run `tole skills list` and re-approve what you need"
            );
        }
        SkillsAction::List { workspace } => {
            let ws = root(workspace)?;
            let (_, approvals) = store(false)?;
            let names = tole_core::skills::skill_names(Some(&ws));
            if names.is_empty() {
                println!("no skills found");
            }
            for name in names {
                println!("{}", status_line(Some(&ws), &name, &approvals));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/skill_approve_tests.rs"]
mod tests;
