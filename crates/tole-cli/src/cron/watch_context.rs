//! What a watch-fired agent run is told about the change (#1392): metadata
//! only, never the content. The previous look (fingerprint, size, a folder's
//! listing) is kept in `<cron dir>/watch/<job>.json`, written when a baseline
//! is taken or a change is seen. It only makes the description better: the
//! baseline itself is `usage.watch` in the ledger, and a snapshot whose
//! fingerprint is not that baseline (a crash between the two writes) is not
//! used.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tole_core::delegation_report::read_plain_file;
use tole_core::discussion::sha256_hex;
use tole_core::ledger::Job;

use super::watch::{Kind, Spec};
use super::watch_check::Observed;
use crate::config::hook_filter;

/// Most names listed per kind of change.
const MAX_NAMES: usize = 20;
/// Longest name shown (characters).
const MAX_NAME_CHARS: usize = 120;

/// The last look at a target.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snap {
    pub fp: String,
    pub size: u64,
    #[serde(default)]
    pub entries: BTreeMap<String, String>,
}

fn snap_path(cron_dir: &Path, job: &Job) -> PathBuf {
    let id = sha256_hex(job.id.as_bytes());
    cron_dir.join("watch").join(format!("{}.json", &id[..16]))
}

/// The snapshot taken at the baseline `fp`, if it is still the one on disk.
pub fn load(cron_dir: &Path, job: &Job, fp: &str) -> Option<Snap> {
    let bytes = read_plain_file(&snap_path(cron_dir, job), 4 << 20).ok()??;
    serde_json::from_slice::<Snap>(&bytes)
        .ok()
        .filter(|s| s.fp == fp)
}

/// Keeps `seen` as the last look. Best effort (the ledger is the baseline).
/// The file holds names from the watched folder: it is made new (never through
/// a planted symlink or file), private (0600), synced, then renamed.
pub fn store(cron_dir: &Path, job: &Job, seen: &Observed) {
    let path = snap_path(cron_dir, job);
    let snap = Snap {
        fp: seen.fp.clone(),
        size: seen.size,
        entries: seen.entries.clone(),
    };
    let Ok(body) = serde_json::to_vec(&snap) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    let _ = std::fs::create_dir_all(cron_dir.join("watch"));
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let written = o.open(&tmp).and_then(|mut f| {
        std::io::Write::write_all(&mut f, &body)?;
        f.sync_all()
    });
    if written.is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        return;
    }
    let _ = std::fs::remove_file(&tmp);
}

/// Deletes the snapshot of a removed job.
pub fn forget(cron_dir: &Path, job: &Job) {
    let _ = std::fs::remove_file(snap_path(cron_dir, job));
}

/// Unicode format characters (Cf): bidi controls, zero-width characters, tag
/// characters. They hide or reorder text and are not shown.
fn is_format(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}'
        | '\u{890}'..='\u{891}' | '\u{8E2}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}'
        | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// A name from the watched folder (whoever can write there chose it) as it is
/// shown: no control (Cc, newline and tab included) or format (Cf) character,
/// the fence markers broken up, capped.
fn clean(name: &str) -> String {
    let shown: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_format(*c))
        .collect();
    let shown = shown.replace("<<<", "‹‹‹").replace(">>>", "›››");
    shown.chars().take(MAX_NAME_CHARS).collect()
}

fn names(label: &str, list: &[&String]) -> String {
    let shown: Vec<String> = list.iter().take(MAX_NAMES).map(|n| clean(n)).collect();
    let more = list.len().saturating_sub(MAX_NAMES);
    format!(
        "{label} {}{}{}",
        list.len(),
        if shown.is_empty() { "" } else { ": " },
        shown.join(", ")
            + &if more > 0 {
                format!(" (+{more} more)")
            } else {
                String::new()
            }
    )
}

/// What changed, in words: sizes and hash prefixes, and for a folder the
/// added, removed and changed names with their counts.
pub fn describe(spec: &Spec, now: &Observed, before: Option<&Snap>) -> String {
    let short = |fp: &str| fp.chars().take(12).collect::<String>();
    if spec.kind != Kind::Folder {
        let what = if spec.kind == Kind::File {
            "file"
        } else {
            "stdout"
        };
        let was = before.map_or(String::new(), |b| {
            format!(" (was {} bytes, sha256 {})", b.size, short(&b.fp))
        });
        return format!("{what}: {} bytes, sha256 {}{was}", now.size, short(&now.fp));
    }
    let Some(b) = before else {
        return format!(
            "folder: {} entries now; the previous listing is not available",
            now.size
        );
    };
    let added: Vec<&String> = now
        .entries
        .keys()
        .filter(|k| !b.entries.contains_key(*k))
        .collect();
    let removed: Vec<&String> = b
        .entries
        .keys()
        .filter(|k| !now.entries.contains_key(*k))
        .collect();
    let changed: Vec<&String> = now
        .entries
        .iter()
        .filter(|(k, v)| b.entries.get(*k).is_some_and(|o| o != *v))
        .map(|(k, _)| k)
        .collect();
    format!(
        "folder: {} entries now (was {}); {}; {}; {}",
        now.size,
        b.size,
        names("added", &added),
        names("removed", &removed),
        names("changed", &changed)
    )
}

/// The fenced context an agent run gets (the webhook format: one JSON string
/// between markers the text cannot produce), redacted.
pub fn context(job: &Job, spec: &Spec, fire_id: &str, summary: &str) -> String {
    let secrets = crate::provider_chain::process_secrets(&crate::config_apply::real_env);
    let text = format!(
        "A watched {} changed since the last check.\ntarget: {}\n{summary}\nThis is metadata \
         only; the content itself is not included.",
        spec.kind.as_str(),
        clean(&spec.target),
    );
    let text = secrets.redact(&text);
    hook_filter::fenced(
        &format!("watch:{}", job.id),
        Some(spec.kind.as_str()),
        fire_id,
        &text,
    )
}
