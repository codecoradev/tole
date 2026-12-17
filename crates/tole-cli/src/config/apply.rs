//! Config application (#208, parts 3a + 3b; user layer #433): startup
//! wiring of the trust gate and the flag > env > config > user config >
//! default precedence for EVERY
//! key — the low-risk ones (`model`, `base_url`, `system_prompt`,
//! `memory`, `sessions_dir`, `workspace`, `[mission]` budgets) and the
//! security-sensitive ones (`trust`, `allow`, `mcp_server`, the hook lists,
//! `skill`, `plan_mode`, `no_auto_mcp`, `no_skills`, `mission.verify`,
//! `mission.verify_timeout`).
//!
//! Nothing here runs before the trust gate passed (there is ONE startup
//! path, in `main`). List keys are replaced wholesale by the higher layer
//! ([`resolve_list`]); boolean keys can only be turned ON by a flag
//! ([`resolve_bool`]).
//!
//! Everything is a pure function of its inputs (flags, an injected env
//! lookup, the parsed [`Config`]) so `tole config check` and startup run the
//! SAME resolution and cannot drift. The only process-wide state is the
//! write-once [`install_fill`] cell, which carries the config's
//! `model`/`base_url`/`system_prompt` to the deep server faces; it is empty
//! (and every reader falls through to today's env-only behavior) unless the
//! binary installs it after a config was loaded and gated.

use crate::config::{Config, ConfigError};
use crate::config_trust::{self, ConfigTrustIo, Origin, StdIo, Subject};
use anyhow::{anyhow, Result};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tole_core::openai::{OpenAiConfig, ENV_PREFIXES};

/// Where sessions live unless a flag / the config overrides it.
pub const DEFAULT_SESSIONS_DIR: &str = ".tole/sessions";

// ------------------------------------------------------------ precedence

/// Which layer supplied a resolved value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Flag,
    /// The profile selected with `--profile` (#584): below the per-key
    /// flags, above the environment and the config files.
    Profile,
    Env,
    /// The project config.
    Config,
    /// The user config (#433).
    UserConfig,
    Default,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::Flag => "flag",
            Source::Profile => "profile",
            Source::Env => "env",
            Source::Config => "config",
            Source::UserConfig => "user config",
            Source::Default => "default",
        })
    }
}

/// An empty / whitespace-only string counts as unset (the existing env
/// convention).
pub fn nonblank(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.trim().is_empty())
}

/// flag > env > config. `None` when no layer has a value (the caller then
/// applies its default, or has none). [`resolve_list`] and [`resolve_bool`]
/// are the list / boolean flavors; all reuse [`Source`].
pub fn resolve<T>(flag: Option<T>, env: Option<T>, cfg: Option<T>) -> Option<(T, Source)> {
    flag.map(|v| (v, Source::Flag))
        .or_else(|| env.map(|v| (v, Source::Env)))
        .or_else(|| cfg.map(|v| (v, Source::Config)))
}

/// [`resolve`] with a final default.
pub fn resolve_or<T>(flag: Option<T>, env: Option<T>, cfg: Option<T>, default: T) -> (T, Source) {
    resolve(flag, env, cfg).unwrap_or((default, Source::Default))
}

/// String flavor: blank env / config values count as unset. The flag is
/// taken as given (per-key flag blank rules stay with the caller).
pub fn resolve_string(
    flag: Option<String>,
    env: Option<String>,
    cfg: Option<String>,
) -> Option<(String, Source)> {
    resolve(flag, nonblank(env), nonblank(cfg))
}

/// [`resolve_string`] with a default.
pub fn resolve_string_or(
    flag: Option<String>,
    env: Option<String>,
    cfg: Option<String>,
    default: &str,
) -> (String, Source) {
    resolve_string(flag, env, cfg).unwrap_or((default.to_string(), Source::Default))
}

/// LIST keys: the highest NON-EMPTY layer replaces the whole list (lists
/// are never merged across layers). An empty flag list means "not given"
/// (a repeatable clap flag cannot tell the difference), an empty env /
/// config list likewise. `None` when every layer is empty.
pub fn resolve_list<T: Clone>(
    flag: &[T],
    env: &[T],
    cfg: Option<&[T]>,
) -> Option<(Vec<T>, Source)> {
    if !flag.is_empty() {
        return Some((flag.to_vec(), Source::Flag));
    }
    if !env.is_empty() {
        return Some((env.to_vec(), Source::Env));
    }
    match cfg {
        Some(c) if !c.is_empty() => Some((c.to_vec(), Source::Config)),
        _ => None,
    }
}

/// BOOLEAN keys: a flag can only turn the setting ON — there is no flag
/// that forces `false` — so `effective = flag || config`. A config `true`
/// is dropped only by `--no-config` (or by editing / untrusting the file).
/// The source is `flag` when the flag is given, else `config` when the file
/// sets the key (`true` or `false`), else `default`.
pub fn resolve_bool(flag: bool, cfg: Option<bool>) -> (bool, Source) {
    if flag {
        (true, Source::Flag)
    } else if let Some(c) = cfg {
        (c, Source::Config)
    } else {
        (false, Source::Default)
    }
}

/// The values of a resolved list key (empty when no layer set it).
pub fn values<T: Clone>(e: &ListEff<T>) -> Vec<T> {
    e.as_ref().map(|e| e.value.clone()).unwrap_or_default()
}

/// Split a list-valued env variable (`TOLE_TRUST`) on commas / whitespace.
pub fn split_env_list(v: &str) -> Vec<String> {
    v.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Skill files to preload (#434), `PATH`-style separated; the layer
/// between `--skill` and the config's `skill` key.
pub const SKILL_ENV: &str = "TOLE_SKILL";

/// The model's context window in tokens (#440); overrides `/models`.
pub const CONTEXT_WINDOW_ENV: &str = "TOLE_CONTEXT_WINDOW";

/// Reasoning effort sent as `reasoning_effort` (#457).
pub const REASONING_EFFORT_ENV: &str = "TOLE_REASONING_EFFORT";

/// Request timeout of one discussion provider call, in seconds (#786).
pub const DISCUSSION_TIMEOUT_ENV: &str = "TOLE_DISCUSSION_TIMEOUT_SECS";

/// Default discussion request timeout: the provider's own default, unchanged.
pub const DEFAULT_DISCUSSION_TIMEOUT_SECS: u64 = 120;
/// Lower bound of the discussion request timeout in the user config (#813),
/// in seconds. No real model answers a non-streaming discussion call in under
/// 10 s, so a smaller value is a typo or a unit slip that would only burn the
/// discussion budget on timeouts.
pub const MIN_DISCUSSION_TIMEOUT_SECS: u64 = 10;
/// Lower bound of `TOLE_DISCUSSION_TIMEOUT_SECS` (#786), in seconds: the env
/// may go below the config floor, as the documented test hook (#813).
pub const MIN_DISCUSSION_TIMEOUT_ENV_SECS: u64 = 1;
/// Upper bound of the discussion request timeout (#786), in seconds.
pub const MAX_DISCUSSION_TIMEOUT_SECS: u64 = 3600;

/// Whether `n` is an allowed `[discussions] request_timeout_secs`.
pub fn discussion_timeout_in_range(n: u64) -> bool {
    (MIN_DISCUSSION_TIMEOUT_SECS..=MAX_DISCUSSION_TIMEOUT_SECS).contains(&n)
}

/// Whether `n` is an allowed `TOLE_DISCUSSION_TIMEOUT_SECS`.
pub fn discussion_timeout_env_in_range(n: u64) -> bool {
    (MIN_DISCUSSION_TIMEOUT_ENV_SECS..=MAX_DISCUSSION_TIMEOUT_SECS).contains(&n)
}

/// The wording of the config bounds, for the config error.
pub fn discussion_timeout_bounds() -> String {
    format!(
        "a whole number of seconds from {MIN_DISCUSSION_TIMEOUT_SECS} to \
         {MAX_DISCUSSION_TIMEOUT_SECS} (the floor is {MIN_DISCUSSION_TIMEOUT_SECS} s; \
         {DISCUSSION_TIMEOUT_ENV} may go down to {MIN_DISCUSSION_TIMEOUT_ENV_SECS} s as a test hook)"
    )
}

/// The wording of the env bounds, for the env error.
pub fn discussion_timeout_env_bounds() -> String {
    format!(
        "a whole number of seconds from {MIN_DISCUSSION_TIMEOUT_ENV_SECS} to \
         {MAX_DISCUSSION_TIMEOUT_SECS}"
    )
}

/// Request timeout of one chat or mission provider request, in seconds
/// (#1236). The discussion calls have their own knob above.
pub const CHAT_TIMEOUT_ENV: &str = "TOLE_REQUEST_TIMEOUT_SECS";

/// Default chat request timeout: the provider's own default (900 s).
pub const DEFAULT_CHAT_TIMEOUT_SECS: u64 = tole_core::openai::DEFAULT_REQUEST_TIMEOUT_SECS;
/// Lower bound of the chat request timeout, config and env alike (#1236), in
/// seconds. A shorter cap would kill the slow-but-alive streamed completions
/// this knob exists for.
pub const MIN_CHAT_TIMEOUT_SECS: u64 = 30;
/// Upper bound of the chat request timeout (#1236), in seconds.
pub const MAX_CHAT_TIMEOUT_SECS: u64 = 3600;

/// Whether `n` is an allowed `[provider] request_timeout_secs` or
/// `TOLE_REQUEST_TIMEOUT_SECS`.
pub fn chat_timeout_in_range(n: u64) -> bool {
    (MIN_CHAT_TIMEOUT_SECS..=MAX_CHAT_TIMEOUT_SECS).contains(&n)
}

/// The wording of the chat timeout bounds, for the config and env errors.
pub fn chat_timeout_bounds() -> String {
    format!("a whole number of seconds from {MIN_CHAT_TIMEOUT_SECS} to {MAX_CHAT_TIMEOUT_SECS}")
}

/// Review gate policy (#534). Same name as `review_gate::ENV`, which only
/// exists with `shell-tools`; a test below keeps the two equal.
pub const REVIEW_GATE_ENV: &str = "TOLE_REVIEW_GATE";

/// TUI theme name (#463): between the (absent) flag and the user config.
pub const THEME_ENV: &str = "TOLE_THEME";

/// <https://no-color.org>: a set, non-empty `NO_COLOR` asks for no color; here
/// it selects the `mono` theme unless the user chose a theme explicitly.
///
/// Checked 2026-11-11: no-color.org itself was NOT reachable from this
/// session (host outside the network allowlist), so its text is not quoted
/// here. The condition (set AND non-empty, any value) is the one crossterm
/// 0.29 implements and cites that page for, in `Colored::ansi_color_disabled`:
/// `!std::env::var("NO_COLOR").unwrap_or("".to_string()).is_empty()`. Verify
/// against the page when the network allows.
pub const NO_COLOR_ENV: &str = "NO_COLOR";

/// Real environment lookup for [`Settings::resolve`].
pub fn real_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

// -------------------------------------------------------------- provider

const BASE_URL_ENV: [&str; 2] = ["TOLE_BASE_URL", "OPENAI_BASE_URL"];
const MODEL_ENV: [&str; 2] = ["TOLE_MODEL", "OPENAI_MODEL"];
const API_KEY_ENV: [&str; 2] = ["TOLE_API_KEY", "OPENAI_API_KEY"];

/// A resolved value with its layer and (for env) the variable name.
#[derive(Debug, Clone, PartialEq)]
pub struct Eff<T> {
    pub value: T,
    pub source: Source,
    pub env: Option<&'static str>,
}

impl<T> Eff<T> {
    fn new(value: T, source: Source) -> Self {
        Eff {
            value,
            source,
            env: None,
        }
    }
    fn env(value: T, name: &'static str) -> Self {
        Eff {
            value,
            source: Source::Env,
            env: Some(name),
        }
    }
    fn from_pair((value, source): (T, Source), env_name: &'static str) -> Self {
        Eff {
            value,
            source,
            env: (source == Source::Env).then_some(env_name),
        }
    }
    /// `(env TOLE_MODEL)`, `(config)`, `(flag)`, `(default)`.
    pub fn describe(&self) -> String {
        match self.env {
            Some(n) => format!("({} {n})", self.source),
            None => format!("({})", self.source),
        }
    }
}

/// What the provider env + config resolve to. The API key only ever comes
/// from the environment and is never part of this struct's display.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderResolution {
    pub base_url: Option<Eff<String>>,
    pub model: Option<Eff<String>>,
    /// The full provider config when a usable triple exists. Carries the
    /// API key: never print it (its `Debug` is redacted by tole-core).
    pub config: Option<OpenAiConfig>,
}

fn env_nonblank(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Resolve the provider triple.
///
/// Pass 1 is EXACTLY [`OpenAiConfig::from_env`]: the first prefix whose
/// whole triple is in the environment wins and the config file is not
/// consulted (env beats config; prefixes are never mixed). Only when no
/// prefix is complete may the config's `base_url`/`model` fill the gaps of
/// the first prefix that has an API key. With no config values the result
/// is therefore identical to `from_env()`.
pub fn resolve_provider(
    cfg_base_url: Option<&str>,
    cfg_model: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
) -> ProviderResolution {
    let cfg_base = nonblank(cfg_base_url.map(str::to_string));
    let cfg_model = nonblank(cfg_model.map(str::to_string));
    for i in 0..ENV_PREFIXES.len() {
        if let (Some(b), Some(m), Some(k)) = (
            env_nonblank(env, BASE_URL_ENV[i]),
            env_nonblank(env, MODEL_ENV[i]),
            env_nonblank(env, API_KEY_ENV[i]),
        ) {
            return ProviderResolution {
                base_url: Some(Eff::env(b.clone(), BASE_URL_ENV[i])),
                model: Some(Eff::env(m.clone(), MODEL_ENV[i])),
                config: Some(OpenAiConfig::new(b, m, k)),
            };
        }
    }
    if cfg_base.is_some() || cfg_model.is_some() {
        for i in 0..ENV_PREFIXES.len() {
            let Some(k) = env_nonblank(env, API_KEY_ENV[i]) else {
                continue;
            };
            let b = resolve(None, env_nonblank(env, BASE_URL_ENV[i]), cfg_base.clone());
            let m = resolve(None, env_nonblank(env, MODEL_ENV[i]), cfg_model.clone());
            if let (Some(b), Some(m)) = (b, m) {
                return ProviderResolution {
                    config: Some(OpenAiConfig::new(b.0.clone(), m.0.clone(), k)),
                    base_url: Some(Eff::from_pair(b, BASE_URL_ENV[i])),
                    model: Some(Eff::from_pair(m, MODEL_ENV[i])),
                };
            }
        }
    }
    // No usable triple: report the best candidate per field (display only).
    let pick = |names: &[&'static str; 2], cfgv: &Option<String>| {
        for n in names {
            if let Some(v) = env_nonblank(env, n) {
                return Some(Eff::env(v, n));
            }
        }
        cfgv.clone().map(|v| Eff::new(v, Source::Config))
    };
    ProviderResolution {
        base_url: pick(&BASE_URL_ENV, &cfg_base),
        model: pick(&MODEL_ENV, &cfg_model),
        config: None,
    }
}

// ------------------------------------------------------ process-wide fill

/// The config's low-risk provider-side values, installed once at startup
/// (after the gate) so the deep server faces see them without threading a
/// parameter through every layer. Absent = today's behavior.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderFill {
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub system_prompt: Option<String>,
    /// The selected profile's model (#584): beats the env model.
    pub profile_model: Option<String>,
    /// The selected profile's persona (#584): beats `TOLE_SYSTEM_PROMPT`.
    pub profile_system_prompt: Option<String>,
    /// The selected profile's name (#584): the scope of recalled skills
    /// (#590).
    pub profile_name: Option<String>,
}

static FILL: OnceLock<ProviderFill> = OnceLock::new();

/// Install the fill (first call wins; later calls are ignored).
pub fn install_fill(fill: ProviderFill) {
    let _ = FILL.set(fill);
}

fn fill() -> ProviderFill {
    FILL.get().cloned().unwrap_or_default()
}

/// The provider config every session-building site must use instead of
/// `OpenAiConfig::from_env()`: identical when no config was installed.
pub fn provider_config() -> Option<OpenAiConfig> {
    let f = fill();
    let mut cfg = resolve_provider(f.base_url.as_deref(), f.model.as_deref(), &real_env).config;
    if let (Some(c), Some(m)) = (cfg.as_mut(), nonblank(f.profile_model)) {
        c.model = m;
    }
    cfg
}

/// The selected profile's persona, for the server faces: above
/// `TOLE_SYSTEM_PROMPT` and the config (#584).
pub fn profile_system_prompt() -> Option<String> {
    nonblank(fill().profile_system_prompt)
}

/// The selected profile's name (`--profile`), `None` without one: the
/// profile scope of the skills a session recalls (#590).
pub fn profile_name() -> Option<String> {
    nonblank(fill().profile_name)
}

static EFFORT: OnceLock<Option<String>> = OnceLock::new();

/// Install the process-wide default reasoning effort (first call wins):
/// the resolved flag > env > config value, set once at startup so every
/// session-building site sees it without a new parameter (#457).
pub fn install_effort(effort: Option<String>) {
    let _ = EFFORT.set(effort);
}

/// The default reasoning effort; a session's `fact/reasoning_effort`
/// register overrides it ([`crate::turn_runner::session_effort`]).
pub fn default_effort() -> Option<String> {
    EFFORT.get().cloned().flatten()
}

static DISCUSSION_TIMEOUT: OnceLock<(u64, String)> = OnceLock::new();

/// Install the resolved discussion request timeout and where it came from
/// (first call wins), set once at startup so the discussion factories and
/// `tole doctor` need no new parameter.
pub fn install_discussion_timeout(e: &Eff<u64>) {
    let _ = DISCUSSION_TIMEOUT.set((e.value, e.describe()));
}

/// The discussion request timeout: the installed value, else the default.
pub fn discussion_timeout() -> std::time::Duration {
    std::time::Duration::from_secs(
        DISCUSSION_TIMEOUT
            .get()
            .map_or(DEFAULT_DISCUSSION_TIMEOUT_SECS, |(n, _)| *n),
    )
}

/// The `tole doctor` line for the discussion request timeout (#786).
pub fn discussion_timeout_line() -> String {
    let (n, src) = DISCUSSION_TIMEOUT
        .get()
        .cloned()
        .unwrap_or((DEFAULT_DISCUSSION_TIMEOUT_SECS, "(default)".to_string()));
    format!("discussions: request timeout {n}s {src}")
}

static CHAT_TIMEOUT: OnceLock<(u64, String)> = OnceLock::new();

/// Install the resolved chat request timeout and where it came from (first
/// call wins), set once at startup so every provider factory and `tole
/// doctor` need no new parameter (#1236).
pub fn install_chat_timeout(e: &Eff<u64>) {
    let _ = CHAT_TIMEOUT.set((e.value, e.describe()));
}

/// The chat and mission request timeout: the installed value, else the default.
pub fn chat_timeout() -> std::time::Duration {
    std::time::Duration::from_secs(
        CHAT_TIMEOUT
            .get()
            .map_or(DEFAULT_CHAT_TIMEOUT_SECS, |(n, _)| *n),
    )
}

/// The `tole doctor` line for the chat request timeout (#1236).
pub fn chat_timeout_line() -> String {
    let (n, src) = CHAT_TIMEOUT
        .get()
        .cloned()
        .unwrap_or((DEFAULT_CHAT_TIMEOUT_SECS, "(default)".to_string()));
    format!("provider: request timeout {n}s {src}")
}

/// The config's `model`, for hosts that need the model name without a
/// full provider (the ACP advertised "current model").
pub fn config_model() -> Option<String> {
    nonblank(fill().model)
}

/// The config's `system_prompt` as the fallback under `TOLE_SYSTEM_PROMPT`
/// for the server faces.
pub fn config_system_prompt() -> Option<String> {
    nonblank(fill().system_prompt)
}

// ------------------------------------------------------------- settings

/// What the command line supplied for the keys applied in this part.
/// `memory` and the mission budgets are `None` for commands without them.
#[derive(Debug, Clone, Default)]
pub struct Flags {
    pub sessions_dir: Option<String>,
    pub workspace: Option<String>,
    pub memory: Option<String>,
    /// `--system` (run/chat).
    pub system: Option<String>,
    pub max_steps: Option<u64>,
    pub max_minutes: Option<u64>,
    pub max_tokens: Option<u64>,
    // ---- security-sensitive keys (3b). Lists: empty = not given.
    /// `--trust` (global).
    pub trust: Vec<String>,
    /// The running subcommand's own `--allow` (each subcommand has one).
    pub allow: Vec<String>,
    /// `--mcp-server` (global; `mcp` feature only).
    pub mcp_server: Vec<String>,
    pub on_pretool: Vec<String>,
    pub on_posttool: Vec<String>,
    pub on_turnend: Vec<String>,
    pub skill: Vec<PathBuf>,
    /// Boolean flags: `true` only when the flag was given.
    pub plan_mode: bool,
    pub no_auto_mcp: bool,
    pub no_skills: bool,
    /// `mission --verify`.
    pub verify: Option<String>,
    /// `mission --verify-timeout` (`None` = not given; the clap default
    /// is applied here, see [`DEFAULT_VERIFY_TIMEOUT_SECS`]).
    pub verify_timeout: Option<u64>,
    /// `--compact-at` (#440).
    pub compact_at: Option<f64>,
    /// `--no-compaction` (#440).
    pub no_compaction: bool,
    /// `--effort` (#457; already validated by the flag parser).
    pub reasoning_effort: Option<String>,
    /// The profile `--profile` selected, already resolved (#584).
    pub profile: Option<crate::profile::Profile>,
}

/// `tole mission --verify-timeout` default.
pub const DEFAULT_VERIFY_TIMEOUT_SECS: u64 = 300;

/// Consecutive capped turns a mission tolerates when the config does not
/// say otherwise (#1239): `mission.turn_cap_trips` is config only, so the
/// default lives here with the other config defaults.
pub const DEFAULT_TURN_CAP_TRIPS: u64 = 3;

/// A resolved list key (`None` = empty in every layer).
pub type ListEff<T> = Option<Eff<Vec<T>>>;

/// The resolved settings: low-risk keys (3a) and security-sensitive keys
/// (3b), all through the SAME precedence functions.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub sessions_dir: Eff<String>,
    pub workspace: Option<Eff<String>>,
    pub memory: Option<Eff<String>>,
    pub system_prompt: Option<Eff<String>>,
    pub provider: ProviderResolution,
    pub max_steps: Option<Eff<u64>>,
    pub max_minutes: Option<Eff<u64>>,
    pub max_tokens: Option<Eff<u64>>,
    /// `--trust` / `TOLE_TRUST` / config `trust` (preset NAMES, unexpanded).
    pub trust: ListEff<String>,
    pub allow: ListEff<String>,
    pub mcp_server: ListEff<String>,
    pub on_pretool: ListEff<String>,
    pub on_posttool: ListEff<String>,
    pub on_turnend: ListEff<String>,
    pub skill: ListEff<PathBuf>,
    pub plan_mode: Eff<bool>,
    pub no_auto_mcp: Eff<bool>,
    pub no_skills: Eff<bool>,
    pub verify: Option<Eff<String>>,
    pub verify_timeout: Eff<u64>,
    /// Config `mission.turn_cap_trips` (#1239); no flag, no env:
    /// the owner's patience for capped turns in a row [default 3].
    pub turn_cap_trips: Eff<u64>,
    /// `TOLE_CONTEXT_WINDOW` > config `context_window` (#440); `None` =
    /// detect from `/models`.
    pub context_window: Option<Eff<u64>>,
    /// `--compact-at` > config > [`tole_core::compaction::Policy::DEFAULT_AT`].
    pub compact_at: Eff<f64>,
    pub no_compaction: Eff<bool>,
    /// `TOLE_DISCUSSION_TIMEOUT_SECS` > user config
    /// `[discussions] request_timeout_secs` > 120 (#786). The project layer
    /// is not a source. An invalid env value is skipped here and reported by
    /// [`Settings::discussion_timeout_error`].
    pub request_timeout: Eff<u64>,
    /// The env value of `request_timeout` when it is not a valid number in
    /// range, as typed.
    pub request_timeout_env_invalid: Option<String>,
    /// `TOLE_REQUEST_TIMEOUT_SECS` > user config `[provider]
    /// request_timeout_secs` > 900 (#1236): the chat and mission request
    /// timeout. The project layer is not a source. An invalid env value is
    /// skipped here and reported by [`Settings::chat_timeout_error`].
    pub chat_timeout: Eff<u64>,
    /// The env value of `chat_timeout` when it is not a valid number in
    /// range, as typed.
    pub chat_timeout_env_invalid: Option<String>,
    /// `--effort` > `TOLE_REASONING_EFFORT` > config `reasoning_effort`
    /// (#457), canonical lowercase; `None` = not sent. An invalid ENV value
    /// is kept as typed so [`Settings::effort_error`] can name it.
    pub reasoning_effort: Option<Eff<String>>,
    /// `--review-gate` / `TOLE_REVIEW_GATE` > config `review_gate` (#534);
    /// `None` = the built-in default (`block`). The flag reaches here as
    /// the env var `main` exports it to.
    pub review_gate: Option<Eff<String>>,
    /// TUI theme name (#463): `TOLE_THEME` > user config `tui.theme` >
    /// `NO_COLOR` (-> `mono`) > `default`. The project config is not a
    /// source (see [`crate::config::layered`]).
    pub tui_theme: Eff<String>,
    /// Per-role color overrides from the user config's `tui.colors`.
    pub tui_colors: Option<Eff<BTreeMap<String, String>>>,
    /// Key bindings from the user config's `tui.keys` (#463): action ->
    /// key specs. No env var; the project config is not a source.
    pub tui_keys: Option<Eff<BTreeMap<String, Vec<String>>>>,
    /// The memory loop's uteke room from the selected profile (#584);
    /// `TOLE_MEMORY_NAMESPACE` (a child's mailbox) still wins over it.
    pub memory_room: Option<Eff<String>>,
}

impl Settings {
    /// The startup error for an invalid `reasoning_effort` (the flag and the
    /// config file are validated when parsed; only the env needs this).
    pub fn effort_error(&self) -> Option<String> {
        let e = self.reasoning_effort.as_ref()?;
        let err = tole_core::openai::parse_reasoning_effort(&e.value).err()?;
        Some(format!("{} {err}", e.env.unwrap_or(REASONING_EFFORT_ENV)))
    }

    /// The startup error for an invalid `TOLE_DISCUSSION_TIMEOUT_SECS`
    /// (non-numeric, 0 or out of range): never silently ignored (#786).
    pub fn discussion_timeout_error(&self) -> Option<String> {
        let v = self.request_timeout_env_invalid.as_ref()?;
        Some(format!(
            "{DISCUSSION_TIMEOUT_ENV} must be {}, got {v:?}",
            discussion_timeout_env_bounds()
        ))
    }

    /// The startup error for an invalid `TOLE_REQUEST_TIMEOUT_SECS`
    /// (non-numeric, 0 or out of range): never silently ignored (#1236).
    pub fn chat_timeout_error(&self) -> Option<String> {
        let v = self.chat_timeout_env_invalid.as_ref()?;
        Some(format!(
            "{CHAT_TIMEOUT_ENV} must be {}, got {v:?}",
            chat_timeout_bounds()
        ))
    }

    /// THE resolution: startup and `config check` both call this. `cfg` is
    /// the LAYERED config ([`crate::config::layered`]); a value it took
    /// from the user layer is reported as [`Source::UserConfig`].
    pub fn resolve(flags: &Flags, cfg: &Config, env: &dyn Fn(&str) -> Option<String>) -> Settings {
        let mut s = Self::resolve_layered(flags, cfg, env);
        s.mark_user_keys(&cfg.user_keys);
        s
    }

    fn resolve_layered(
        flags: &Flags,
        cfg: &Config,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Settings {
        let (sd, sd_src) = resolve_or(
            flags.sessions_dir.clone(),
            None,
            nonblank(cfg.sessions_dir.clone()),
            DEFAULT_SESSIONS_DIR.to_string(),
        );
        let mission = cfg.mission.clone().unwrap_or_default();
        let num =
            |flag: Option<u64>, c: Option<u64>| resolve(flag, None, c).map(|(v, s)| Eff::new(v, s));
        let list = |flag: &[String], c: &Option<Vec<String>>| {
            resolve_list(flag, &[], c.as_deref()).map(|(v, s)| Eff::new(v, s))
        };
        let boolean = |flag: bool, c: Option<bool>| {
            let (v, s) = resolve_bool(flag, c);
            Eff::new(v, s)
        };
        // The profile layer (#584): a value the selected profile sets takes
        // the flag's slot when the flag is absent, then is relabeled.
        let prof = flags.profile.as_ref();
        let profiled = |flag: Option<String>, p: Option<String>| match flag {
            Some(f) => (Some(f), false),
            None => {
                let p = nonblank(p);
                let from = p.is_some();
                (p, from)
            }
        };
        let relabel = |e: Option<Eff<String>>, from_profile: bool| {
            e.map(|mut e| {
                if from_profile && e.source == Source::Flag {
                    e.source = Source::Profile;
                }
                e
            })
        };
        let (system_flag, system_from_profile) = profiled(
            flags.system.clone(),
            prof.and_then(|p| p.system_prompt.clone()),
        );
        // A delegated child (#585) gets exactly the allow patterns and trust
        // presets its parent passed as flags (parent ∩ profile): never the
        // profile's, the config's or the environment's, which could be wider.
        let delegated = tole_core::child_env::delegation(env).is_some();
        let (allow_flag, allow_source) = match prof {
            _ if delegated => (flags.allow.clone(), Source::Flag),
            // #1493: CLI `--allow` patterns EXTEND the profile's allow list
            // instead of replacing it — profile entries first, flag extras
            // after, deduped — so a short `--allow` list cannot silently
            // drop what the profile allows (headless missions stalled on
            // `ApprovalRequired` for tools the user config allowed).
            Some(p) if !p.allow.is_empty() => {
                let mut merged = p.allow.clone();
                merged.extend(flags.allow.iter().filter(|f| !p.allow.contains(f)).cloned());
                let src = if flags.allow.is_empty() {
                    Source::Profile
                } else {
                    Source::Flag
                };
                (merged, src)
            }
            _ => (flags.allow.clone(), Source::Flag),
        };
        let (skill_flag, skill_source) = match prof {
            Some(p) if flags.skill.is_empty() && !p.skills.is_empty() => {
                (p.skills.clone(), Source::Profile)
            }
            _ => (flags.skill.clone(), Source::Flag),
        };
        let mut provider = resolve_provider(cfg.base_url.as_deref(), cfg.model.as_deref(), env);
        if let Some(m) = prof.and_then(|p| nonblank(p.model.clone())) {
            if let Some(c) = provider.config.as_mut() {
                c.model = m.clone();
            }
            provider.model = Some(Eff::new(m, Source::Profile));
        }
        let env_trust = env("TOLE_TRUST")
            .map(|v| split_env_list(&v))
            .unwrap_or_default();
        // `TOLE_DISCUSSION_TIMEOUT_SECS` (#786): a valid value, or the typed
        // text of an invalid one (blank counts as unset), for the startup error.
        let env_timeout: (Option<u64>, Option<String>) = match nonblank(env(DISCUSSION_TIMEOUT_ENV))
        {
            None => (None, None),
            Some(v) => match v.trim().parse::<u64>() {
                Ok(n) if discussion_timeout_env_in_range(n) => (Some(n), None),
                _ => (None, Some(v)),
            },
        };
        // `TOLE_REQUEST_TIMEOUT_SECS` (#1236): same shape as the discussion one.
        let env_chat_timeout: (Option<u64>, Option<String>) = match nonblank(env(CHAT_TIMEOUT_ENV))
        {
            None => (None, None),
            Some(v) => match v.trim().parse::<u64>() {
                Ok(n) if chat_timeout_in_range(n) => (Some(n), None),
                _ => (None, Some(v)),
            },
        };
        // `TOLE_SKILL` (#434): skill files separated like `PATH` entries.
        let env_skill: Vec<PathBuf> = env(SKILL_ENV)
            .map(|v| {
                std::env::split_paths(&v)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Settings {
            sessions_dir: Eff::new(sd, sd_src),
            workspace: resolve_string(flags.workspace.clone(), None, cfg.workspace.clone())
                .map(|(v, s)| Eff::new(v, s)),
            memory: resolve_string(
                nonblank(flags.memory.clone()),
                env("TOLE_MEMORY"),
                cfg.memory.clone(),
            )
            .map(|(v, s)| Eff::from_pair((v.trim().to_string(), s), "TOLE_MEMORY")),
            system_prompt: relabel(
                resolve_string(
                    // `--system ""` stays an explicit (empty) prompt, as before.
                    system_flag,
                    env("TOLE_SYSTEM_PROMPT"),
                    cfg.system_prompt.clone(),
                )
                .map(|p| Eff::from_pair(p, "TOLE_SYSTEM_PROMPT")),
                system_from_profile,
            ),
            provider,
            max_steps: num(flags.max_steps, mission.max_steps),
            max_minutes: num(flags.max_minutes, mission.max_minutes),
            max_tokens: num(flags.max_tokens, mission.max_tokens),
            trust: if delegated {
                resolve_list(&flags.trust, &[], None).map(|p| Eff::from_pair(p, "TOLE_TRUST"))
            } else {
                resolve_list(&flags.trust, &env_trust, cfg.trust.as_deref())
                    .map(|p| Eff::from_pair(p, "TOLE_TRUST"))
            },
            allow: list(&allow_flag, if delegated { &None } else { &cfg.allow }).map(|mut e| {
                if e.source == Source::Flag {
                    e.source = allow_source;
                }
                e
            }),
            mcp_server: list(&flags.mcp_server, &cfg.mcp_server),
            on_pretool: list(&flags.on_pretool, &cfg.on_pretool),
            on_posttool: list(&flags.on_posttool, &cfg.on_posttool),
            on_turnend: list(&flags.on_turnend, &cfg.on_turnend),
            skill: {
                let cfg_skill: Option<Vec<PathBuf>> = cfg
                    .skill
                    .as_ref()
                    .map(|v| v.iter().map(PathBuf::from).collect());
                resolve_list(&skill_flag, &env_skill, cfg_skill.as_deref()).map(|p| {
                    let mut e = Eff::from_pair(p, SKILL_ENV);
                    if e.source == Source::Flag {
                        e.source = skill_source;
                    }
                    e
                })
            },
            plan_mode: boolean(flags.plan_mode, cfg.plan_mode),
            no_auto_mcp: boolean(flags.no_auto_mcp, cfg.no_auto_mcp),
            no_skills: boolean(flags.no_skills, cfg.no_skills),
            verify: resolve_string(flags.verify.clone(), None, mission.verify.clone())
                .map(|(v, s)| Eff::new(v, s)),
            verify_timeout: {
                let (v, s) = resolve_or(
                    flags.verify_timeout,
                    None,
                    mission.verify_timeout,
                    DEFAULT_VERIFY_TIMEOUT_SECS,
                );
                Eff::new(v, s)
            },
            turn_cap_trips: {
                let (v, s) = resolve_or(None, None, mission.turn_cap_trips, DEFAULT_TURN_CAP_TRIPS);
                Eff::new(v, s)
            },
            context_window: resolve(
                None,
                env(CONTEXT_WINDOW_ENV)
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .filter(|n| *n > 0),
                cfg.context_window,
            )
            .map(|p| Eff::from_pair(p, CONTEXT_WINDOW_ENV)),
            compact_at: {
                let (v, s) = resolve_or(
                    flags.compact_at,
                    None,
                    cfg.compact_at,
                    tole_core::compaction::Policy::DEFAULT_AT,
                );
                Eff::new(v, s)
            },
            no_compaction: boolean(flags.no_compaction, cfg.no_compaction),
            request_timeout: {
                let (v, s) = resolve_or(
                    None,
                    env_timeout.0,
                    cfg.discussions
                        .as_ref()
                        .and_then(|d| d.request_timeout_secs),
                    DEFAULT_DISCUSSION_TIMEOUT_SECS,
                );
                Eff::from_pair((v, s), DISCUSSION_TIMEOUT_ENV)
            },
            request_timeout_env_invalid: env_timeout.1,
            chat_timeout: {
                let (v, s) = resolve_or(
                    None,
                    env_chat_timeout.0,
                    cfg.provider.as_ref().and_then(|p| p.request_timeout_secs),
                    DEFAULT_CHAT_TIMEOUT_SECS,
                );
                Eff::from_pair((v, s), CHAT_TIMEOUT_ENV)
            },
            chat_timeout_env_invalid: env_chat_timeout.1,
            reasoning_effort: resolve_string(
                flags.reasoning_effort.clone(),
                env(REASONING_EFFORT_ENV),
                cfg.reasoning_effort.clone(),
            )
            .map(|(v, s)| {
                let canonical = tole_core::openai::parse_reasoning_effort(&v).unwrap_or(v);
                Eff::from_pair((canonical, s), REASONING_EFFORT_ENV)
            }),
            review_gate: resolve_string(None, env(REVIEW_GATE_ENV), cfg.review_gate.clone())
                .map(|(v, s)| Eff::from_pair((v.trim().to_ascii_lowercase(), s), REVIEW_GATE_ENV)),
            tui_theme: match resolve_string(
                None,
                env(THEME_ENV),
                cfg.tui.as_ref().and_then(|t| t.theme.clone()),
            ) {
                Some(p) => Eff::from_pair((p.0.trim().to_string(), p.1), THEME_ENV),
                // The no-color.org rule: set AND non-empty (not trimmed).
                None if env(NO_COLOR_ENV).is_some_and(|v| !v.is_empty()) => {
                    Eff::env("mono".to_string(), NO_COLOR_ENV)
                }
                None => Eff::new("default".to_string(), Source::Default),
            },
            tui_colors: cfg
                .tui
                .as_ref()
                .and_then(|t| t.colors.clone())
                .filter(|c| !c.is_empty())
                .map(|c| Eff::new(c, Source::Config)),
            tui_keys: cfg
                .tui
                .as_ref()
                .and_then(|t| t.keys.as_ref())
                .filter(|k| !k.is_empty())
                .map(|k| {
                    let k = k.iter().map(|(a, v)| (a.clone(), v.to_vec())).collect();
                    Eff::new(k, Source::Config)
                }),
            memory_room: prof.map(|p| Eff::new(p.memory_room.clone(), Source::Profile)),
        }
    }

    /// Relabel `Source::Config` as `Source::UserConfig` for the keys the
    /// user layer supplied.
    fn mark_user_keys(&mut self, user: &std::collections::BTreeSet<&'static str>) {
        fn one<T>(e: &mut Eff<T>, key: &str, user: &std::collections::BTreeSet<&'static str>) {
            if e.source == Source::Config && user.contains(key) {
                e.source = Source::UserConfig;
            }
        }
        fn opt<T>(
            e: &mut Option<Eff<T>>,
            key: &str,
            user: &std::collections::BTreeSet<&'static str>,
        ) {
            if let Some(e) = e {
                one(e, key, user);
            }
        }
        one(&mut self.sessions_dir, "sessions_dir", user);
        opt(&mut self.workspace, "workspace", user);
        opt(&mut self.memory, "memory", user);
        opt(&mut self.system_prompt, "system_prompt", user);
        opt(&mut self.provider.base_url, "base_url", user);
        opt(&mut self.provider.model, "model", user);
        opt(&mut self.max_steps, "mission.max_steps", user);
        opt(&mut self.max_minutes, "mission.max_minutes", user);
        opt(&mut self.max_tokens, "mission.max_tokens", user);
        opt(&mut self.trust, "trust", user);
        opt(&mut self.allow, "allow", user);
        opt(&mut self.mcp_server, "mcp_server", user);
        opt(&mut self.on_pretool, "on_pretool", user);
        opt(&mut self.on_posttool, "on_posttool", user);
        opt(&mut self.on_turnend, "on_turnend", user);
        opt(&mut self.skill, "skill", user);
        one(&mut self.plan_mode, "plan_mode", user);
        one(&mut self.no_auto_mcp, "no_auto_mcp", user);
        one(&mut self.no_skills, "no_skills", user);
        opt(&mut self.verify, "mission.verify", user);
        one(&mut self.verify_timeout, "mission.verify_timeout", user);
        one(&mut self.turn_cap_trips, "mission.turn_cap_trips", user);
        opt(&mut self.context_window, "context_window", user);
        one(&mut self.compact_at, "compact_at", user);
        one(&mut self.no_compaction, "no_compaction", user);
        one(
            &mut self.request_timeout,
            "discussions.request_timeout_secs",
            user,
        );
        one(
            &mut self.chat_timeout,
            "provider.request_timeout_secs",
            user,
        );
        opt(&mut self.reasoning_effort, "reasoning_effort", user);
        opt(&mut self.review_gate, "review_gate", user);
        one(&mut self.tui_theme, "tui.theme", user);
        opt(&mut self.tui_colors, "tui.colors", user);
        opt(&mut self.tui_keys, "tui.keys", user);
    }

    /// The theme the TUI will use and the one-line note when the configured
    /// theme was refused (#463). An invalid theme name or color never aborts:
    /// the result is the `default` theme plus a note naming the key and the
    /// problem.
    #[cfg(feature = "tui")]
    pub fn theme(&self) -> (tole_tui::Theme, Option<String>) {
        match self.try_theme() {
            Ok(t) => (t, None),
            Err(e) => (
                tole_tui::Theme::default(),
                Some(format!("theme: {e}; using the default theme")),
            ),
        }
    }

    /// The key bindings the TUI will use and the one-line note when the
    /// configured keymap was refused (#463). Like the theme, an invalid
    /// keymap never aborts: the WHOLE keymap falls back to the default.
    #[cfg(feature = "tui")]
    pub fn keymap(&self) -> (tole_tui::Keymap, Option<String>) {
        match self.try_keymap() {
            Ok(k) => (k, None),
            Err(e) => (
                tole_tui::Keymap::default(),
                Some(format!("keys: {e}; using the default keys")),
            ),
        }
    }

    #[cfg(feature = "tui")]
    fn try_keymap(&self) -> Result<tole_tui::Keymap, String> {
        let over: Vec<(String, Vec<String>)> = self.tui_keys.as_ref().map_or_else(Vec::new, |k| {
            k.value
                .iter()
                .map(|(a, v)| (a.clone(), v.clone()))
                .collect()
        });
        tole_tui::Keymap::from_overrides(&over)
    }

    #[cfg(feature = "tui")]
    fn try_theme(&self) -> Result<tole_tui::Theme, String> {
        let key = match (self.tui_theme.source, self.tui_theme.env) {
            (Source::Env, Some(name)) => name,
            _ => "tui.theme",
        };
        let name = &self.tui_theme.value;
        let mut theme = tole_tui::Theme::named(name).ok_or_else(|| {
            format!(
                "{key} = {name:?} is not a theme (built-in: {})",
                tole_tui::BUILTIN_THEMES.join(", ")
            )
        })?;
        if let Some(colors) = &self.tui_colors {
            for (role, spec) in &colors.value {
                theme
                    .set_role(role, spec)
                    .map_err(|e| format!("tui.colors: {e}"))?;
            }
        }
        Ok(theme)
    }

    /// The fill to install for the deep server faces: ONLY the config's own
    /// values (the faces still apply env first).
    pub fn fill_from(cfg: &Config) -> ProviderFill {
        ProviderFill {
            base_url: nonblank(cfg.base_url.clone()),
            model: nonblank(cfg.model.clone()),
            system_prompt: nonblank(cfg.system_prompt.clone()),
            profile_model: None,
            profile_system_prompt: None,
            profile_name: None,
        }
    }

    /// [`Settings::fill_from`] plus the selected profile's model and
    /// persona (#584), which the server faces apply above the env.
    pub fn fill_with_profile(
        cfg: &Config,
        profile: Option<&crate::profile::Profile>,
    ) -> ProviderFill {
        let mut f = Self::fill_from(cfg);
        if let Some(p) = profile {
            f.profile_model = nonblank(p.model.clone());
            f.profile_system_prompt = nonblank(p.system_prompt.clone());
            f.profile_name = nonblank(Some(p.name.clone()));
        }
        f
    }
}

// ---------------------------------------------------------- check output

const PROMPT_DISPLAY_CHARS: usize = 80;

fn show_str(s: &str) -> String {
    format!("{s:?}")
}

fn show_prompt(p: &str) -> String {
    let total = p.chars().count();
    if total > PROMPT_DISPLAY_CHARS {
        let head: String = p.chars().take(PROMPT_DISPLAY_CHARS).collect();
        format!("{}… ({total} chars)", show_str(&head))
    } else {
        show_str(p)
    }
}

/// Tail of a boolean key's `config check` line: a config value can only be
/// raised by a flag, never lowered.
const BOOL_NOTE: &str = "  (flags can only turn this on; --no-config drops the config files)";

/// Per-key suffixes for `tole config check`: every key shows the effective
/// value + its source. Keys are the names [`crate::config::render_with`]
/// uses.
pub fn annotations(s: &Settings) -> BTreeMap<&'static str, String> {
    let mut m = BTreeMap::new();
    let eff = |e: &Option<Eff<String>>, show: &dyn Fn(&str) -> String| match e {
        Some(e) => format!("  effective: {}  {}", show(&e.value), e.describe()),
        None => "  effective: (unset)".to_string(),
    };
    let num = |e: &Option<Eff<u64>>| match e {
        Some(e) => format!("  effective: {}  {}", e.value, e.describe()),
        None => "  effective: (budget tier default)".to_string(),
    };
    let list = |e: &ListEff<String>| match e {
        Some(e) => format!("  effective: {}  {}", show_list(&e.value), e.describe()),
        None => "  effective: (none)".to_string(),
    };
    let boolean = |e: &Eff<bool>| format!("  effective: {}  {}{BOOL_NOTE}", e.value, e.describe());
    m.insert("model", eff(&s.provider.model, &show_str));
    m.insert("base_url", eff(&s.provider.base_url, &show_str));
    m.insert(
        "sessions_dir",
        format!(
            "  effective: {}  {}",
            show_str(&s.sessions_dir.value),
            s.sessions_dir.describe()
        ),
    );
    m.insert("workspace", eff(&s.workspace, &show_str));
    #[cfg(feature = "shell-tools")]
    m.insert("memory", eff(&s.memory, &show_str));
    #[cfg(not(feature = "shell-tools"))]
    m.insert("memory", NEEDS_SHELL_TOOLS.to_string());
    m.insert("system_prompt", eff(&s.system_prompt, &show_prompt));
    m.insert("mission.max_steps", num(&s.max_steps));
    m.insert("mission.max_minutes", num(&s.max_minutes));
    m.insert("mission.max_tokens", num(&s.max_tokens));
    m.insert("plan_mode", boolean(&s.plan_mode));
    m.insert("trust", list(&s.trust));
    m.insert("allow", list(&s.allow));
    #[cfg(feature = "mcp")]
    {
        m.insert("mcp_server", list(&s.mcp_server));
        m.insert("no_auto_mcp", boolean(&s.no_auto_mcp));
    }
    #[cfg(not(feature = "mcp"))]
    for k in ["mcp_server", "no_auto_mcp"] {
        m.insert(k, NEEDS_MCP.to_string());
    }
    #[cfg(feature = "shell-tools")]
    {
        m.insert("on_pretool", list(&s.on_pretool));
        m.insert("on_posttool", list(&s.on_posttool));
        m.insert("on_turnend", list(&s.on_turnend));
    }
    #[cfg(not(feature = "shell-tools"))]
    for k in ["on_pretool", "on_posttool", "on_turnend"] {
        m.insert(k, NEEDS_SHELL_TOOLS.to_string());
    }
    m.insert(
        "skill",
        match &s.skill {
            Some(e) => {
                let shown: Vec<String> = e.value.iter().map(|p| p.display().to_string()).collect();
                format!("  effective: {}  {}", show_list(&shown), e.describe())
            }
            None => "  effective: (none)".to_string(),
        },
    );
    m.insert("no_skills", boolean(&s.no_skills));
    m.insert("mission.verify", eff(&s.verify, &show_str));
    m.insert(
        "context_window",
        match &s.context_window {
            Some(e) => format!("  effective: {}  {}", e.value, e.describe()),
            None => "  effective: (detected from /models)".to_string(),
        },
    );
    m.insert(
        "compact_at",
        format!(
            "  effective: {}  {}",
            s.compact_at.value,
            s.compact_at.describe()
        ),
    );
    m.insert("no_compaction", boolean(&s.no_compaction));
    m.insert(
        "reasoning_effort",
        match (&s.reasoning_effort, s.effort_error()) {
            (_, Some(err)) => format!("  INVALID: {err}"),
            (e, None) => eff(e, &show_str),
        },
    );
    m.insert(
        "discussions.request_timeout_secs",
        match s.discussion_timeout_error() {
            Some(err) => format!("  INVALID: {err}"),
            None => format!(
                "  effective: {}  {}",
                s.request_timeout.value,
                s.request_timeout.describe()
            ),
        },
    );
    m.insert(
        "provider.request_timeout_secs",
        match s.chat_timeout_error() {
            Some(err) => format!("  INVALID: {err}"),
            None => format!(
                "  effective: {}  {}",
                s.chat_timeout.value,
                s.chat_timeout.describe()
            ),
        },
    );
    m.insert("review_gate", eff(&s.review_gate, &show_str));
    let theme_problem = |what: &str| -> Option<String> {
        #[cfg(feature = "tui")]
        if let Err(e) = s.try_theme() {
            // Name the key the problem is about; one problem is reported.
            if e.starts_with(what) {
                return Some(e);
            }
        }
        let _ = what;
        None
    };
    m.insert(
        "tui.theme",
        match theme_problem("tui.theme").or_else(|| theme_problem(THEME_ENV)) {
            Some(e) => format!("  INVALID: {e}; the default theme is used"),
            None => format!(
                "  effective: {}  {}",
                show_str(&s.tui_theme.value),
                s.tui_theme.describe()
            ),
        },
    );
    m.insert(
        "tui.colors",
        match (&s.tui_colors, theme_problem("tui.colors")) {
            (_, Some(e)) => format!("  INVALID: {e}; the default theme is used"),
            (Some(c), None) => format!(
                "  effective: {} override(s)  {}",
                c.value.len(),
                c.describe()
            ),
            (None, None) => "  effective: (none)".to_string(),
        },
    );
    m.insert(
        "tui.keys",
        match (&s.tui_keys, keys_problem(s)) {
            (_, Some(e)) => format!("  INVALID: {e}; the default keys are used"),
            (Some(k), None) => format!(
                "  effective: {} action(s) rebound, the rest default  {}",
                k.value.len(),
                k.describe()
            ),
            (None, None) => "  effective: (default keys)".to_string(),
        },
    );
    // A build without the TUI cannot validate a theme or keymap and does not
    // use them: say so instead of reporting an effective value or a verdict.
    #[cfg(not(feature = "tui"))]
    for k in ["tui.theme", "tui.colors", "tui.keys"] {
        m.insert(k, NEEDS_TUI.to_string());
    }
    m.insert(
        "mission.verify_timeout",
        format!(
            "  effective: {}  {}",
            s.verify_timeout.value,
            s.verify_timeout.describe()
        ),
    );
    m.insert(
        "mission.turn_cap_trips",
        format!(
            "  effective: {}  {}",
            s.turn_cap_trips.value,
            s.turn_cap_trips.describe()
        ),
    );
    m
}

/// The problem with the configured keymap, if any (always `None` in a build
/// without the TUI, which cannot validate it).
fn keys_problem(s: &Settings) -> Option<String> {
    #[cfg(feature = "tui")]
    return s.try_keymap().err();
    #[cfg(not(feature = "tui"))]
    {
        let _ = s;
        None
    }
}

#[cfg(not(feature = "shell-tools"))]
const NEEDS_SHELL_TOOLS: &str =
    "  (not supported by this build: needs the shell-tools feature; startup refuses it)";
#[cfg(not(feature = "tui"))]
const NEEDS_TUI: &str =
    "  (not validated: this build has no TUI, so the theme and keys are not used; the file is checked only for its TOML shape)";
#[cfg(not(feature = "mcp"))]
const NEEDS_MCP: &str =
    "  (not supported by this build: needs the mcp feature; startup refuses it)";

fn show_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|i| show_str(i)).collect();
    format!("[{}]", inner.join(", "))
}

/// The first config key this BUILD cannot honor, as a loud startup error
/// message (never a silent ignore). `mcp` / `shell_tools` are the build's
/// features, injected so every combination is unit-testable.
pub fn unsupported_keys(cfg: &Config, mcp: bool, shell_tools: bool) -> Option<String> {
    let need = |key: &str, feature: &str| {
        let layer = if cfg.user_keys.contains(key) {
            "user"
        } else {
            "project"
        };
        Some(format!(
            "{layer} config key `{key}` needs the `{feature}` feature, which this build of \
             tole lacks (remove the key, or use --no-config to ignore the config files)"
        ))
    };
    if !mcp {
        if cfg.mcp_server.is_some() {
            return need("mcp_server", "mcp");
        }
        if cfg.no_auto_mcp.is_some() {
            return need("no_auto_mcp", "mcp");
        }
    }
    if !shell_tools {
        for (key, set) in [
            ("on_pretool", cfg.on_pretool.is_some()),
            ("on_posttool", cfg.on_posttool.is_some()),
            ("on_turnend", cfg.on_turnend.is_some()),
            ("memory", cfg.memory.is_some()),
        ] {
            if set {
                return need(key, "shell-tools");
            }
        }
    }
    None
}

/// `tole config check`: validate + render both layers with effective
/// values. Runs the same [`Settings::resolve`] as startup.
pub fn check(
    cwd: &Path,
    explicit: Option<&Path>,
    user: Option<&Path>,
    flags: &Flags,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, ConfigError> {
    crate::config::check(cwd, explicit, user, &|cfg| {
        annotations(&Settings::resolve(flags, cfg, env))
    })
}

// --------------------------------------------------------------- startup

/// A config that passed the gate and validation.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// Canonical path shown to the user.
    pub shown: PathBuf,
    pub config: Config,
}

/// The startup IO: real stderr/stdin, but a question is only ever asked
/// when `allow_prompt` (the command is interactive and its stdin is not
/// the prompt/protocol channel).
pub struct StartupIo {
    pub allow_prompt: bool,
    /// Drop the informational `using ... config` lines (warnings and errors
    /// still go to stderr). For a command an OS cron launches (#863).
    quiet_inform: bool,
    inner: StdIo,
}

impl StartupIo {
    pub fn new(allow_prompt: bool) -> Self {
        StartupIo {
            allow_prompt,
            quiet_inform: false,
            inner: StdIo,
        }
    }

    /// The same io without the informational lines when `quiet` is true.
    pub fn quiet_inform(mut self, quiet: bool) -> Self {
        self.quiet_inform = quiet;
        self
    }
}

impl ConfigTrustIo for StartupIo {
    fn is_interactive(&self) -> bool {
        self.allow_prompt && self.inner.is_interactive()
    }
    fn inform(&mut self, text: &str) {
        if !self.quiet_inform {
            self.inner.inform(text)
        }
    }
    fn warn(&mut self, text: &str) {
        self.inner.warn(text)
    }
    fn confirm(&mut self, prompt_text: &str) -> bool {
        self.inner.confirm(prompt_text)
    }
}

/// Discover, gate and parse the project config. `Ok(None)` when there is
/// no config (nothing is read, printed or looked up — in particular the
/// trust store location is not even resolved). The GATE'S vetted bytes are
/// parsed — the file is never re-read after vetting. On success one
/// `tole: using config <path>` line goes to `io.inform` (stderr).
pub fn load_project_config(
    cwd: &Path,
    explicit: Option<&Path>,
    store_path: &dyn Fn() -> Result<PathBuf>,
    io: &mut dyn ConfigTrustIo,
) -> Result<Option<Loaded>> {
    if crate::config::discover(cwd, explicit).is_none() {
        return Ok(None);
    }
    let (subject, origin) = Subject::resolve(cwd, explicit)?;
    let store = match origin {
        Origin::Discovered => store_path()?,
        Origin::Explicit => PathBuf::new(),
    };
    let outcome = config_trust::gate(&subject, origin, &store, io)?;
    let shown = subject.shown();
    let config = crate::config::parse(&outcome.content, &shown).map_err(|e| anyhow!("{e}"))?;
    if config.tui.is_some() {
        io.warn(&crate::config::tui_ignored_warning(
            &config_trust::sanitize(&shown.display().to_string()),
        ));
    }
    if config.profiles.is_some() {
        io.warn(&crate::config::profiles_ignored_warning(
            &config_trust::sanitize(&shown.display().to_string()),
        ));
    }
    if config.redaction_allowlist.is_some() {
        io.warn(&crate::config::redaction_allowlist_ignored_warning(
            &config_trust::sanitize(&shown.display().to_string()),
        ));
    }
    if config.hooks.is_some() {
        io.warn(&crate::config::hooks_ignored_warning(
            &config_trust::sanitize(&shown.display().to_string()),
        ));
    }
    if config.webhook_out.is_some() {
        io.warn(&crate::config::webhook_out_ignored_warning(
            &config_trust::sanitize(&shown.display().to_string()),
        ));
    }
    if let Some(w) = crate::routing::project_warning(
        &config,
        &config_trust::sanitize(&shown.display().to_string()),
    ) {
        io.warn(&w);
    }
    io.inform(&format!(
        "tole: using config {}",
        config_trust::sanitize(&shown.display().to_string())
    ));
    Ok(Some(Loaded { shown, config }))
}

/// Load the user config (#433) when the file exists. No trust gate: it
/// lives outside any repository, in the same trust domain as the binary
/// and the config trust store. It is still bounded and validated like a
/// project config (secret-like keys, trust presets, unknown keys). On
/// success one `tole: using user config <path>` line goes to `io.inform`.
pub fn load_user_config(path: Option<&Path>, io: &mut dyn ConfigTrustIo) -> Result<Option<Loaded>> {
    let Some(path) = path else {
        return Ok(None);
    };
    // `Path::exists` reads an I/O error (permission denied, a parent that is
    // not a directory) as "not there": the owner's policy would silently
    // vanish (#864). Only a path that is really absent is "no user config".
    match crate::config::user_config_present(path) {
        Ok(true) => {}
        Ok(false) => return Ok(None),
        Err(m) => return Err(anyhow!("{m}")),
    }
    let config = crate::config::load(path).map_err(|e| anyhow!("{e}"))?;
    let shown = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    io.inform(&format!(
        "tole: using user config {}",
        crate::config::one_line_path(&shown)
    ));
    Ok(Some(Loaded { shown, config }))
}

/// What decides whether an absent user config is announced (#864).
#[derive(Debug, Clone, Copy)]
pub struct AbsentCtx {
    /// `CODECORA_HOME` is set to something (the owner's override, or not).
    pub root_overridden: bool,
    /// A session started this process (`child_env::under_session`).
    pub under_session: bool,
    /// The subcommand is never attended (`serve`, `acp`, `mcp`).
    pub unattended_command: bool,
}

/// The one-line notice for a user config that is not there, or `None` when
/// saying nothing is right: an owner on the default path with no config chose
/// the defaults, and an OS cron mails stderr. The notice is for the unusual
/// cases, where "no file" may be a wrong directory rather than a choice:
/// the data directory cannot be resolved (`path` is `None`), the root comes
/// from `CODECORA_HOME`, a session started this process, or the face is
/// unattended. The absent case only; a file that exists is announced by
/// [`load_user_config`].
pub fn absent_user_config_notice(path: Option<&Path>, ctx: &AbsentCtx) -> Option<String> {
    const TAIL: &str = "(sandbox, approvals and secret release use their defaults)";
    let Some(path) = path else {
        return Some(format!(
            "tole: cannot resolve the tole data directory (HOME is unset or CODECORA_HOME is \
             relative): no user config is read; the defaults apply {TAIL}"
        ));
    };
    (ctx.root_overridden || ctx.under_session || ctx.unattended_command).then(|| {
        format!(
            "tole: no user config at {}; the defaults apply {TAIL}",
            crate::config::one_line_path(path)
        )
    })
}
