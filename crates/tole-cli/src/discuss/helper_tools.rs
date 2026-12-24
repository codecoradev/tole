//! Tools for a discussion's helpers (#1039): what the owner allows, how the
//! driver reads the owner's answers back into the ledger, and how the helpers
//! are seated.
//!
//! The allowance is the owner's: `tole discuss start --tool <server>.<tool>`
//! names connected tools, the contract records them, and nothing a model
//! writes can add one. Every helper of a discussion that has an allowance runs
//! as an independent read-only child (plan mode, no allow pattern, see
//! [`crate::delegate`]); the first call of each named tool goes to the
//! owner's approval queue ([`crate::delegated_approver`]), and the driver
//! copies each answer into the discussion ledger as it appears, so a resume
//! replays it and the next helper starts with the tools already approved.

use std::sync::Arc;

use tole_core::child_env::DiscussionScope;
use tole_core::delegation_approvals::{Choice, ExpireReason, Status};
use tole_core::discussion::{
    self, participant_request_in, Context, Contract, Contribution, RoundSummary, ToolVerdict,
};
use tole_core::discussion_log::{Next, State};

use crate::config::Config;
use crate::delegated_approver::Store;
use crate::discussion_host::{DelegateIndependent, Driver};

/// One answer the owner's approval queue holds about a helper's request, as
/// the driver records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDecision {
    /// The queue's request id: a decision is recorded once per request.
    pub req: String,
    pub tool: String,
    pub verdict: ToolVerdict,
}

/// The registry names for the owner's `--tool <server>.<tool>` values.
/// `servers` are the connected servers a helper child can resolve (the
/// `mcp_server` list of the config and the cora preset: a helper is a separate
/// `tole mission` process that does not get the `--mcp-server` flag): naming a
/// tool of any other server is refused, because the helper would silently lack
/// it.
///
/// A spelling that registration would change is refused too. The registry name
/// is not one-to-one (a character a provider rejects becomes `_`, and the
/// whole is cut at 64 bytes), so allowing it could cover a different tool of
/// the same server than the one the owner typed. What is accepted is exactly
/// `mcp_<server>_<tool>`, and that is the name the caller shows.
pub fn resolve(specs: &[String], servers: &[String]) -> Result<Vec<String>, String> {
    specs
        .iter()
        .map(|spec| {
            let (server, tool) = spec
                .split_once('.')
                .filter(|(s, t)| !s.is_empty() && !t.is_empty())
                .ok_or_else(|| {
                    format!("--tool {spec:?}: write it as <server>.<tool>, e.g. nginjen.search")
                })?;
            if !servers.iter().any(|s| s == server) {
                return Err(format!(
                    "--tool {spec:?}: no connected server `{server}` is configured for helpers \
                     (they read `mcp_server` from your config and the cora preset; a \
                     --mcp-server flag does not reach them; configured: {})",
                    if servers.is_empty() {
                        "none".to_string()
                    } else {
                        servers.join(", ")
                    }
                ));
            }
            let registry = discussion::mcp_registry_name(server, tool);
            if registry != format!("mcp_{server}_{tool}") {
                let why = if tool
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    "a registered name is cut at 64 bytes"
                } else {
                    "a character a provider rejects in a function name (anything but letters, \
                     digits, `_` and `-`) is replaced by `_` when a tool is registered"
                };
                return Err(format!(
                    "--tool {spec:?}: {why}, so this would name `{registry}`, which could be \
                     another tool of `{server}` than the one you typed; name a tool whose name \
                     needs no change"
                ));
            }
            if !crate::mcp_tools::offers(server, tool) {
                return Err(format!(
                    "--tool {spec:?}: `[mcp_tools]` in your config does not list this tool of \
                     `{server}`, so a helper would not have it"
                ));
            }
            // Server names cannot hold `_` (`McpServerConfig::parse`), so two servers cannot
            // share a registry name today; refuse it anyway if a configured name ever could.
            if let Some(other) = servers
                .iter()
                .find(|s| *s != server && registry.starts_with(&format!("mcp_{s}_")))
            {
                return Err(format!(
                    "--tool {spec:?}: `{registry}` could also be a tool of the server `{other}`"
                ));
            }
            Ok(registry)
        })
        .collect()
}

/// The first call of a named tool needs somewhere to be asked: the durable
/// approvals queue, which exists only with `[delegation] approvals` set to
/// `owner` or `chain`. With it off the helper would be denied every call, so
/// a discussion that allows tools is refused instead, before anything runs.
pub fn need_approvals(cfg: &Config) -> Result<(), String> {
    use tole_core::delegation_approvals::ApprovalsMode;
    match cfg.delegation.as_ref().and_then(|d| d.approvals) {
        Some(ApprovalsMode::Owner | ApprovalsMode::Chain) => Ok(()),
        _ => Err(
            "this discussion allows helper tools, which the owner approves one by one in the \
             approvals queue: set `[delegation] approvals = \"owner\"` in the user config (it is \
             off, so every call would be denied)"
                .into(),
        ),
    }
}

/// What a helper starting now may ask for: the contract's tools and, of them,
/// the ones the ledger says the owner already approved for this discussion.
pub fn scope(st: &State, c: &Contract) -> DiscussionScope {
    DiscussionScope {
        id: c.id.clone(),
        tools: c.tools.clone(),
        granted: st.tool_grants().into_iter().collect(),
    }
}

/// Least tokens carved for an independent participant (a child mission
/// takes several provider steps).
pub const INDEPENDENT_MIN_TOKENS: u64 = 20_000;

const INDEPENDENT_NOTE: &str = "You take part in this discussion as an independent, read-only \
reviewer. Do not change anything. Hand in your contribution with delegate_report: its summary is \
your contribution, its risks your objections.";

/// The task of an independent participant asked `req` that may use `tools`,
/// and the tokens its turn reserves.
pub(super) fn task(req: &[(&'static str, String)], tools: &[String]) -> (String, u64) {
    let mut task = format!("{}\n\n{}\n\n{INDEPENDENT_NOTE}", req[0].1, req[1].1);
    if !tools.is_empty() {
        task = format!("{task}\n\n{}", task_note(tools));
    }
    let need = (task.len() as u64 / 4).max(INDEPENDENT_MIN_TOKENS);
    (task, need)
}

impl Driver {
    /// What `who` is asked in `round`: the contract, what `cx` adds, the digest
    /// before it and its own last turn (`before`), and the owner's description
    /// of it. An independent participant reads the background files itself, so
    /// it is not shown their excerpts.
    pub(super) fn voice_request(
        &self,
        c: &Contract,
        round: u32,
        who: &str,
        before: (Option<&RoundSummary>, Option<&Contribution>),
        cx: &Context<'_>,
    ) -> Vec<(&'static str, String)> {
        let mut cx = *cx;
        if self.independent.contains_key(who) {
            cx.background = &[];
        }
        let mut req = participant_request_in(c, round, who, before.0, before.1, &cx);
        if let Some(persona) = self.voices.get(who).and_then(|v| v.persona.as_ref()) {
            req[0].1 = format!(
                "{}\n\nYour role, `{who}`, as the owner describes it:\n{}",
                req[0].1,
                self.secrets.redact(persona)
            );
        }
        req
    }
}

/// The line added to a helper's task: which connected tools it may use, and
/// that the owner decides.
pub fn task_note(tools: &[String]) -> String {
    format!(
        "The owner allowed you these connected tools for this discussion: {}. The first call of \
         each is shown to the owner, who may refuse it: if a call is denied, carry on without \
         that tool and say so in your contribution.",
        tools.join(", ")
    )
}

/// The decisions the approvals queue holds about requests of child `node`:
/// an allow (also once consumed), a deny, or a request that ended unanswered
/// (the window, an orphaned or settled child). A request still waiting is not
/// listed.
pub fn decisions(store: &Store, node: &str, now: i64) -> Result<Vec<ToolDecision>, String> {
    store.read(|d, a| {
        let state = a.state();
        state
            .entries()
            .filter(|e| e.req.node == node)
            .filter_map(|e| {
                let verdict = match (&e.decision, e.consumed_at) {
                    (Some(x), _) if x.verdict == Choice::Allow => ToolVerdict::Allow,
                    (None, Some(_)) => ToolVerdict::Allow,
                    (Some(_), _) => ToolVerdict::Deny,
                    (None, None) => match state.status(&e.req.req, d, now)? {
                        Status::Expired(
                            ExpireReason::Timeout
                            | ExpireReason::Orphaned
                            | ExpireReason::NodeSettled,
                        ) => ToolVerdict::Expired,
                        _ => return None,
                    },
                };
                Some(ToolDecision {
                    req: e.req.req.clone(),
                    tool: e.req.tool.clone(),
                    verdict,
                })
            })
            .collect()
    })
}

/// Whether a step of the ledger at `next` can still start a helper. A stop
/// (the ledger's escalation), a close and a finished discussion never do, so
/// they need no delegation host and no approvals queue: they work from a host
/// that has none (`tole serve`) and after `[delegation] approvals` was turned
/// off. Every other step is a round in progress, and a later one starts helpers.
pub fn needs_helpers(next: &Next) -> bool {
    !matches!(next, Next::Done | Next::Finish { .. })
}

/// Refuses a discussion whose helpers would silently lack an allowed tool:
/// `[mcp_tools]` hides it (#1552), or the profile a helper runs as leaves its
/// server out (`mcp_servers`, #1555). Checked at every start and resume.
pub fn tools_reach(who: &[String], tools: &[String], cfg: &Config) -> Result<(), String> {
    // `mcp_<server>_<tool>`: a server name holds no `_`.
    let split = |t: &str| {
        t.strip_prefix("mcp_")?
            .split_once('_')
            .map(|(s, n)| (s.to_string(), n.to_string()))
    };
    let hidden = |t: &&String| split(t).is_some_and(|(s, n)| !crate::mcp_tools::offers(&s, &n));
    if let Some(t) = tools.iter().find(hidden) {
        return Err(format!(
            "`[mcp_tools]` in your config does not list `{t}`, which this discussion allows its \
             helpers"
        ));
    }
    for w in who {
        let p = cfg.profiles.as_ref().and_then(|p| p.get(w));
        let Some(keep) = p.and_then(|p| p.mcp_servers.as_ref()) else {
            continue;
        };
        let has = |t: &&String| keep.iter().any(|s| t.starts_with(&format!("mcp_{s}_")));
        if let Some(t) = tools.iter().find(|t| !has(t)) {
            return Err(format!(
                "profile `{w}` leaves out the server of `{t}` (its `mcp_servers`), so its helper \
                 would not have a tool this discussion allows"
            ));
        }
    }
    Ok(())
}

/// Seats every participant of `c` as an independent helper when it allows
/// tools (nothing changes otherwise): they run as read-only children of
/// `runner`, which asks the owner. Refused when the approvals queue is off or
/// there is no host to start children.
pub fn seat(
    driver: Driver,
    c: &Contract,
    cfg: &Config,
    delegator: Option<&Arc<crate::delegate::Delegator>>,
) -> Result<Driver, String> {
    if c.tools.is_empty() {
        return Ok(driver);
    }
    need_approvals(cfg)?;
    tools_reach(&c.participants, &c.tools, cfg)?;
    let d = delegator.ok_or("this host cannot start helper children (no delegation host)")?;
    driver.with_independent(
        &c.participants,
        Arc::new(DelegateIndependent(Arc::clone(d))),
    )
}

#[cfg(test)]
#[path = "../../tests/unit/helper_tools_tests.rs"]
mod tests;
