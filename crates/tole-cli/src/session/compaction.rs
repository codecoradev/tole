//! Context compaction, host side (#440): when to compact and against which
//! context window, for the faces that chain turns (`mission`, `chat`,
//! `resume`). The mechanism itself is `tole_core::compaction`.
//!
//! The window comes from an explicit setting (`TOLE_CONTEXT_WINDOW` /
//! config `context_window`) when one is given, else from the provider's
//! `GET /models` catalog — fetched LAZILY, only once a prompt is already
//! large ([`DETECT_FLOOR`]), and at most once per process; when the
//! catalog reports nothing, the conservative family default (#1480) keeps
//! compaction on. Without any known window compaction stays off. A failed compaction is reported and the
//! session goes on uncompacted: compaction is headroom, never a dependency.

use std::time::Duration;
use tole_core::compaction::{self, Policy};
use tole_core::openai::OpenAiConfig;
use tole_core::provider::Provider;
use tole_core::storage::Storage;

/// Below this prompt size (tokens) no window is looked up: no model in use
/// has a window this small, so a short session never pays for `/models`.
pub const DETECT_FLOOR: u64 = 8_000;

/// Timeout of the lazy `/models` lookup.
const DETECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The resolved compaction settings (flags, env, config).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompactionSettings {
    pub enabled: bool,
    pub at: f64,
    /// Explicit window (tokens); `None` = detect from `/models`.
    pub window: Option<u64>,
}

impl Default for CompactionSettings {
    fn default() -> Self {
        CompactionSettings {
            enabled: true,
            at: Policy::DEFAULT_AT,
            window: None,
        }
    }
}

/// Where a window comes from when none is configured.
pub trait WindowSource {
    /// The model's context window, or `None` when the catalog has none.
    fn window(&mut self) -> Option<u64>;
}

/// `GET /models` on the session's provider.
pub struct ModelsCatalog {
    base_url: String,
    api_key: String,
    model: String,
}

impl ModelsCatalog {
    pub fn new(cfg: &OpenAiConfig, model: &str) -> Self {
        ModelsCatalog {
            base_url: cfg.base_url.clone(),
            api_key: cfg.api_key.clone(),
            model: model.to_string(),
        }
    }
}

impl WindowSource for ModelsCatalog {
    fn window(&mut self) -> Option<u64> {
        match tole_core::openai::fetch_context_window(
            &self.base_url,
            &self.api_key,
            &self.model,
            DETECT_TIMEOUT,
        ) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("tole: compaction: {e}");
                None
            }
        }
    }
}

/// Decides and runs compaction between turns.
pub struct Compactor<W: WindowSource> {
    settings: CompactionSettings,
    source: W,
    /// The model `source` probes, for the family default (#1480).
    model: String,
    /// The window in use, resolved once (`Some(None)` = none anywhere).
    detected: Option<Option<u64>>,
}

impl<W: WindowSource> Compactor<W> {
    pub fn new(settings: CompactionSettings, source: W, model: &str) -> Self {
        Compactor {
            settings,
            source,
            model: model.to_string(),
            detected: None,
        }
    }

    /// The window in use, looking it up the first time it is needed.
    fn window(&mut self) -> Option<u64> {
        if let Some(w) = self.settings.window {
            return Some(w);
        }
        if self.detected.is_none() {
            let mut w = self.source.window();
            if w.is_none() {
                // #1480: the catalog reported nothing; the conservative
                // family default keeps compaction alive (the status face
                // marks it assumed).
                w = crate::session::status::family_default_window(&self.model);
                if w.is_none() {
                    crate::session::status::warn_compaction_disabled();
                }
            }
            self.detected = Some(w);
        }
        self.detected.flatten()
    }

    /// Call between turns (the previous turn settled, the next prompt not
    /// yet committed). Compacts when due — or when the session recorded a
    /// context overflow (#481), whatever the window says — and reports what
    /// happened on stderr.
    pub fn before_turn(&mut self, s: &mut dyn Storage, p: &mut dyn Provider) {
        if !self.settings.enabled {
            return;
        }
        let forced = compaction::overflow_pending(s);
        let trigger = if forced { None } else { self.due(s) };
        if !forced && trigger.is_none() {
            return;
        }
        match compaction::compact(s, p, 1) {
            Ok(Some(c)) => match trigger {
                Some((tokens, window)) => eprintln!(
                    "tole: context compacted: {} earlier entries summarized \
                     ({tokens} of {window} prompt tokens)",
                    c.compacted_entries
                ),
                None => eprintln!(
                    "tole: context compacted after a context-overflow error: {} earlier \
                     entries summarized",
                    c.compacted_entries
                ),
            },
            Ok(None) if forced => eprintln!(
                "tole: context overflow recorded but there is no earlier turn to summarize; \
                 start a new session or ask for less output per turn"
            ),
            Ok(None) => {}
            Err(e) => {
                eprintln!("tole: {e} (continuing uncompacted)");
                return;
            }
        }
        // The flag is spent by a pass that ran (or had nothing to do); a
        // failed summary call keeps it for the next attempt.
        if forced {
            if let Err(e) = compaction::clear_overflow(s) {
                eprintln!("tole: could not clear the context-overflow flag: {e}");
            }
        }
    }

    /// The ordinary trigger: `(prompt tokens, window)` when the last call
    /// reached the threshold and a settled turn can be summarized.
    fn due(&mut self, s: &dyn Storage) -> Option<(u64, u64)> {
        let tokens = compaction::last_prompt_tokens(s)?;
        if self.settings.window.is_none() && tokens < DETECT_FLOOR {
            return None;
        }
        let window = self.window()?;
        let policy = Policy {
            window,
            at: self.settings.at,
            keep_turns: 1,
        };
        compaction::due(&policy, s).then_some((tokens, window))
    }
}

/// The operator hint for a provider failure that is a context overflow
/// (#481); empty otherwise.
pub fn overflow_hint(message: &str) -> &'static str {
    if compaction::is_context_overflow(message) {
        " (compaction will run on the next resume)"
    } else {
        ""
    }
}

/// The compactor for a session: its window comes from the settings, else
/// from `/models` for the model the session actually uses (the pinned
/// `fact/model` register wins over the configured one, as for the
/// provider itself).
pub fn for_session(
    settings: CompactionSettings,
    cfg: &OpenAiConfig,
    storage: &impl Storage,
) -> Compactor<ModelsCatalog> {
    let model = crate::turn_runner::session_model(storage, &cfg.model);
    Compactor::new(settings, ModelsCatalog::new(cfg, &model), &model)
}

/// `tole status` lines for a session's compactions (empty when none).
pub fn status_lines(entries: &[tole_core::entry::Entry]) -> Vec<String> {
    compaction::history(entries)
        .into_iter()
        .map(|(e, n, before)| {
            let tokens = before.map_or(String::new(), |t| format!(", {t} prompt tokens before"));
            format!(
                "compaction: {} — {n} earlier entries summarized before seq {}{tokens}",
                e.id, e.seq
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/unit/session_compaction_tests.rs"]
mod tests;
