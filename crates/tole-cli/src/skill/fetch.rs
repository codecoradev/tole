//! `tole skills fetch` (#878, step 3 of #973): approve a third-party skill
//! that the OWNER has already placed in a skills directory, after checking
//! its bytes against a pinned package hash and against the hash the uteke
//! skill library recorded for the registry id.
//!
//! # Where the bytes come from
//!
//! They do not come from tole, from uteke or from any registry. uteke 0.24.1
//! has no operation that returns a skill's body: `skill show` (CLI and the
//! `POST /skill/show` remote) answers a manifest (paths and sizes), the
//! package hash and the ledger, and the remote shape even drops
//! `source_path`. Its "registry" is the personal library of a machine,
//! filled by `uteke skill index <dir>` from directories already on disk.
//! So the owner brings the package to this machine by a channel they trust
//! and can inspect (`git clone` at the commit, a copy, an archive they
//! unpack), puts it under a skills directory, and this command ties that
//! local directory to a registry id: tole computes the package hash over
//! the local directory and requires it to equal BOTH `--pinned-sha` and the
//! hash uteke recorded. Nothing is downloaded, unpacked or executed by tole,
//! so there is no transport to bound; the local read keeps the #591 limits
//! (file count, bytes, depth, no symlink).
//!
//! # Trust
//!
//! Caveat: uteke computes the hash it records from the same directory
//! (`uteke skill index`), so equality with the pin adds almost nothing when
//! the pin was copied from `uteke skill show`: the pin must come from a
//! source the owner trusts independently of the directory.
//!
//! The uteke answer is stated data: it can only make this command refuse. It
//! cannot approve anything, cannot put a byte into a prompt (`show` keeps a
//! name and a hash and drops the rest) and is never consulted at load time;
//! the approval that loads is the owner's, over the exact local bytes, and
//! the ledger line is the one `tole skills approve` writes. Owner only:
//! refused under any agent session (`TOLE_UNDER_SESSION`, a child agent, so
//! also anything a session's tools or a cron job's agent start) and without a
//! terminal on stdin, with no `--hash` bypass, so `serve`, `acp`, cron and
//! scripts cannot reach it. It is a CLI subcommand, never a model tool.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use tole_core::skill_approval::{Approvals, Source};
use tole_core::skill_index::UtekeSkillIndex;

/// `tole skills fetch <registry-id> --pinned-sha <sha256>`.
#[derive(Debug, clap::Args)]
pub struct FetchArgs {
    /// The skill's id in the uteke skill library. It is also the name of the
    /// skill directory the owner placed (uteke's rule: directory = slug).
    pub registry_id: String,
    /// The package hash the owner pinned: 64 lowercase hex digits, with or
    /// without the `sha256:` prefix (the hash `tole skills list` and `uteke
    /// skill show` print). The local directory must hash to exactly this;
    /// a git commit id (40 digits) cannot be checked against bytes and is
    /// refused.
    #[arg(long)]
    pub pinned_sha: String,
    /// Where the owner pulled the skill from (data only, never fetched).
    #[arg(long)]
    pub source_url: Option<String>,
    /// Discovery root holding the skill directory (default: the current
    /// directory).
    #[arg(long)]
    pub workspace: Option<PathBuf>,
}

/// The pinned value as the `sha256:<hex>` package hash, or why it cannot be
/// one.
pub fn pinned_package_hash(pinned: &str) -> Result<String, String> {
    let hex = pinned.trim();
    let hex = hex.strip_prefix("sha256:").unwrap_or(hex);
    let ok = hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !ok {
        return Err(
            "--pinned-sha: 64 lowercase hex digits (the sha256 package hash, optionally \
             prefixed `sha256:`); a 40-digit git commit id cannot be checked against the bytes"
                .into(),
        );
    }
    Ok(format!("sha256:{hex}"))
}

/// A hash uteke reported, only when it has the package-hash shape.
fn recorded_package_hash(h: &str) -> Result<String, String> {
    pinned_package_hash(h)
        .map_err(|_| "uteke recorded a hash that is not a sha256 package hash".to_string())
}

/// Resolve `id` through uteke, read the local package and require its hash
/// to equal both the pinned value and uteke's recorded one. Reads no body
/// from uteke and writes nothing.
pub fn verify(
    ws: &Path,
    id: &str,
    pinned: &str,
    index: &UtekeSkillIndex,
) -> Result<tole_core::skill_approval::SkillPackage, String> {
    let pinned = pinned_package_hash(pinned)?;
    let meta = index.show(id)?;
    let recorded = meta
        .content_hash
        .as_deref()
        .ok_or_else(|| format!("uteke records no package hash for {id:?}: nothing to check"))
        .and_then(recorded_package_hash)?;
    let pkg = tole_core::skill_approval::read_package(Some(ws), id)?;
    if pkg.hash != pinned {
        return Err(format!(
            "refused: the local package {id:?} hashes to {}, not the pinned {pinned}: \
             the bytes are not the ones you pinned",
            pkg.hash
        ));
    }
    if pkg.hash != recorded {
        return Err(format!(
            "refused: the local package {id:?} hashes to {}, but uteke recorded {recorded}: \
             the library and the directory disagree",
            pkg.hash
        ));
    }
    Ok(pkg)
}

/// The source stated in the approval and the ledger.
pub fn source_for(id: &str, pinned_hex: &str, url: Option<String>) -> Source {
    Source {
        url,
        registry_id: Some(id.to_string()),
        sha: Some(pinned_hex.to_string()),
    }
}

use crate::skill_approve::safe_text as clean;

/// The flow after the owner-only guards, with its inputs injected so the
/// ordering is testable: the terminal check, then uteke, then the local
/// read, then the listing and the question, and only an explicit yes writes
/// the ledger line and the approval. `ask` returns the owner's answer.
pub fn run(
    a: FetchArgs,
    interactive: bool,
    index: &UtekeSkillIndex,
    approvals_path: &Path,
    ws: &Path,
    ask: impl FnOnce() -> Option<String>,
    out: &mut dyn std::io::Write,
) -> Result<(), String> {
    if !interactive {
        return Err(
            "`tole skills fetch` needs a terminal: a registry approval is confirmed by a person \
             and has no --hash bypass (run it yourself; issue #878)"
                .into(),
        );
    }
    let pinned = pinned_package_hash(&a.pinned_sha)?;
    if !index.supported() {
        return Err("uteke has no `skill` subcommand (needs >= 0.24.1)".into());
    }
    let loaded = crate::skill_approve::load_verified(approvals_path).map_err(|e| clean(&e))?;
    if let Some(fault) = &loaded.ledger_fault {
        return Err(clean(fault));
    }
    let mut approvals = loaded.approvals;
    let secrets = crate::provider_chain::process_secrets(&crate::config_apply::real_env);
    let shown =
        verify(ws, &a.registry_id, &pinned, index).map_err(|e| clean(&secrets.redact(&e)))?;
    let w = |out: &mut dyn std::io::Write, l: String| {
        let _ = writeln!(out, "{l}");
    };
    for l in crate::skill_approve::package_listing(&shown) {
        w(out, l);
    }
    w(
        out,
        format!(
            "registry id {}: the hash equals the pin and uteke's record (neither is independent \
             of the directory unless you took the pin from a trusted source)",
            clean(&a.registry_id)
        ),
    );
    if !matches!(
        ask().as_deref().map(str::trim),
        Some("y" | "Y" | "yes" | "YES" | "Yes")
    ) {
        return Err("not approved".into());
    }
    let hex = pinned.trim_start_matches("sha256:");
    let pkg = crate::skill_approve::approve_and_record(
        approvals_path,
        &mut approvals,
        Some(ws),
        &a.registry_id,
        &shown.hash,
        Some(source_for(&a.registry_id, hex, a.source_url)),
        crate::skill_approve::now(),
    )
    .map_err(|e| clean(&e))?;
    w(
        out,
        format!("approved {} ({})", clean(&a.registry_id), pkg.hash),
    );
    Ok(())
}

pub fn cli(a: FetchArgs) -> anyhow::Result<()> {
    use anyhow::Context as _;
    crate::owner_only::refuse_under_session("tole skills fetch").map_err(anyhow::Error::msg)?;
    let interactive = std::io::stdin().is_terminal();
    if interactive && !crate::tool_roster::binary_available("uteke") {
        anyhow::bail!("the uteke binary is not on PATH; fetch resolves the id through it");
    }
    let ws = match a.workspace.clone() {
        Some(p) => p,
        None => std::env::current_dir().context("reading the current directory")?,
    };
    let path = Approvals::default_path()
        .context("the CodeCora home is unresolvable (set CODECORA_HOME or HOME)")?;
    run(
        a,
        interactive,
        &UtekeSkillIndex::default(),
        &path,
        &ws,
        || {
            print!("approve these exact bytes? [y/N] ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line).ok()?;
            Some(line)
        },
        &mut std::io::stdout(),
    )
    .map_err(anyhow::Error::msg)
}

#[cfg(all(test, unix))]
#[path = "../../tests/unit/skill_fetch_tests.rs"]
mod tests;
