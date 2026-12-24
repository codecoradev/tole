//! The model-facing surface of the delegation host: `delegate` (alias
//! `agent_start`) and `delegate_poll` (alias `agent_poll`). The machinery —
//! the tree, the queue, the launch — stays in the parent module
//! ([`super`]); these impls only shape its input and output.

use serde_json::{json, Value};
use tole_core::agents::AgentPollTool;
use tole_core::tool::{Risk, Tool};

use super::Delegator;

/// `delegate` (or its alias `agent_start`).
pub struct DelegateTool {
    pub name: &'static str,
    pub host: std::sync::Arc<Delegator>,
}

impl Tool for DelegateTool {
    fn name(&self) -> &str {
        self.name
    }
    fn risk(&self) -> Risk {
        Risk::Write
    }
    fn summary(&self) -> String {
        if self.name == "agent_start" {
            return "Deprecated alias of `delegate`, same parameters: use `delegate`.".into();
        }
        "Delegate one task to a child session (optionally as a profile), with a budget carved \
         from yours; collect its result with delegate_poll."
            .into()
    }
    fn action_summary(&self, input: &Value) -> Option<tole_core::action_summary::ActionSummary> {
        use tole_core::action_summary::{budget_line, requested_allow, short_name, task_text};
        // Every field below is parsed by the code `delegate_as` runs
        // (`task_text`, `requested_allow`, `budget_numbers`): what is shown is
        // what will happen, not a second reading of the input.
        let task = task_text(input, &["task", "prompt"]).unwrap_or_default();
        let profile = input.get("profile").and_then(Value::as_str);
        let requested = requested_allow(input);
        let mut policy = vec![format!(
            "mode (requested by the model): {}",
            short_name(
                input
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("execute")
            )
        )];
        // The child's allowlist, as `delegate_as` decides it: a profile brings
        // its own (and refuses an `allow`), else the requested list, else the
        // parent's own.
        match (profile, requested.is_empty()) {
            _ if !self.host.care.allow_list_applies() => policy.push(
                "child allowlist: none of yours, this task asks first, so what the child does asks (deny entries stay; it is pre-allowed only to report back to the session)"
                    .into(),
            ),
            (Some(_), false) => policy.push(
                "child allowlist: REFUSED, a profile brings its own allow list; drop 'allow'"
                    .into(),
            ),
            (Some(_), true) => policy.push(
                "child allowlist: the profile's own list (read from the profile when the child starts, not shown here)"
                    .into(),
            ),
            (None, _) => policy.extend(tole_core::agents::child_allow_lines(
                &requested,
                &self.host.parent_allows,
            )),
        }
        if let Some(line) = budget_line("budget (requested by the model)", input) {
            policy.push(line);
        }
        if let Some(r) = input.get("role").and_then(Value::as_str) {
            policy.push(format!("role (requested by the model): {}", short_name(r)));
        }
        Some(tole_core::action_summary::delegate_summary(
            profile, &task, &policy,
        ))
    }
    fn describe(&self, input: &Value) -> String {
        // The whole task and the allowlist `delegate_as` will really use,
        // parsed by the same code (`task_text`, `requested_allow`): the text
        // the summary's cut markers point at is complete and is the truth.
        let task = tole_core::action_summary::task_text(input, &["task", "prompt"])
            .unwrap_or_else(|| "<missing task>".to_string());
        let profile = input.get("profile").and_then(Value::as_str);
        let requested = tole_core::action_summary::requested_allow(input);
        let allow = if !self.host.care.allow_list_applies() {
            "none of yours (this task asks first; deny entries stay, and the child may report back)"
                .to_string()
        } else if !requested.is_empty() {
            format!("{requested:?}")
        } else if profile.is_some() {
            "the profile's own list".to_string()
        } else {
            format!("inherited {:?}", self.host.parent_allows)
        };
        format!(
            "delegate {:?} as {} ({}), allow {}",
            task,
            profile.unwrap_or("no profile"),
            input
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("execute"),
            allow,
        )
    }
    fn spec(&self) -> Option<Value> {
        let mut spec = json!({
            "type": "object",
            "properties": {
                "task": {"type": "string", "description": "The child's task"},
                "prompt": {"type": "string", "description": "Alias of task"},
                "profile": {"type": "string", "description": "Run the child as this configured profile"},
                "mode": {"type": "string", "enum": ["execute", "consult"], "description": "consult runs in plan mode, never writes, takes no role (default execute)"},
                "budget": {"type": "object", "description": "Carved from yours; omitted parts take half of what is left", "properties": {"tokens": {"type": "integer"}, "steps": {"type": "integer"}, "minutes": {"type": "integer"}}},
                "allow": {"type": "array", "items": {"type": "string"}, "description": "Without a profile: allow patterns, each covered by one of yours"},
                "role": {"type": "string", "enum": ["explore", "implement", "verify", "fix"]},
                "consumes": {"type": "array", "items": {"type": "object"}},
                "keep_mailbox": {"type": "boolean"},
                "effort": {"type": "string", "enum": ["minimal", "low", "medium", "high"], "description": "The child's reasoning effort (default: yours)"}
            }
        });
        // Always registered next to `delegate`, which explains the fields.
        if self.name == "agent_start" {
            for (_, field) in spec["properties"].as_object_mut()? {
                field.as_object_mut()?.remove("description");
            }
        }
        Some(spec)
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        self.host.delegate(&input)
    }
}

/// `delegate_poll` (or its alias `agent_poll`).
pub struct DelegatePollTool {
    pub name: &'static str,
    pub host: std::sync::Arc<Delegator>,
    pub inner: AgentPollTool,
}

impl Tool for DelegatePollTool {
    fn name(&self) -> &str {
        self.name
    }
    fn risk(&self) -> Risk {
        Risk::Write
    }
    fn is_poll(&self) -> bool {
        true
    }
    fn summary(&self) -> String {
        "Poll a delegated child for its status and result; a settled child is charged its \
         measured usage."
            .into()
    }
    fn spec(&self) -> Option<Value> {
        self.inner.spec()
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        self.host.poll(&self.inner, input)
    }
}
