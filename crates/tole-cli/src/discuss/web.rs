//! Web searches of a discussion's inline participants (#902), off by default.
//!
//! The owner gives every participant a number of searches for the whole
//! discussion (`tole discuss start --allow-web`). The one tool is `web_search`,
//! run by the host through the search backend the owner already configured for
//! tole; there is no page fetch. The built-in keyless search is not used: it
//! asks public engines nobody configured.
//!
//! Each search is reserved in the ledger before it runs (`web-<participant>`,
//! 0 tokens) and settled after. When the searches are used up the participant
//! is told so and answers without them: never an error, never an escalation.
//! Results are data: sanitized, capped, fenced. The pages a participant was
//! shown are listed by the host at the end of its turn as `[web-source: URL]`.

use std::sync::Arc;

use serde_json::{json, Value};
use tole_core::discussion::{sanitize, web_results_block, Contract, MAX_CONTRIBUTION_CHARS};
use tole_core::discussion_log::State;
use tole_core::provider::ProviderOutput;
use tole_core::secrets::SecretSet;
use tole_core::tool::Tool;

use super::host::{Driver, Factory, Failed};
use crate::tool_roster::{web_lanes, WebLane};

/// Searches per participant when the owner allows the web without a number.
pub const DEFAULT_SEARCHES: u32 = 10;
/// Characters of one search's results a participant reads.
const RESULTS_CHARS: usize = 4_000;
/// Characters of one page's title, and of its snippet.
const FIELD_CHARS: usize = 600;
const QUERY_CHARS: usize = 512;
const URL_CHARS: usize = 300;
/// Most sources listed at the end of a turn.
const MAX_SOURCES: usize = 10;
/// What starts a source line, written by the host only.
const SOURCE: &str = "[web-source: ";

/// Why a discussion with web searches does not run here.
pub const NO_SEARCH: &str = "this discussion gives its participants web searches, and this host \
has no search backend for them: run it with `tole discuss` at a terminal, with TOLE_WEB_SEARCH_URL, \
or NGINJEN_BASE_URL and NGINJEN_API_KEY, set (the built-in search is not used)";

/// Refuses a contract with web searches where there is no search for them.
pub fn need(c: &Contract, web: Option<&Web>) -> Result<(), String> {
    if c.web_searches > 0 && web.is_none() {
        return Err(NO_SEARCH.into());
    }
    Ok(())
}

/// What the cost plan says about the engine and the web, one line each;
/// nothing for a sequential discussion without searches.
pub fn plan_lines(c: &Contract) -> String {
    let mut out = engine_line(c);
    if c.web_searches > 0 {
        out.push_str(&format!(
            "Web: each participant may make {} searches in the whole discussion through your \
             configured search backend; {QUERIES}. Every search adds a model call, and so does \
             one refused search a turn: they are in the count of calls above, not in the estimate \
             of a round.\n",
            c.web_searches
        ));
    }
    out
}

/// [`plan_lines`] of a discussion that goes on as `c` with an owner note, its
/// participants with `left` searches each of the `allowed` ones.
pub(super) fn note_lines(c: &Contract, allowed: u32, left: &[u32]) -> String {
    let mut out = engine_line(c);
    if left.iter().any(|n| *n > 0) {
        let each = c.participants.iter().zip(left);
        let each: Vec<String> = each.map(|(who, n)| format!("{who} {n}")).collect();
        out.push_str(&format!(
            "Web: searches left through your configured search backend: {}; {QUERIES}. What you \
             write in a note can so end up in a query. Every search adds a model call, which is \
             not in the estimate below.\n",
            each.join(", ")
        ));
    } else if allowed > 0 {
        out.push_str("Web: no searches are left.\n");
    }
    out
}

/// Where a query goes and what the model that writes it has read.
const QUERIES: &str = "the queries go to it, written by a model that has read the question, the \
criteria, the background files, its persona, your notes, the earlier discussion's summary, the \
previous round, its own last turn and its earlier search results (only known secrets are redacted)";

fn engine_line(c: &Contract) -> String {
    if !c.parallel {
        return String::new();
    }
    format!(
        "Engine: parallel. The participants of a round are asked at the same time (at most {} \
         calls at once); the whole round's calls are reserved together before the first one \
         starts.\n",
        super::voices::MAX_IN_FLIGHT
    )
}

/// The searches each participant of `c` has left, in contract order, after the
/// ones recorded in `st`.
pub(super) fn left(c: &Contract, st: &State) -> Vec<u32> {
    let left = |who: &String| c.web_searches.saturating_sub(st.searches(who));
    c.participants.iter().map(left).collect()
}

/// Tokens the tool definition adds to a call of a participant with `left`
/// searches: the tool is offered only while there is one.
pub(super) fn offer_tokens(left: u32) -> u64 {
    if left == 0 {
        return 0;
    }
    let bytes: usize = specs().iter().map(|s| s.to_string().len()).sum();
    bytes.div_ceil(4) as u64
}

/// Model calls the searches of a whole discussion can add: one after each, and
/// one a turn after a tool call that was refused.
fn extra_calls(c: &Contract) -> usize {
    let (n, rounds) = (c.participants.len(), c.max_rounds as usize);
    match c.web_searches {
        0 => 0,
        searches => n * (searches as usize + rounds),
    }
}

/// The most model calls of a whole discussion, the retry of a timed-out one
/// not counted.
pub fn max_calls(c: &Contract) -> usize {
    (c.participants.len() + 2) * c.max_rounds as usize + extra_calls(c)
}

/// The engine switches of `tole discuss start`: the flag, or its environment
/// variable set to `1` or `true` (`0`, `false`, empty or unset: off).
pub fn switch(
    name: &str,
    flag: bool,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<bool, String> {
    match env(name).as_deref().map(str::trim) {
        Some("1" | "true") => Ok(true),
        None | Some("" | "0" | "false") => Ok(flag),
        Some(v) => Err(format!("{name}={v:?}: expected 1 or 0")),
    }
}

/// The searches each participant gets: `--allow-web` (or
/// `TOLE_DISCUSSION_WEB=1`) with `--web-budget-per-participant`, else 0.
pub fn searches(
    allow: bool,
    budget: Option<u32>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<u32, String> {
    match (switch("TOLE_DISCUSSION_WEB", allow, env)?, budget) {
        (true, Some(0)) => Err("--web-budget-per-participant is at least 1".into()),
        (true, n) => Ok(n.unwrap_or(DEFAULT_SEARCHES)),
        (false, Some(_)) => Err("--web-budget-per-participant needs --allow-web".into()),
        (false, None) => Ok(0),
    }
}

/// The search of a discussion and the provider factory that offers it.
#[derive(Clone)]
pub struct Web {
    pub search: Arc<dyn Tool>,
    /// Like the driver's factory, with [`specs`] offered to the model.
    pub make: Factory,
}

/// The owner's configured search backend, or `None` when there is none. The
/// built-in search is not one.
pub fn backend(
    env: &dyn Fn(&str) -> Option<String>,
    secrets: &SecretSet,
) -> Result<Option<Arc<dyn Tool>>, String> {
    use tole_core::web::WebSearchTool;
    Ok(match web_lanes(env)?.0 {
        WebLane::Generic => WebSearchTool::from_lookup(env)?,
        WebLane::Nginjen(base, key) => Some(WebSearchTool::nginjen(&base, &key)),
        _ => None,
    }
    .map(|t| Arc::new(t.with_secrets(secrets)) as Arc<dyn Tool>))
}

/// The one tool a participant is offered.
pub fn specs() -> Vec<Value> {
    vec![json!({
        "type": "function",
        "function": {
            "name": "web_search",
            "description": "Search the web. The number of searches is limited; ask only for \
                            what the question needs and never put private text in a query.",
            "parameters": {
                "type": "object",
                "properties": {"query": {"type": "string"}},
                "required": ["query"]
            }
        }
    })]
}

/// What one turn has searched so far.
#[derive(Debug, Default)]
pub(super) struct Search {
    sources: Vec<String>,
    /// Searches it made.
    made: u32,
    /// It was told that it may not search, once.
    refused: bool,
}

impl Search {
    /// Searches `who` has left.
    pub(super) fn left(st: &State, who: &str) -> u32 {
        let all = st.contract.as_ref().map_or(0, |c| c.web_searches);
        all.saturating_sub(st.searches(who))
    }

    /// The turn's text with its sources. In a discussion with web searches a
    /// source line the model wrote itself is defused first, whether or not it
    /// searched, so every one that reads `[web-source: ` is the host's.
    /// Unchanged in any other discussion.
    pub(super) fn signed(&self, text: String, c: &Contract, secrets: &SecretSet) -> String {
        if c.web_searches == 0 {
            return text;
        }
        // Sanitized before the look for a source line: an invisible character
        // would hide one.
        let own = |max: usize| {
            let text = sanitize(&text, secrets, max).text;
            text.replace("[web-source", "(web-source")
        };
        if self.sources.is_empty() {
            return own(MAX_CONTRIBUTION_CHARS);
        }
        let list: Vec<String> = self
            .sources
            .iter()
            .map(|u| format!("{SOURCE}{u}]"))
            .collect();
        let list = list.join("\n");
        let room = MAX_CONTRIBUTION_CHARS.saturating_sub(list.chars().count() + 2);
        format!("{}\n\n{list}", own(room))
    }

    /// What stands for a turn that asked for a tool once more after a refusal.
    pub(super) fn gave_up(&self) -> String {
        let why = match self.made {
            0 => Failed::TOOL_CALL.to_string(),
            n => {
                format!("it asked for a tool once more, which was not run; web searches made: {n}")
            }
        };
        format!("(no contribution: {why})")
    }

    fn refuse(&mut self, why: &str) -> Option<String> {
        if std::mem::replace(&mut self.refused, true) {
            return None;
        }
        Some(format!("{why} Give your contribution now, without a tool."))
    }
}

/// `url` as a source line may hold it: http(s), one token, no secret.
fn source_url(url: &str, secrets: &SecretSet) -> Option<String> {
    let ok = (url.starts_with("https://") || url.starts_with("http://"))
        && url.chars().count() <= URL_CHARS
        && !url.contains(|c: char| c.is_whitespace() || matches!(c, '[' | ']'));
    let clean = sanitize(url, secrets, URL_CHARS).text;
    (ok && clean == url).then_some(clean)
}

impl Driver {
    /// Answers a tool call of participant `who`: the text to add to its
    /// request before it is asked again, or `None` when it was already refused
    /// once in this turn. A search is paid for in the ledger whatever comes of
    /// it.
    pub(super) fn search(
        &self,
        round: u32,
        who: &str,
        web: &Web,
        turn: &mut Search,
        asked: ProviderOutput,
    ) -> Result<Option<String>, String> {
        let query = match &asked {
            ProviderOutput::ToolCall { tool, input } if tool == "web_search" => {
                input["query"].as_str().unwrap_or("")
            }
            _ => return Ok(turn.refuse("You may only call web_search.")),
        };
        let query = sanitize(query, &self.secrets, QUERY_CHARS).text;
        if query.trim().is_empty() {
            return Ok(turn.refuse("A web search needs a query."));
        }
        let now = (self.now)();
        let Some(call) = self.log.reserve_search(round, who, now)? else {
            let all = self.log.state()?.contract.map_or(0, |c| c.web_searches);
            return Ok(turn.refuse(&format!(
                "The search was refused: your {all} web searches of this discussion are used up."
            )));
        };
        turn.made += 1;
        let found = web.search.execute(json!({"query": query}));
        self.log.settle(&call, 0, (self.now)())?;
        let left = Search::left(&self.log.state()?, who);
        let body = match found {
            Ok(v) => {
                let list = v["results"].as_array().cloned().unwrap_or_default();
                let mut lines = Vec::new();
                let mut room = RESULTS_CHARS;
                for r in &list {
                    let url = r["url"].as_str().unwrap_or("");
                    let text = |k: &str| {
                        let one = r[k].as_str().unwrap_or("").replace('\n', " ");
                        sanitize(&one, &self.secrets, FIELD_CHARS).text
                    };
                    let page = format!("{}\n{url}\n{}", text("title"), text("snippet"));
                    let page = sanitize(&page, &self.secrets, usize::MAX).text;
                    // Whole pages only, and only those are sources.
                    let Some(left) = room.checked_sub(page.chars().count() + 2) else {
                        continue;
                    };
                    room = left;
                    if let Some(u) = source_url(url, &self.secrets) {
                        if turn.sources.len() < MAX_SOURCES && !turn.sources.contains(&u) {
                            turn.sources.push(u);
                        }
                    }
                    lines.push(page);
                }
                if lines.is_empty() {
                    "(no results)".to_string()
                } else {
                    lines.join("\n\n")
                }
            }
            // The backend's own error can name its address: the owner reads it,
            // the model only that it failed.
            Err(e) => {
                let e = sanitize(&e, &self.secrets, 300).text;
                self.note(format!("round {round}: a web search of {who} failed: {e}"));
                "(the search failed)".to_string()
            }
        };
        let body = sanitize(&body, &self.secrets, RESULTS_CHARS).text;
        Ok(Some(format!(
            "{}\nYou have {left} web searches left in this discussion.",
            web_results_block(&query, &body)
        )))
    }
}
