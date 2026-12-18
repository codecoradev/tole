//! Skill exposure for a session (#590): today's full index, or a pinned
//! core plus skills recalled by meaning through uteke.
//!
//! Opt-in through the environment (a `[skills]` config table is a
//! follow-up):
//!
//! - `TOLE_SKILL_INDEX`: `local` (default: every discovered skill is listed,
//!   exactly as before) or `uteke` (pinned + top K by meaning, plus the
//!   `skill_search` tool). `uteke` without the binary falls back to `local`
//!   with a note.
//! - `TOLE_SKILLS_PINNED`: comma-separated skill names always listed
//!   (at most 5).
//! - `TOLE_SKILL_RECALL_K`: skills recalled per task, 0 to 10 (default 5).
//! - `TOLE_SKILL_FLOOR`: cosine similarity floor, 0.0 to 1.0 (default
//!   0.35, a starting value to calibrate with `tole skills search` on a
//!   real store).
//!
//! Any other value is a startup error. The active `--profile` name scopes
//! the recall (skills indexed for other profiles are not recalled).
//!
//! Every query sent to the index (the recall brief, a model-written
//! `skill_search` query, a `tole skills search` query) goes through the
//! process [`SecretSet`] first: `uteke doc search` may forward it to a
//! cloud store, so a known secret value never leaves in a query.

use std::path::Path;
use std::sync::Arc;
use tole_core::secrets::SecretSet;
use tole_core::skill_index::{
    select, selection_block, Candidate, RecallQuery, SkillEntry, SkillFilter, SkillIndex,
    SkillSearchTool, DEFAULT_RECALL_K, DEFAULT_SIMILARITY_FLOOR, MAX_RECALL_K,
};
use tole_core::skills::Gate;
use tole_core::tool::ToolRegistry;

pub const INDEX_ENV: &str = "TOLE_SKILL_INDEX";
pub const PINNED_ENV: &str = "TOLE_SKILLS_PINNED";
pub const K_ENV: &str = "TOLE_SKILL_RECALL_K";
pub const FLOOR_ENV: &str = "TOLE_SKILL_FLOOR";

/// Which index decides what a task is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexMode {
    /// Every discovered skill is listed (the pre-#590 behavior).
    #[default]
    Local,
    /// Pinned core + top K by meaning from the `uteke doc` index.
    Uteke,
}

/// The recall settings, from the environment.
#[derive(Debug, Clone, PartialEq)]
pub struct RecallSettings {
    pub mode: IndexMode,
    pub pinned: Vec<String>,
    pub k: usize,
    pub floor: f32,
}

impl Default for RecallSettings {
    fn default() -> Self {
        Self {
            mode: IndexMode::Local,
            pinned: Vec::new(),
            k: DEFAULT_RECALL_K,
            floor: DEFAULT_SIMILARITY_FLOOR,
        }
    }
}

impl RecallSettings {
    /// Read the four variables; a blank variable counts as unset.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |k: &str| {
            env(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let mut s = Self::default();
        if let Some(v) = get(INDEX_ENV) {
            s.mode = match v.as_str() {
                "local" => IndexMode::Local,
                "uteke" => IndexMode::Uteke,
                _ => return Err(format!("{INDEX_ENV}={v:?}: expected local or uteke")),
            };
        }
        if let Some(v) = get(PINNED_ENV) {
            s.pinned = v
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(String::from)
                .collect();
        }
        if let Some(v) = get(K_ENV) {
            s.k = v
                .parse::<usize>()
                .ok()
                .filter(|k| *k <= MAX_RECALL_K)
                .ok_or_else(|| format!("{K_ENV}={v:?}: expected 0 to {MAX_RECALL_K}"))?;
        }
        if let Some(v) = get(FLOOR_ENV) {
            s.floor = v
                .parse::<f32>()
                .ok()
                .filter(|f| (0.0..=1.0).contains(f))
                .ok_or_else(|| format!("{FLOOR_ENV}={v:?}: expected 0.0 to 1.0"))?;
        }
        Ok(s)
    }
}

/// What one session needs to choose its skills.
#[derive(Clone, Default)]
pub struct SkillRecall {
    pub settings: RecallSettings,
    /// The owner-written task brief (the `run` prompt); `None` for an
    /// interactive session, which then gets its pinned core only.
    pub brief: Option<String>,
    /// The active profile's name (`--profile`): the scope filter. The
    /// recall query's role stays `None` until profiles carry a role.
    pub profile: Option<String>,
    /// The index for `uteke` mode; `None` = uteke unavailable.
    pub index: Option<Arc<dyn SkillIndex>>,
    /// One startup note about which uteke surface `index` uses, when it
    /// is not the skill surface (#973).
    pub index_note: Option<String>,
    /// Redacted from every query before it reaches the index.
    pub secrets: SecretSet,
    /// What may load (#591): every listed, recalled, searched or loaded
    /// skill goes through it. `Open` by default.
    pub gate: Gate,
    /// Where recalls and loads are counted for the curator (#593). `None`
    /// by default, so a test or an embedder never writes the user's ledger;
    /// [`SkillRecall::from_env`] sets the default one.
    pub usage: Option<tole_core::skill_curator::UsageLedger>,
}

/// An index whose queries are redacted first: a query may leave the
/// process (`uteke doc search` against a cloud store), so a known secret
/// value is replaced by its `«NAME»` marker before the inner index sees it.
pub struct RedactingIndex {
    inner: Arc<dyn SkillIndex>,
    secrets: SecretSet,
}

impl RedactingIndex {
    pub fn new(inner: Arc<dyn SkillIndex>, secrets: SecretSet) -> Self {
        Self { inner, secrets }
    }
}

impl SkillIndex for RedactingIndex {
    fn label(&self) -> &'static str {
        self.inner.label()
    }
    fn search(
        &self,
        query: &str,
        filter: &SkillFilter,
        k: usize,
    ) -> Result<Vec<Candidate>, String> {
        self.inner.search(&self.secrets.redact(query), filter, k)
    }
    /// The description leaves the process too: redacted, while the content
    /// hash stays the real file's.
    fn upsert(&self, entry: &SkillEntry) -> Result<(), String> {
        let entry = SkillEntry {
            description: self.secrets.redact(&entry.description).into_owned(),
            ..entry.clone()
        };
        self.inner.upsert(&entry)
    }
    fn retire(&self, name: &str) -> Result<(), String> {
        self.inner.retire(name)
    }
}

/// The uteke index to use: the 0.24 skill surfaces when the binary has the
/// `skill` subcommand, else the `uteke doc` adapter, with one note (#973).
#[cfg(feature = "shell-tools")]
fn uteke_index() -> (Arc<dyn SkillIndex>, Option<String>) {
    let skill = tole_core::skill_index::UtekeSkillIndex::default();
    if skill.supported() {
        (Arc::new(skill), None)
    } else {
        (
            Arc::new(tole_core::skill_index::UtekeDocIndex::default()),
            Some(
                "uteke has no `skill` subcommand (needs >= 0.24.1): skill recall uses `uteke doc` instead"
                    .into(),
            ),
        )
    }
}

impl SkillRecall {
    /// From the environment, with the real `uteke` binary when it is on
    /// PATH.
    pub fn from_env(brief: Option<&str>) -> Result<Self, String> {
        let settings = RecallSettings::from_env(&crate::config_apply::real_env)?;
        #[cfg(feature = "shell-tools")]
        let (index, index_note) =
            if settings.mode == IndexMode::Uteke && crate::tool_roster::binary_available("uteke") {
                let (i, n) = uteke_index();
                (Some(i), n)
            } else {
                (None, None)
            };
        #[cfg(not(feature = "shell-tools"))]
        let (index, index_note): (Option<Arc<dyn SkillIndex>>, Option<String>) = (None, None);
        Ok(Self {
            index_note,
            settings,
            brief: brief.map(str::to_string),
            profile: crate::config_apply::profile_name(),
            index,
            secrets: crate::provider_chain::process_secrets(&crate::config_apply::real_env),
            gate: Gate::Open,
            usage: tole_core::skill_curator::UsageLedger::default_if_curated(),
        })
    }
}

/// The skills section for a session whose discovery root has at least one
/// skill, and the tools it needs (`load_skill`, plus `skill_search` in
/// `uteke` mode). Returns the block and the startup notes.
pub fn skills_section(
    recall: &SkillRecall,
    ws: Option<&Path>,
    registry: &mut ToolRegistry,
) -> Result<(String, Vec<String>), String> {
    let mut notes = tole_core::skills::listing_notes(ws);
    notes.extend(crate::skill_approve::startup_note(ws, &recall.gate));
    let index = match (recall.settings.mode, &recall.index) {
        (IndexMode::Uteke, Some(index)) => {
            notes.extend(recall.index_note.clone());
            Some(index.clone())
        }
        (IndexMode::Uteke, None) => {
            notes.push(format!(
                "{INDEX_ENV}=uteke but the uteke binary is not available: listing every skill"
            ));
            None
        }
        (IndexMode::Local, _) => None,
    };
    let ws_buf = ws.map(Path::to_path_buf);
    registry
        .register(Box::new(
            tole_core::skills::LoadSkillTool::new(ws_buf.clone())
                .with_gate(recall.gate.clone())
                .with_usage(recall.usage.clone()),
        ))
        .map_err(|e| format!("registering load_skill: {e}"))?;
    let Some(index) = index else {
        return Ok((
            tole_core::skills::index_block_gated(ws, &recall.gate),
            notes,
        ));
    };
    let index: Arc<dyn SkillIndex> = Arc::new(RedactingIndex::new(index, recall.secrets.clone()));
    let filter = SkillFilter {
        profile: recall.profile.clone(),
        floor: recall.settings.floor,
    };
    // The role is `None`: profiles carry no role yet (#584).
    let query = recall
        .brief
        .as_deref()
        .and_then(|b| RecallQuery::new(b, None));
    let sel = select(
        index.as_ref(),
        ws,
        &recall.settings.pinned,
        query.as_ref(),
        &filter,
        recall.settings.k,
        &recall.gate,
    );
    notes.extend(sel.notes.iter().cloned());
    record_recalled(recall.usage.as_ref(), &sel);
    registry
        .register(Box::new(SkillSearchTool::new(
            index,
            ws_buf,
            filter,
            recall.gate.clone(),
        )))
        .map_err(|e| format!("registering skill_search: {e}"))?;
    Ok((selection_block(&sel), notes))
}

/// Count each recalled skill in the usage ledger (#593). A recall alone is
/// not use, so it never keeps a skill alive; it shows the curator which
/// skills are offered but never loaded. Best effort.
fn record_recalled(
    ledger: Option<&tole_core::skill_curator::UsageLedger>,
    sel: &tole_core::skill_index::Selection,
) {
    let Some(ledger) = ledger else {
        return;
    };
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for (skill, _) in &sel.recalled {
        let _ = ledger.append(&tole_core::skill_curator::UsageRecord {
            t,
            skill: Some(skill.name.clone()),
            kind: tole_core::skill_curator::UsageKind::Recalled,
        });
    }
}

/// Upsert every skill discovered from `ws` (the same discovery as a
/// session) into `index`. Returns how many were indexed and one line per
/// skill that was not.
pub fn index_all(index: &dyn SkillIndex, ws: Option<&Path>) -> (usize, Vec<String>) {
    let mut done = 0;
    let mut failed = Vec::new();
    for skill in tole_core::skills::available_skills(ws) {
        let raw = tole_core::skills::skill_file(ws, &skill.name)
            .ok_or_else(|| "SKILL.md not found".to_string())
            .and_then(|p| {
                tole_core::skills::read_file_capped(&p, tole_core::skills::MAX_SKILL_FILE_BYTES)
                    .map_err(|e| format!("{}: {e}", p.display()))
            });
        let res = raw.and_then(|raw| index.upsert(&SkillEntry::from_local(&skill, &raw)));
        match res {
            Ok(()) => done += 1,
            Err(e) => failed.push(format!("{}: {e}", skill.name)),
        }
    }
    (done, failed)
}

/// The uteke-index actions of `tole skills` (shell-tools builds; the
/// approval actions are in [`crate::skill_approve`]).
#[cfg(feature = "shell-tools")]
#[derive(Debug, clap::Subcommand)]
pub enum IndexAction {
    /// Index every discovered skill in uteke (tag `skill`, slug
    /// `skill-<name>`): name, description, status `approved` and the
    /// SKILL.md content hash. The body is not sent.
    Index {
        /// Discovery root (default: the current directory).
        #[arg(long)]
        workspace: Option<std::path::PathBuf>,
    },
    /// Retire a skill in the uteke index: it stays on disk and in git and
    /// is never recalled. `tole skills index` approves it again.
    Retire { name: String },
    /// Search the uteke index the way a task does (with
    /// `TOLE_SKILL_FLOOR`), to check what a brief would recall.
    Search {
        query: String,
        #[arg(long, default_value_t = DEFAULT_RECALL_K)]
        limit: usize,
        /// Only skills in scope for this profile (plus unscoped ones).
        #[arg(long)]
        profile: Option<String>,
        /// Discovery root (default: the current directory).
        #[arg(long)]
        workspace: Option<std::path::PathBuf>,
    },
}

#[cfg(feature = "shell-tools")]
pub fn cli(action: IndexAction) -> anyhow::Result<()> {
    use anyhow::Context as _;
    if !crate::tool_roster::binary_available("uteke") {
        anyhow::bail!("the uteke binary is not on PATH; the skill index needs it");
    }
    let (inner, note) = uteke_index();
    if let Some(n) = note {
        eprintln!("tole: {n}");
    }
    let index = RedactingIndex::new(
        inner,
        crate::provider_chain::process_secrets(&crate::config_apply::real_env),
    );
    let root = |ws: Option<std::path::PathBuf>| -> anyhow::Result<std::path::PathBuf> {
        match ws {
            Some(p) => Ok(p),
            None => std::env::current_dir().context("reading the current directory"),
        }
    };
    match action {
        IndexAction::Index { workspace } => {
            let ws = root(workspace)?;
            let (done, failed) = index_all(&index, Some(&ws));
            println!("indexed {done} skill(s) in uteke");
            for f in &failed {
                eprintln!("tole: not indexed: {f}");
            }
            if !failed.is_empty() {
                anyhow::bail!("{} skill(s) not indexed", failed.len());
            }
        }
        IndexAction::Retire { name } => {
            index.retire(&name).map_err(anyhow::Error::msg)?;
            println!("retired {name}: it stays on disk and is no longer recalled");
        }
        IndexAction::Search {
            query,
            limit,
            profile,
            workspace,
        } => {
            let ws = root(workspace)?;
            let settings = RecallSettings::from_env(&crate::config_apply::real_env)
                .map_err(anyhow::Error::msg)?;
            let filter = SkillFilter {
                profile: profile.or_else(crate::config_apply::profile_name),
                floor: settings.floor,
            };
            let hits = index
                .search(&query, &filter, limit.min(MAX_RECALL_K))
                .map_err(anyhow::Error::msg)?;
            if hits.is_empty() {
                println!("no skill above the floor {:.2}", filter.floor);
            }
            for c in hits {
                match tole_core::skills::load_skill(Some(&ws), &c.name) {
                    Ok(s) => println!("{:.3}  {}", c.score, s.index_line()),
                    Err(_) => println!(
                        "{:.3}  {} (indexed, not on disk: never shown)",
                        c.score, c.name
                    ),
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/skill_recall_tests.rs"]
mod tests;
