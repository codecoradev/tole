//! The small constructors of the request types (moved out of `types.rs`, #1251 size ratchet).

use crate::types::*;

impl NewSession {
    /// Reopen an existing session.
    pub fn resume(id: impl Into<String>) -> Self {
        Self {
            resume: Some(id.into()),
            ..Self::default()
        }
    }
}

impl InterruptRequest {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            urgent: None,
        }
    }
}

impl ForkRequest {
    /// Cut at the entry with this `seq`.
    pub fn at(seq: u64) -> Self {
        Self { at: Some(seq) }
    }
}

impl NameRequest {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl ModelRequest {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
        }
    }
}

impl EffortRequest {
    /// Set a level, or clear the override with `None`.
    pub fn new(effort: Option<&str>) -> Self {
        Self {
            effort: effort.map(str::to_string),
        }
    }
}

impl MissionRequest {
    /// A goal with the owner's default budgets.
    pub fn goal(goal: impl Into<String>) -> Self {
        Self {
            goal: goal.into(),
            max_steps: None,
            max_minutes: None,
            max_tokens: None,
        }
    }
}

impl PromptRequest {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            images: Vec::new(),
            request_id: None,
        }
    }

    /// The same prompt under `id`, so that a retry never asks twice (#1355).
    pub fn with_request_id(self, id: impl Into<String>) -> Self {
        Self {
            request_id: Some(id.into()),
            ..self
        }
    }
}
