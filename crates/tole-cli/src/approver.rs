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

/// How the approver asks a human and reads the answer. Injectable for
/// tests; [`StdioPrompt`] is the production impl.
pub trait PromptFn: Send + Sync {
    /// Render the request and return the human's verdict.
    fn prompt(&self, req: &ToolRequest<'_>) -> Verdict;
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
            prompter,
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
        if req.risk == Risk::Destructive {
            // Never auto-allowed: always a human decision. Runtime
            // patterns and auto-write are unreachable for this tier.
            return self.prompter.prompt(req);
        }
        let auto_write = *self
            .auto_write
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let patterns = self
            .patterns
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A deny pattern (#438) wins over every allow AND over --yes; a
        // command wrapper under a run_command deny always asks the human.
        let verdict = pattern_verdict(&patterns, req);
        drop(patterns);
        match verdict {
            PatternVerdict::Deny => Verdict::Deny,
            PatternVerdict::Ask => self.prompter.prompt(req),
            PatternVerdict::Allow => Verdict::Allow,
            PatternVerdict::NoMatch if auto_write => Verdict::Allow,
            PatternVerdict::NoMatch => self.prompter.prompt(req),
        }
    }

    fn interactive(&self) -> bool {
        true
    }
}
