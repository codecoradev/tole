//! Running one turn for a session, shared by every face (#428): the CLI
//! (`run`, `resume`, `chat`, missions) and the server faces (`serve`,
//! ACP, the MCP session tools).
//!
//! Starts with the provider: one place decides which model a session
//! turn talks to, with which tools, under which system prompt.

use std::sync::Arc;
use tole_core::cancel::CancelToken;
use tole_core::memory::MemoryConfig;
use tole_core::openai::{OpenAiConfig, OpenAiProvider};
use tole_core::provider::{tool_specs::ToolSpecs, Provider};
use tole_core::state::Pc;
use tole_core::storage::{Storage, StorageError};
use tole_core::tool::ToolRegistry;
use tole_core::turn::{self, TurnObserver, TurnOutcome};

use crate::compaction_host::CompactionSettings;

/// The one wording of a missing provider configuration, with the remedy pointers of #1524.
pub const MISSING_PROVIDER_CONFIG: &str = "missing provider config: set TOLE_BASE_URL / \
     TOLE_MODEL / TOLE_API_KEY (or the OPENAI_* equivalents); `tole config check` validates what is set, `tole doctor` probes the environment";

/// The env provider configuration, or [`MISSING_PROVIDER_CONFIG`]. Hosts
/// call this before creating a session file, so a misconfigured start
/// leaves no empty session behind.
pub fn provider_config() -> Result<OpenAiConfig, String> {
    crate::config_apply::provider_config().ok_or_else(|| MISSING_PROVIDER_CONFIG.to_string())
}

static IMAGE_ROOTS: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();

/// Record the roots attached images may be read from (#212): the
/// workspace plus the inline-image spill dir. Set once at startup, before
/// any provider is built — a resumed session needs them to re-load the
/// images recorded in its log.
pub fn set_image_roots(workspace: Option<std::path::PathBuf>) {
    let roots = workspace.into_iter().chain(spill_dir()).collect();
    let _ = IMAGE_ROOTS.set(roots);
}

pub(crate) fn image_roots() -> Vec<std::path::PathBuf> {
    IMAGE_ROOTS.get().cloned().unwrap_or_default()
}

pub(crate) fn spill_dir() -> Option<std::path::PathBuf> {
    tole_core::paths::tole_data_dir().map(|d| d.join("images"))
}

/// Resolve `--image` specs (workspace-jailed paths or `data:` URLs) to
/// durable references. Fails loudly on the first bad one.
pub fn resolve_images(specs: &[String]) -> anyhow::Result<Vec<tole_core::image::ImageRef>> {
    specs
        .iter()
        .map(|s| resolve_image(s).map_err(|e| anyhow::anyhow!("--image: {e}")))
        .collect()
}

/// Resolve ONE image spec — a workspace-jailed path or a `data:` URL — to
/// a durable reference (#559): what `chat`'s `/image` and the TUI host's
/// pending images use for a later message. Same jail, cap and sniffing as
/// `--image`.
pub fn resolve_image(spec: &str) -> Result<tole_core::image::ImageRef, String> {
    tole_core::image::resolve(spec.trim(), &image_roots(), spill_dir().as_deref())
        .map_err(|e| e.to_string())
}

/// Resolve inline base64 image bytes (an ACP `image` content block, #559)
/// through the same spill-and-reference path as a CLI `data:` URL. The
/// client's declared MIME type is not trusted: the bytes are sniffed, and
/// only png/jpeg/gif/webp within the size cap are accepted.
pub fn resolve_inline_image(base64: &str) -> Result<tole_core::image::ImageRef, String> {
    // Refuse an oversize payload BEFORE decoding it: 4 base64 chars carry 3
    // bytes, so anything longer than this cannot fit the cap.
    let max_b64 = tole_core::image::MAX_IMAGE_BYTES.div_ceil(3) * 4;
    if base64.trim().len() as u64 > max_b64 {
        return Err(format!(
            "image: inline image exceeds the {}-byte cap",
            tole_core::image::MAX_IMAGE_BYTES
        ));
    }
    tole_core::image::resolve(
        &format!("data:image;base64,{}", base64.trim()),
        &[],
        spill_dir().as_deref(),
    )
    .map_err(|e| e.to_string())
}

/// Whether inline images can be accepted at all: they are spilled to the
/// data dir, so without one (no HOME / CODECORA_HOME) they are refused.
/// ACP advertises `promptCapabilities.image` from this.
pub fn inline_images_supported() -> bool {
    spill_dir().is_some()
}

/// The model a session turn uses: the session's durable `fact/model`
/// register (set by ACP's model picker, #176) wins over the configured
/// default, so a session keeps its model across faces and resumes.
pub fn session_model(storage: &impl Storage, default: &str) -> String {
    storage
        .get_register(
            crate::session_settings::MODEL.0,
            crate::session_settings::MODEL.1,
        )
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or(default)
        .to_string()
}

/// The reasoning effort a session turn sends (#457): the session's durable
/// `fact/reasoning_effort` register wins over the process default (flag >
/// env > config), exactly as `fact/model` does for the model. An empty or
/// invalid register value counts as unset, so it can clear an override
/// back to the default.
pub fn session_effort(storage: &impl Storage, default: Option<&str>) -> Option<String> {
    storage
        .get_register(
            crate::session_settings::EFFORT.0,
            crate::session_settings::EFFORT.1,
        )
        .and_then(serde_json::Value::as_str)
        .and_then(|v| tole_core::openai::parse_reasoning_effort(v).ok())
        .or_else(|| default.map(str::to_string))
}

/// Configure one provider of the chain for a session turn: the
/// registry's tool specs, the session's pinned system prompt (fresh and
/// resumed sessions alike read it from the header), and, when an
/// observer is wired (ACP), live text/reasoning deltas.
pub fn configure_provider(
    p: OpenAiProvider,
    specs: impl Into<ToolSpecs>,
    system_prompt: Option<&str>,
    observer: Option<&Arc<dyn TurnObserver>>,
) -> OpenAiProvider {
    let mut p = p.with_tool_specs(specs).with_image_roots(image_roots());
    // #212: TOLE_VISION=0|1 declares the model's capability; unset = the
    // server decides (an image rejection still becomes a capability error).
    match std::env::var("TOLE_VISION").ok().as_deref().map(str::trim) {
        Some("0" | "false" | "no") => p = p.with_vision(false),
        Some("1" | "true" | "yes") => p = p.with_vision(true),
        _ => {}
    }
    if let Some(sys) = system_prompt {
        p = p.with_system_prompt(sys);
    }
    if let Some(o) = observer {
        let (text, reasoning) = (Arc::clone(o), Arc::clone(o));
        p = p.with_delta_sinks(
            Some(Arc::new(move |t: &str| text.text_delta(t))),
            Some(Arc::new(move |r: &str| reasoning.reasoning(r))),
        );
    }
    p
}

/// The provider (with its failover chain, #209) for one turn of a
/// session: `cfg` with the session's model ([`session_model`]), each link
/// configured by [`configure_provider`].
pub fn session_provider(
    mut cfg: OpenAiConfig,
    storage: &impl Storage,
    specs: impl Into<ToolSpecs>,
    system_prompt: Option<&str>,
    observer: Option<&Arc<dyn TurnObserver>>,
) -> Result<Box<dyn Provider>, String> {
    let specs = specs.into();
    cfg.model = session_model(storage, &cfg.model);
    let effort = session_effort(storage, crate::config_apply::default_effort().as_deref());
    crate::provider_chain::build(cfg, &crate::config_apply::real_env, |p| {
        configure_provider(p, specs.clone(), system_prompt, observer)
            .with_reasoning_effort(effort.clone())
    })
}

/// Everything one turn needs besides the session's storage and the prompt
/// (#525): the one description of "how a turn is run" that the server faces
/// (`serve`, ACP, MCP) and the TUI share. What differs between faces is
/// explicit here, not copied code:
///
/// - the server faces start a turn straight away and never compact;
/// - the TUI settles a turn parked mid-flight first and compacts when due.
pub struct TurnPlan<'a> {
    /// Provider connection settings (the model register may override the
    /// model per session, see [`session_provider`]).
    pub cfg: OpenAiConfig,
    pub registry: &'a ToolRegistry,
    pub system_prompt: Option<&'a str>,
    pub cancel: &'a CancelToken,
    /// Live text/tool callbacks; attaching one turns provider streaming on.
    pub observer: Option<&'a Arc<dyn TurnObserver>>,
    /// Settle a turn parked mid-flight (a provider failure, ...) before a
    /// new prompt starts. When settling does not end `Final`, that outcome
    /// IS the answer and the new prompt is not run.
    pub resolve_parked: bool,
    /// Compact before the turn when due (`None` = never).
    pub compaction: Option<CompactionSettings>,
}

/// Why a turn could not run to an outcome.
#[derive(Debug)]
pub enum TurnRunError {
    /// The provider could not be built (bad config, no failover target, ...).
    Provider(String),
    /// The session's storage failed.
    Storage(StorageError),
}

impl TurnRunError {
    /// The plain message the server faces return (the TUI adds its own
    /// `storage error:` prefix).
    pub fn into_message(self) -> String {
        match self {
            TurnRunError::Provider(e) => e,
            TurnRunError::Storage(e) => e.to_string(),
        }
    }
}

impl<'a> TurnPlan<'a> {
    /// The plan of a face that owns its provider and its compaction
    /// (`run`, `resume`, `chat`, mission, the doctor probe): no live
    /// observer, no parked-turn settling and no compaction here. Those faces
    /// compact at their own call site, with a compactor they keep across
    /// turns so its window lookup is cached.
    pub fn new(cfg: OpenAiConfig, registry: &'a ToolRegistry, cancel: &'a CancelToken) -> Self {
        TurnPlan {
            cfg,
            registry,
            system_prompt: None,
            cancel,
            observer: None,
            resolve_parked: false,
            compaction: None,
        }
    }
}

impl TurnPlan<'_> {
    pub fn provider(&self, storage: &impl Storage) -> Result<Box<dyn Provider>, TurnRunError> {
        session_provider(
            self.cfg.clone(),
            storage,
            self.registry.wire_specs(),
            self.system_prompt,
            self.observer,
        )
        .map_err(TurnRunError::Provider)
    }
}

/// Run one user turn on `storage`: build the session's provider, then
/// [`run_turn_with`].
pub fn run_turn_on<S: Storage>(
    storage: &mut S,
    plan: &TurnPlan<'_>,
    prompt: &str,
) -> Result<TurnOutcome, TurnRunError> {
    run_turn_on_with_images(storage, plan, prompt, &[])
}

/// [`run_turn_on`] with images attached to THIS turn's user message (#559):
/// any turn of a session can carry images, not only the first.
pub fn run_turn_on_with_images<S: Storage>(
    storage: &mut S,
    plan: &TurnPlan<'_>,
    prompt: &str,
    images: &[tole_core::image::ImageRef],
) -> Result<TurnOutcome, TurnRunError> {
    let mut provider = plan.provider(&*storage)?;
    run_turn_with_images(storage, &mut *provider, plan, prompt, images)
}

/// The turn itself, with a provider already built: settle a parked turn
/// (when the plan asks), compact (when the plan asks and it is due), then run
/// the prompt.
pub fn run_turn_with<S: Storage>(
    storage: &mut S,
    provider: &mut dyn Provider,
    plan: &TurnPlan<'_>,
    prompt: &str,
) -> Result<TurnOutcome, TurnRunError> {
    run_turn_with_images(storage, provider, plan, prompt, &[])
}

/// [`run_turn_with`] with images on the new user message (#559). When a
/// parked turn does not settle `Final`, the prompt is not run and the
/// images are not recorded either.
pub fn run_turn_with_images<S: Storage>(
    storage: &mut S,
    provider: &mut dyn Provider,
    plan: &TurnPlan<'_>,
    prompt: &str,
    images: &[tole_core::image::ImageRef],
) -> Result<TurnOutcome, TurnRunError> {
    if plan.resolve_parked && !matches!(storage.state().pc, Pc::Idle | Pc::Final) {
        match turn::resume_turn_with_cancel(storage, provider, plan.registry, plan.cancel)
            .map_err(TurnRunError::Storage)?
        {
            TurnOutcome::Final { .. } => {}
            other => return Ok(other),
        }
    }
    if let Some(settings) = plan.compaction {
        crate::compaction_host::for_session(settings, &plan.cfg, &*storage)
            .before_turn(storage, provider);
    }
    turn::run_turn_with_images(
        storage,
        provider,
        plan.registry,
        prompt,
        images,
        plan.cancel,
        plan.observer.map(|o| o.as_ref()),
    )
    .map_err(TurnRunError::Storage)
}

/// Approvals-only recovery (#200): no new prompt, settle the parked guarded
/// effect and replan to completion.
pub fn resume_turn_on<S: Storage>(
    storage: &mut S,
    plan: &TurnPlan<'_>,
) -> Result<TurnOutcome, TurnRunError> {
    let mut provider = plan.provider(&*storage)?;
    turn::resume_turn_with_cancel(storage, &mut *provider, plan.registry, plan.cancel)
        .map_err(TurnRunError::Storage)
}

/// [`resume_turn_on`] with a provider already built, and with the plan's
/// observer: a parked turn continued under the same plan as a fresh one
/// (cron's continuation keeps its step budget, #581).
pub fn resume_turn_with<S: Storage>(
    storage: &mut S,
    provider: &mut dyn Provider,
    plan: &TurnPlan<'_>,
) -> Result<TurnOutcome, TurnRunError> {
    turn::resume_turn_with_observer(
        storage,
        provider,
        plan.registry,
        plan.cancel,
        plan.observer.map(|o| o.as_ref()),
    )
    .map_err(TurnRunError::Storage)
}

/// Pre-turn recall (memory loop): the prompt with the recalled block
/// appended — what the provider sees and the durable log records. No
/// memory configured, nothing recalled, or a failed recall (reported on
/// stderr, #384) all yield the bare prompt: memory is an enhancement,
/// never a dependency.
pub fn with_recalled_memory(memory: Option<&MemoryConfig>, prompt: &str) -> String {
    let Some(mem) = memory else {
        return prompt.to_string();
    };
    match tole_core::memory::recall_block(mem, prompt) {
        Ok(block) if !block.is_empty() => {
            eprintln!("tole: memory: recalled context injected ({})", mem.room);
            format!("{prompt}{block}")
        }
        Ok(_) => prompt.to_string(),
        Err(e) => {
            eprintln!("tole: memory recall failed (continuing without): {e}");
            prompt.to_string()
        }
    }
}

/// Store a session summary (memory loop): best effort, reported on
/// stderr either way; the session itself is never affected. `first_prompt`
/// is the PRE-injection prompt, so recalled memory is never echoed back
/// into the store.
pub fn remember(
    memory: Option<&MemoryConfig>,
    session_id: &str,
    first_prompt: &str,
    last_answer: &str,
    wrote: bool,
) {
    let Some(mem) = memory else {
        return;
    };
    // #595: the summary leaves the process; known secrets never do.
    let secrets = crate::provider_chain::process_secrets(&crate::config_apply::real_env);
    match tole_core::memory::remember_session(
        mem,
        session_id,
        first_prompt,
        last_answer,
        wrote,
        &secrets,
    ) {
        Ok(_) => eprintln!("tole: memory: session summary stored in room {}", mem.room),
        Err(e) => eprintln!("tole: memory remember failed (session unaffected): {e}"),
    }
}

/// The cancellation token for a CLI-face session plus, in a child agent,
/// the sibling watcher that folds the shared touch log and queues change
/// notices on that token for the turn loop's next safe point (#380). A
/// no-op watcher (`None`) outside a child. Keep the watcher alive while
/// turns run: dropping it stops the thread.
pub fn cli_turn_token() -> (
    tole_core::cancel::CancelToken,
    Option<crate::sibling::Watcher>,
) {
    let cancel = tole_core::cancel::CancelToken::default();
    let watcher = crate::sibling::tracking_from_env(&crate::config_apply::real_env)
        .map(|t| crate::sibling::start_watcher(&t, &cancel, crate::sibling::POLL_INTERVAL));
    (cancel, watcher)
}

#[cfg(test)]
#[path = "../../tests/unit/runner_tests.rs"]
mod tests;
