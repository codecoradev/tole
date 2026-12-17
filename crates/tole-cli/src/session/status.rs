//! Session status snapshot (#458): one source for "what is this session
//! running on and how full is it" — model, reasoning effort, context used
//! vs. window, token totals, compactions. A pure function of storage, the
//! resolved settings and an injected [`WindowSource`] (no network here).

use crate::compaction_host::{CompactionSettings, ModelsCatalog, WindowSource};
use tole_core::compaction;
use tole_core::storage::Storage;

#[derive(Debug, Clone, PartialEq)]
pub struct SessionStatus {
    /// Pinned `fact/model`, else the configured model; `None` = neither.
    pub model: Option<String>,
    /// `fact/reasoning_effort` register (#457); `None` while unset.
    pub effort: Option<String>,
    /// Prompt tokens of the last call since the last compaction (0 = none yet).
    pub last_prompt_tokens: u64,
    /// Explicit window, else the source's; `None` = unknown.
    pub window: Option<u64>,
    /// `true` = the window is the conservative family default (#1480),
    /// not a configured or probed value.
    pub window_assumed: bool,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub compactions: usize,
}

impl SessionStatus {
    /// `last_prompt_tokens / window`; `None` when the window is unknown.
    pub fn fraction_used(&self) -> Option<f64> {
        self.window
            .filter(|w| *w > 0)
            .map(|w| self.last_prompt_tokens as f64 / w as f64)
    }

    /// `context: 41k / 128k (32%)`, or `context: 41k / unknown`.
    pub fn context_line(&self) -> String {
        let used = short(self.last_prompt_tokens);
        match self.window.filter(|w| *w > 0) {
            // Integer half-up rounding: float `{:.0}` rounds halves to even.
            Some(w) => format!(
                "context: {used} / {} ({}{})",
                short(w),
                (self.last_prompt_tokens * 100 + w / 2) / w,
                if self.window_assumed {
                    "%, assumed"
                } else {
                    "%"
                }
            ),
            None => format!("context: {used} / unknown"),
        }
    }

    /// Human lines for `tole status`: model, effort, context, tokens, compactions.
    pub fn lines(&self) -> Vec<String> {
        vec![
            format!("model:   {}", self.model.as_deref().unwrap_or("-")),
            format!("effort:  {}", self.effort.as_deref().unwrap_or("-")),
            self.context_line(),
            format!(
                "tokens:  {} in / {} out / {} cached",
                self.input_tokens, self.output_tokens, self.cached_tokens
            ),
            format!("compactions: {}", self.compactions),
        ]
    }
}

/// `41_000` -> `41k`; below 1000 the plain number.
fn short(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{}k", (n + 500) / 1000)
    }
}

/// Snapshot a session. `default_model` is the configured model; the window
/// source is asked only when no window is configured AND the session has a
/// prompt to measure (a fresh session never triggers a lookup).
pub fn session_status(
    storage: &impl Storage,
    default_model: Option<&str>,
    settings: &CompactionSettings,
    source: &mut dyn WindowSource,
) -> SessionStatus {
    let pinned = crate::turn_runner::session_model(storage, "");
    let model = Some(pinned)
        .filter(|m| !m.is_empty())
        .or_else(|| default_model.map(str::to_string));
    let effort = storage
        .get_register(
            crate::session_settings::EFFORT.0,
            crate::session_settings::EFFORT.1,
        )
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_string);
    let last = compaction::last_prompt_tokens(storage);
    let window = settings
        .window
        .or_else(|| last.and_then(|_| source.window()));
    let u = crate::usage_report::usage_report(storage.usages());
    SessionStatus {
        model,
        effort,
        last_prompt_tokens: last.unwrap_or(0),
        window,
        // Only a caller that knows the cell (take_snapshot) can mark an
        // assumed window; a bare `session_status` sees real sources only.
        window_assumed: false,
        input_tokens: u.prompt_tokens,
        output_tokens: u.completion_tokens,
        cached_tokens: u.cached_tokens,
        compactions: compaction::history(storage.entries()).len(),
    }
}

/// The context window the owner configured (`TOLE_CONTEXT_WINDOW` / config
/// `context_window`), fixed once for a server process so every session's
/// snapshot resolves the window the way `tole status` does.
static CONFIGURED_WINDOW: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();

/// Fix the configured window for server sessions (first call wins).
pub fn set_configured_window(window: Option<u64>) {
    let _ = CONFIGURED_WINDOW.set(window);
}

fn configured_window() -> Option<u64> {
    CONFIGURED_WINDOW.get().copied().flatten()
}

/// A session's status as it was at one moment (#573): the `tole status`
/// snapshot plus the session name, stamped with the time it was taken.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusSnapshot {
    pub status: SessionStatus,
    /// `fact/session_name` register, else the header alias.
    pub name: Option<String>,
    /// Epoch milliseconds when the snapshot was taken.
    pub at_ms: u64,
}

impl StatusSnapshot {
    /// The additive fields of `GET /sessions/{id}/status`. Every unknown
    /// value is `null`, never a made-up one. `stale` says the values come
    /// from the last-known snapshot (a turn holds the session), not a live
    /// read; `snapshotAt` is when they were read.
    pub fn json_fields(snapshot: Option<&Self>, stale: bool) -> serde_json::Value {
        use serde_json::json;
        match snapshot {
            Some(s) => json!({
                "model": s.status.model,
                "effort": s.status.effort,
                "contextWindow": s.status.window,
                "windowAssumed": s.status.window_assumed,
                "contextUsed": s.status.last_prompt_tokens,
                "name": s.name,
                "snapshotAt": s.at_ms,
                "stale": stale,
            }),
            None => json!({
                "model": null, "effort": null, "contextWindow": null,
                "windowAssumed": false,
                "contextUsed": null, "name": null, "snapshotAt": null,
                "stale": stale,
            }),
        }
    }
}

/// What a live session remembers for the status route: the last snapshot
/// and the window the provider's `/models` reported for a model (asked at
/// most once per model, never from the route).
#[derive(Debug, Default)]
pub struct StatusCell {
    snapshot: Option<StatusSnapshot>,
    /// `(model, window, assumed)`; assumed = the family default (#1480).
    window: Option<(String, u64, bool)>,
}

impl StatusCell {
    /// The detected window, when it was detected for this very model.
    pub fn window_for(&self, model: &str) -> Option<u64> {
        self.window
            .as_ref()
            .filter(|(m, _, _)| m == model)
            .map(|(_, w, _)| *w)
    }

    /// The provider's catalog reported this window: probed, not assumed.
    pub fn set_window(&mut self, model: &str, window: u64) {
        self.window = Some((model.to_string(), window, false));
    }

    /// The family default stands in for this model (#1480); marked so the
    /// status face can tell it from a probed window.
    pub fn set_window_assumed(&mut self, model: &str, window: u64) {
        self.window = Some((model.to_string(), window, true));
    }

    /// Whether the window recorded for `model` is an assumed one.
    pub fn window_assumed_for(&self, model: &str) -> bool {
        self.window
            .as_ref()
            .is_some_and(|(m, _, assumed)| m == model && *assumed)
    }

    pub fn snapshot(&self) -> Option<&StatusSnapshot> {
        self.snapshot.as_ref()
    }

    pub fn store(&mut self, s: StatusSnapshot) {
        self.snapshot = Some(s);
    }
}

/// Window source that never touches the network: the configured window, or
/// what an earlier lookup cached.
struct Known(Option<u64>);
impl WindowSource for Known {
    fn window(&mut self) -> Option<u64> {
        self.0
    }
}

/// Take a snapshot of `storage` without any network call: the window is the
/// configured one or `cached`. `default_model` is the configured model.
pub fn take_snapshot(
    storage: &impl Storage,
    default_model: Option<&str>,
    cached: &StatusCell,
) -> StatusSnapshot {
    let model = crate::turn_runner::session_model(storage, default_model.unwrap_or(""));
    let settings = CompactionSettings {
        window: configured_window(),
        ..CompactionSettings::default()
    };
    let mut status = session_status(
        storage,
        default_model,
        &settings,
        &mut Known(cached.window_for(&model)),
    );
    // An assumed window shows, but marked (#1480): only when no explicit
    // window overrode it and the cell recorded it as assumed.
    status.window_assumed =
        settings.window.is_none() && status.window.is_some() && cached.window_assumed_for(&model);
    StatusSnapshot {
        status,
        name: storage.session_name().map(str::to_string),
        at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    }
}

/// Conservative per-model-family context windows (#1480): the last resort
/// when the owner configured nothing AND the provider's catalog reports
/// nothing, so compaction still fires instead of the prompt growing
/// unbounded. Longest matching prefix wins; never overrides a real source.
const FAMILY_WINDOWS: &[(&str, u64)] = &[("glm", 131_072)];

/// The family default for `model`; `None` when no family matches.
pub(crate) fn family_default_window(model: &str) -> Option<u64> {
    FAMILY_WINDOWS
        .iter()
        .filter(|&&(prefix, _)| model.starts_with(prefix))
        .max_by_key(|&&(prefix, _)| prefix.len())
        .map(|&(_, window)| window)
}

/// The one prominent warning when even the family default misses (#1480):
/// printed once per process, wherever the window turns out unknown.
pub(crate) fn warn_compaction_disabled() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("tole: compaction disabled — set TOLE_CONTEXT_WINDOW");
    }
}

/// Look up the model's window when it is needed and not known yet: the
/// provider's catalog (network, bounded by the catalog timeout), then the
/// conservative family default (#1480), recorded as assumed; `true` = the
/// cell gained a window. Call WITHOUT holding any session lock.
pub fn detect_window(
    cell: &std::sync::Mutex<StatusCell>,
    cfg: &tole_core::openai::OpenAiConfig,
    model: &str,
) -> bool {
    detect_window_with(cell, &mut ModelsCatalog::new(cfg, model), model)
}

/// [`detect_window`] over any window source: a configured window or a
/// cached one short-circuits before anything is assumed; after the source
/// misses, the family default is recorded as assumed. `false` = still
/// unknown (the disabled warning is printed once per process).
fn detect_window_with(
    cell: &std::sync::Mutex<StatusCell>,
    source: &mut dyn WindowSource,
    model: &str,
) -> bool {
    if configured_window().is_some()
        || cell
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .window_for(model)
            .is_some()
    {
        return false;
    }
    let probed = source.window();
    let mut cell = cell.lock().unwrap_or_else(|p| p.into_inner());
    match probed {
        Some(w) => {
            cell.set_window(model, w);
            true
        }
        None => match family_default_window(model) {
            Some(w) => {
                cell.set_window_assumed(model, w);
                true
            }
            None => {
                warn_compaction_disabled();
                false
            }
        },
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session_status_tests.rs"]
mod tests;
