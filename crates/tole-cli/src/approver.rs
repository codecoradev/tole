//! E6 — the interactive approver: y/N prompt over stdin/stdout.
//!
//! Lives in the host (CLI), not core: core stays deterministic and
//! Tier A testable, while the human prompt is inherently I/O. The
//! prompt function is injectable so tests drive verdicts without a
//! terminal (`PromptFn`); the plain-terminal prompt is `stdio_prompt`.

use std::sync::Arc;

use tole_core::approval::{pattern_verdict, Approver, PatternVerdict, ToolRequest, Verdict};
use tole_core::tool::Risk;

pub use crate::stdio_prompt::StdioPrompt;

/// What a human answered at a prompt that offered "always" (#1490).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAnswer {
    Once,
    Always,
    Deny,
}

impl From<Verdict> for PromptAnswer {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Allow => Self::Once,
            Verdict::Deny => Self::Deny,
        }
    }
}

/// The "always" answer a prompt may offer: the exact allow pattern it would
/// save and where it saves it. Built by code, never by the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub pattern: String,
    pub saves_to: String,
}

/// Where an "always" answer is made permanent (#1490).
pub trait GrantSink: Send + Sync {
    /// The offer for this request, `None` = "always" is not offered.
    fn offer(&self, req: &ToolRequest<'_>) -> Option<Offer>;
    /// Save the pattern; `Ok` is a note for the human, `Err` why it was not.
    fn persist(&self, pattern: &str) -> Result<String, String>;
}

/// How the approver asks a human and reads the answer. Injectable for
/// tests; [`StdioPrompt`] is the production impl.
pub trait PromptFn: Send + Sync {
    /// Render the request and return the human's verdict.
    fn prompt(&self, req: &ToolRequest<'_>) -> Verdict;

    /// Like [`prompt`](Self::prompt), with an "always" answer when `offer` is
    /// set. A prompt that cannot offer it keeps this default: yes or no.
    fn prompt_offer(&self, req: &ToolRequest<'_>, offer: Option<&Offer>) -> PromptAnswer {
        let _ = offer;
        self.prompt(req).into()
    }

    /// A line for the human after an "always" answer was handled.
    fn note(&self, _text: &str) {}
}

/// y/N approver: allowlist patterns first, then the human prompt.
/// `Destructive` always prompts (PRD: never allowlistable).
///
/// The pattern list and the auto-write flag live behind shared handles
/// (issue #176 PR 2): the ACP permission bridge appends an exact tool
/// name when the human picks `allow_always`, and the `approval` config
/// option flips auto-write mid-session. Destructive is checked BEFORE
/// both — runtime-granted patterns can never reach it.
pub struct InteractiveApprover<P: PromptFn> {
    patterns: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    auto_write: std::sync::Arc<std::sync::Mutex<bool>>,
    grants: Option<Arc<dyn GrantSink>>,
    prompter: P,
}

impl InteractiveApprover<StdioPrompt> {
    pub fn stdio() -> Self {
        Self::new(StdioPrompt)
    }
}

impl<P: PromptFn> InteractiveApprover<P> {
    pub fn new(prompter: P) -> Self {
        Self {
            patterns: Arc::new(std::sync::Mutex::new(Vec::new())),
            auto_write: Arc::new(std::sync::Mutex::new(false)),
            grants: None,
            prompter,
        }
    }

    /// Offer "always" at the prompt and save it through `sink` (#1490).
    pub fn with_grants(mut self, sink: Option<Arc<dyn GrantSink>>) -> Self {
        self.grants = sink;
        self
    }

    /// Ask the human. "Always" is offered only below `Destructive`, and an
    /// answer that was not offered is a denial; the pattern joins this
    /// session's list at once and is saved through the sink.
    fn ask(&self, req: &ToolRequest<'_>) -> Verdict {
        let offer = match (&self.grants, req.risk) {
            (_, Risk::Destructive) | (None, _) => None,
            (Some(g), _) => g.offer(req),
        };
        match self.prompter.prompt_offer(req, offer.as_ref()) {
            PromptAnswer::Once => Verdict::Allow,
            PromptAnswer::Always => {
                let (Some(o), Some(g)) = (offer, &self.grants) else {
                    return Verdict::Deny;
                };
                self.patterns
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(o.pattern.clone());
                self.prompter.note(&match g.persist(&o.pattern) {
                    Ok(note) => note,
                    Err(e) => format!("not saved ({e}); allowed for this session only"),
                });
                Verdict::Allow
            }
            PromptAnswer::Deny => Verdict::Deny,
        }
    }

    /// Glob patterns auto-allowed without prompting (Write only).
    pub fn with_allow_patterns(self, patterns: Vec<String>) -> Self {
        *self
            .patterns
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = patterns;
        self
    }

    /// Auto-allow every Write call (heads-up mode). Destructive still
    /// prompts.
    pub fn with_auto_write(self, yes: bool) -> Self {
        *self
            .auto_write
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = yes;
        self
    }

    /// Share the pattern store with a runtime grantor (ACP
    /// `allow_always`). The handle starts from `with_allow_patterns`'s
    /// value; appends are visible to `decide` immediately.
    pub fn with_shared_patterns(
        mut self,
        patterns: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) -> Self {
        // Same handle (the ACP wiring passes the Arc it seeded) would
        // double-lock the mutex — a guaranteed deadlock. No-op instead.
        if !Arc::ptr_eq(&self.patterns, &patterns) {
            let current = std::mem::take(
                &mut *self
                    .patterns
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            *patterns
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = current;
            self.patterns = patterns;
        }
        self
    }

    /// Share the auto-write flag with a runtime flipper (ACP `approval`
    /// config option). Starts from `with_auto_write`'s value.
    pub fn with_shared_auto_write(
        mut self,
        auto_write: std::sync::Arc<std::sync::Mutex<bool>>,
    ) -> Self {
        // Same-handle no-op: see with_shared_patterns.
        if !Arc::ptr_eq(&self.auto_write, &auto_write) {
            let current = *self
                .auto_write
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *auto_write
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = current;
            self.auto_write = auto_write;
        }
        self
    }
}

impl<P: PromptFn> Approver for InteractiveApprover<P> {
    fn decide(&self, req: &ToolRequest<'_>) -> Verdict {
        let patterns = self
            .patterns
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A deny pattern (#438) wins over every allow AND over --yes; a
        // command wrapper under a run_command deny always asks the human.
        let verdict = pattern_verdict(&patterns, req);
        drop(patterns);
        if req.risk == Risk::Destructive {
            // Never auto-allowed: a human decision, unless a deny refuses it
            // first (#1548). Allow patterns and auto-write never reach it.
            return match verdict {
                PatternVerdict::Deny => Verdict::Deny,
                _ => self.ask(req),
            };
        }
        let auto_write = *self
            .auto_write
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match verdict {
            PatternVerdict::Deny => Verdict::Deny,
            PatternVerdict::Ask => self.ask(req),
            PatternVerdict::Allow => Verdict::Allow,
            PatternVerdict::NoMatch if auto_write => Verdict::Allow,
            PatternVerdict::NoMatch => self.ask(req),
        }
    }

    fn interactive(&self) -> bool {
        true
    }
}
