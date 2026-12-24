//! `[approvals.auto]` and `[profiles.<name>.approvals_auto]` (#995): the owner's
//! opt-in to an automatic reviewer of approvals nobody answered, and its checks.
//! Design: `docs/approval-auto-mode.md`. USER LAYER ONLY (see [`super::layered`]):
//! a cloned repository must never switch silent approval on.

use super::Config;
use crate::approvals::auto::{paths, released, AutoClass};
use crate::approvals::EXPIRY_SECS;
use crate::config_apply::{ProviderFill, Source};
use serde::Deserialize;

/// The `[approvals]` table.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalsConfig {
    pub auto: Option<AutoApprovalConfig>,
}

/// The `[approvals.auto]` table. It can only narrow what the code allows.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoApprovalConfig {
    /// Master switch (default false). A profile must opt in as well.
    pub enabled: Option<bool>,
    /// Seconds an approval waits for a person before the judge runs [default 600].
    pub after_secs: Option<u64>,
    /// Seconds the judge call may take, 5 to 120 [default 60].
    pub judge_timeout_secs: Option<u64>,
    /// The judge's model name, on the session's own provider [default: the
    /// profile's `models.advisor`, else the session's model].
    pub model: Option<String>,
    /// Workspace paths an edit may touch (`docs/**/*.md`) [default: none].
    pub paths: Option<Vec<String>>,
    /// Classes to keep [default: every class this version releases].
    pub classes: Option<Vec<String>>,
    /// Only `true` is supported: the judge never opens a second egress party.
    pub same_provider_only: Option<bool>,
    /// Judge calls per session, 1 to 100 [default 10].
    pub max_per_session: Option<u32>,
    /// Judge calls per process and hour, 1 to 600 [default 30].
    pub max_per_hour: Option<u32>,
}

/// `[profiles.<name>.approvals_auto]`: this profile's sessions opt in.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileAutoApproval {
    pub enabled: Option<bool>,
}

pub const AFTER_SECS_FLOOR: u64 = 300;
pub const DEFAULT_AFTER_SECS: u64 = 600;
pub const DEFAULT_JUDGE_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_MAX_PER_SESSION: u32 = 10;
pub const DEFAULT_MAX_PER_HOUR: u32 = 30;
/// Most entries of `paths`.
const MAX_PATHS: usize = 64;

impl AutoApprovalConfig {
    pub fn judge_timeout(&self) -> u64 {
        self.judge_timeout_secs
            .unwrap_or(DEFAULT_JUDGE_TIMEOUT_SECS)
    }

    /// `after_secs`; unset it is the default, lowered to the longest wait that
    /// still leaves room for the judge before the hard expiry.
    pub fn after(&self) -> u64 {
        let default = DEFAULT_AFTER_SECS.min(Self::latest(self.judge_timeout()));
        self.after_secs.unwrap_or(default)
    }

    /// The judge, the claim grace and a margin must end before the hard expiry.
    fn latest(judge_timeout: u64) -> u64 {
        EXPIRY_SECS.saturating_sub(judge_timeout + 60)
    }
}

/// The range checks of the table (`message` only: the caller adds the path).
pub(super) fn check_approvals(cfg: &Config) -> Result<(), String> {
    let Some(a) = cfg.approvals.as_ref().and_then(|a| a.auto.as_ref()) else {
        return Ok(());
    };
    let timeout = a.judge_timeout();
    if !(5..=120).contains(&timeout) {
        return Err(format!(
            "approvals.auto.judge_timeout_secs must be 5 to 120, got {timeout}"
        ));
    }
    let latest = AutoApprovalConfig::latest(timeout);
    if !(AFTER_SECS_FLOOR..=latest).contains(&a.after()) {
        return Err(format!(
            "approvals.auto.after_secs must be {AFTER_SECS_FLOOR} to {latest} with a judge \
             timeout of {timeout} s, got {}",
            a.after()
        ));
    }
    for (key, v, max) in [
        ("max_per_session", a.max_per_session, 100),
        ("max_per_hour", a.max_per_hour, 600),
    ] {
        if v.is_some_and(|n| !(1..=max).contains(&n)) {
            return Err(format!("approvals.auto.{key} must be 1 to {max}"));
        }
    }
    if a.same_provider_only == Some(false) {
        return Err(
            "approvals.auto.same_provider_only = false is not supported: the judge always uses \
             the session's provider"
                .into(),
        );
    }
    if let Some(m) = a.model.as_deref().map(str::trim) {
        if m.is_empty() || ["light", "standard", "heavy", "advisor", "judge"].contains(&m) {
            return Err(
                "approvals.auto.model must be a model name of the session's provider, not a tier"
                    .into(),
            );
        }
    }
    for c in a.classes.iter().flatten() {
        if AutoClass::parse(c).is_none() {
            return Err("approvals.auto.classes: the only class is \"workspace_edit\"".into());
        }
    }
    let list = a.paths.as_deref().unwrap_or_default();
    if list.len() > MAX_PATHS {
        return Err(format!(
            "approvals.auto.paths holds at most {MAX_PATHS} entries"
        ));
    }
    for (i, p) in list.iter().enumerate() {
        paths::check_pattern(p).map_err(|e| format!("approvals.auto.paths[{i}]: {e}"))?;
    }
    Ok(())
}

/// The profiles that opt in.
pub fn auto_profiles(cfg: &Config) -> Vec<&str> {
    let on = |p: &super::ProfileConfig| {
        let a = p.approvals_auto.as_ref();
        a.is_some_and(|a| a.enabled == Some(true))
    };
    cfg.profiles
        .iter()
        .flatten()
        .filter(|(_, p)| on(p))
        .map(|(n, _)| n.as_str())
        .collect()
}

/// `base_url` and `model` where the PROJECT layer of the layered `cfg` set them.
pub(super) fn project_keys(cfg: &Config) -> Vec<&'static str> {
    [("base_url", &cfg.base_url), ("model", &cfg.model)]
        .into_iter()
        .filter(|(k, v)| v.is_some() && !cfg.user_keys.contains(k))
        .map(|(k, _)| k)
        .collect()
}

/// Which of `base_url` and `model` the effective provider takes from a project
/// config. An environment value wins over the file, and a profile's model over both.
fn from_project(f: &ProviderFill, env: &dyn Fn(&str) -> Option<String>) -> (bool, bool) {
    let r = crate::config_apply::resolve_provider(f.base_url.as_deref(), f.model.as_deref(), env);
    let set = |e: &Option<crate::config_apply::Eff<String>>, key| {
        let file = e.as_ref().is_some_and(|e| e.source == Source::Config);
        file && f.project_keys.contains(&key)
    };
    let model = f.profile_model.is_none() && set(&r.model, "model");
    (set(&r.base_url, "base_url"), model)
}

/// The model a profile's sessions start with, and the one the owner named as judge.
fn models_of<'a>(cfg: &'a Config, name: &str) -> (Option<&'a str>, Option<&'a str>) {
    let models = cfg
        .profiles
        .as_ref()
        .and_then(|p| p.get(name)?.models.as_ref());
    let own = cfg
        .approvals
        .as_ref()
        .and_then(|a| a.auto.as_ref()?.model.as_deref());
    let named = own.or(models.and_then(|m| m.advisor.as_deref()));
    let named = named.map(str::trim).filter(|m| !m.is_empty());
    (models.and_then(|m| m.tier(m.default_tier())), named)
}

/// Why auto mode does not start although the user config turns it on: a repository
/// must not choose who answers the judge's call, neither the endpoint nor the model.
fn refused(cfg: &Config, (base_url, model): (bool, bool)) -> Option<String> {
    let on = cfg.approvals.as_ref()?.auto.as_ref()?.enabled == Some(true);
    let bare = |name: &&str| models_of(cfg, name) == (None, None);
    let profiles = auto_profiles(cfg);
    let what = if base_url {
        "base_url".to_string()
    } else {
        let name = profiles.iter().find(|n| model && bare(n))?;
        format!("the model of profile {name}'s judge")
    };
    (on && !profiles.is_empty()).then(|| {
        format!(
            "approval auto mode: off, because {what} comes from the project config (or --config \
             FILE); set it in the user config or the environment"
        )
    })
}

/// [`refused`] for this process. `None` when auto mode may start.
pub fn auto_refusal(cfg: &Config) -> Option<String> {
    let env = &crate::config_apply::real_env;
    refused(cfg, from_project(&crate::config_apply::fill(), env))
}

/// [`refused`] for the layered config that `tole config check` read.
pub(super) fn check_refusal(layered: &Config) -> Option<String> {
    let fill = crate::config_apply::Settings::fill_from(layered);
    refused(layered, from_project(&fill, &crate::config_apply::real_env))
}

/// Does the session model of a process, and so a judge nobody named, come from a
/// project config?
pub fn project_model() -> bool {
    from_project(&crate::config_apply::fill(), &crate::config_apply::real_env).1
}

/// What `tole config check` and `tole doctor` say about the user config's auto
/// mode; nothing when the table is absent. `provider` is the session provider as
/// `(host, model)`, credentials already stripped.
pub fn auto_lines(cfg: &Config, provider: Option<(&str, &str)>) -> Vec<String> {
    lines_for(cfg, provider, released())
}

fn lines_for(cfg: &Config, provider: Option<(&str, &str)>, released: &[AutoClass]) -> Vec<String> {
    let Some(a) = cfg.approvals.as_ref().and_then(|a| a.auto.as_ref()) else {
        return Vec::new();
    };
    if a.enabled != Some(true) {
        return vec!["approval auto mode: off".into()];
    }
    let profiles = auto_profiles(cfg);
    if profiles.is_empty() {
        return vec![
            "approval auto mode: off (enabled, but no profile sets approvals_auto.enabled = true)"
                .into(),
        ];
    }
    if released.is_empty() {
        return vec![format!(
            "approval auto mode: configured for profile(s) {}, without effect: this version \
             releases no class of call, so no judge runs and nothing is approved automatically",
            profiles.join(", ")
        )];
    }
    let mut out = vec![format!(
        "approval auto mode: on for profile(s) {}; the judge runs after {} s; caps {} per \
         session and {} per hour (counted per process, reset by a restart)",
        profiles.join(", "),
        a.after(),
        a.max_per_session.unwrap_or(DEFAULT_MAX_PER_SESSION),
        a.max_per_hour.unwrap_or(DEFAULT_MAX_PER_HOUR),
    )];
    if a.paths.as_ref().is_none_or(Vec::is_empty) {
        out.push("  note: approvals.auto.paths is empty, so no edit is eligible".into());
    }
    for name in profiles {
        let (own, named) = models_of(cfg, name);
        let session = own.or(provider.map(|(_, m)| m));
        let judge = named.or(session);
        let host = provider.map_or("the session's provider", |(h, _)| h);
        out.push(format!(
            "  judge of {name}: {} @ {host}",
            judge.unwrap_or("the session's model")
        ));
        if judge == session {
            out.push(format!(
                "  warning: the judge of {name} is the session's own model; set \
                 approvals.auto.model or profiles.{name}.models.advisor to another one"
            ));
        }
    }
    out
}

/// [`auto_lines`] with this process's provider: what `tole doctor` and a
/// starting `tole serve` print.
pub fn auto_approval_lines(cfg: &Config) -> Vec<String> {
    let provider = crate::config_apply::provider_config();
    let shown = provider.as_ref().map(|p| {
        let rest = p.base_url.split_once("://").map_or("", |(_, r)| r);
        // Host only: a URL can hold a password or a key.
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        (authority.rsplit('@').next().unwrap_or(""), p.model.as_str())
    });
    let mut out = auto_lines(cfg, shown);
    out.extend(auto_refusal(cfg));
    out
}

#[cfg(test)]
#[path = "../../tests/unit/approvals_config_tests.rs"]
mod tests;
