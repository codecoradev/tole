//! Multi-round discussion, the pure core (#588, design
//! `profiles-collaboration-secrets.md` A8.3): several profiles debate a goal
//! over rounds without re-reading the whole history each round, without
//! losing a dissenting voice, and with stop rules that do not rest on the
//! orchestrator grading itself. No model is called here; the orchestration
//! that calls them is built on these parts.
//!
//! ```text
//! Contract   question · acceptance criteria · participants · budget · max rounds
//! Round n    each participant gets contract + digest(n-1) + its OWN last turn
//! Sanitizer  pass 1 (here, deterministic): redact secrets, neutralize
//!            control/bidi characters and fence markers, cap sizes
//!            pass 2 (a scribe): a fixed-schema digest, validated here
//! Gate       report · escalate · continue, with the checker's verdict
//! ```
//!
//! What a digest may do is checked, not trusted: every line names a real
//! participant and a real raw entry of that round and the participant that
//! wrote it, a disagreement keeps every position, and a participant whose
//! contribution appears nowhere is an error (agreement may be compressed,
//! dissent may not be dropped). The gate's report needs a claim-checker's
//! verdict with evidence for every criterion; the orchestrator's own opinion
//! never reaches it.

pub mod log;
mod notes;
mod prompts;
mod sanitizer;

use crate::secrets::SecretSet;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use notes::*;
pub use prompts::*;
pub use sanitizer::*;

/// Default rounds before an escalation (owner decision 2026-11-11).
pub const DEFAULT_MAX_ROUNDS: u32 = 4;
/// Most rounds a contract may ask for.
pub const MAX_ROUNDS_CEILING: u32 = 10;
/// The most participants a contract accepts: a TECHNICAL ceiling, measured
/// rather than chosen (#856). Since #856 this is no longer the 8 of earlier
/// releases: the number of voices is advice ([`RECOMMENDED_PARTICIPANTS`],
/// [`participants_advice`]), and the token budget (a hard cap, reserved call
/// by call) is what controls the cost.
///
/// What bounds the count is the ledger, not cost. A round that the scribe's
/// digest does not cover is kept as written in one `Fallback` record
/// ([`RoundSummary::Fallback`]), and a record over
/// [`log::MAX_RECORD_BYTES`] (512 KiB) is refused. The worst contribution is
/// [`MAX_CONTRIBUTION_CHARS`] characters of 4-byte UTF-8 (31 999 bytes), so a
/// record holds 16 of them and 17 do not (`log_tests.rs` writes exactly that
/// record for this many voices and measures that one more would not fit).
/// With ASCII text a record would hold about 60, so the ceiling is the
/// proven worst case, not a typical one. Everything else scales with the
/// budget instead of breaking: the scribe's digest and the checker's reply
/// are capped at [`MAX_REPLY_BYTES`], a digest that drops a voice is refused
/// into a fallback, and the worst round at this count (about 1 MiB of
/// records) leaves the 16 MiB log room for all [`MAX_ROUNDS_CEILING`] rounds.
pub const MAX_PARTICIPANTS: usize = 16;
/// The number of participants to aim for: more voices mostly add cost and
/// dilute the debate. Advice only, never an error.
pub const RECOMMENDED_PARTICIPANTS: usize = 8;
/// Most acceptance criteria.
pub const MAX_CRITERIA: usize = 12;
/// Longest question, criterion and contribution, in characters. A question or
/// criterion over its limit is refused, never cut; only a contribution (a
/// model's output) is capped.
///
/// The question limit is 12 000 characters (owner decision 2026-11-20, #1038;
/// it was 2 000): about 3 000 tokens of English text. It stays a count of
/// characters, not tokens, so the check is deterministic and does not depend
/// on a provider's tokenizer. The question is stored once in the contract
/// record (48 000 bytes at the worst, 4-byte UTF-8, far under
/// [`log::MAX_RECORD_BYTES`]; `log_tests.rs` writes that record) but it is
/// sent to every participant, the scribe and the checker in every round, so
/// what it costs grows with the participants and the rounds: the dry run's
/// estimate includes it and the token budget bounds it.
pub const MAX_QUESTION_CHARS: usize = 12_000;
pub const MAX_CRITERION_CHARS: usize = 400;
pub const MAX_CONTRIBUTION_CHARS: usize = 8000;
/// Most background files a contract may name (#1038), the longest name in
/// characters, and the most characters of one file an inline voice is shown.
/// A file is named, never embedded: the contract record holds only the names.
pub const MAX_BACKGROUND_FILES: usize = 4;
pub const MAX_BACKGROUND_PATH_CHARS: usize = 200;
pub const MAX_BACKGROUND_EXCERPT_CHARS: usize = 12_000;
/// Most connected tools a contract may allow its helpers (#1039), and the
/// longest tool name: the registry-facing name providers accept (64).
pub const MAX_ALLOWED_TOOLS: usize = 8;
pub const MAX_TOOL_NAME_CHARS: usize = 64;
/// Longest approval request id kept in a ledger record.
pub const MAX_APPROVAL_REQ_CHARS: usize = 64;
/// Longest digest line, and most lines in one digest section.
pub const MAX_LINE_CHARS: usize = 600;
pub const MAX_LINES: usize = 24;
/// Largest scribe or checker reply parsed, in bytes.
pub const MAX_REPLY_BYTES: usize = 32 * 1024;
/// A round whose contributions total this many characters or fewer is
/// passed on verbatim, with no scribe call.
pub const VERBATIM_ROUND_CHARS: usize = 2400;
/// Rounds with an empty delta in a row that make a discussion stalled.
pub const STALL_ROUNDS: u32 = 2;

/// The advice for a discussion with `n` participants: `None` up to
/// [`RECOMMENDED_PARTICIPANTS`], else one line. Never an error: the budget
/// is what stops a discussion that costs too much.
pub fn participants_advice(n: usize) -> Option<String> {
    (n > RECOMMENDED_PARTICIPANTS).then(|| {
        format!(
            "{n} participants: more than {RECOMMENDED_PARTICIPANTS} voices mostly add cost and \
             dilute the debate; 3 to {RECOMMENDED_PARTICIPANTS} is the sweet spot"
        )
    })
}

/// An id: lowercase letters, digits, hyphens, 1 to 48 characters, not
/// starting with a hyphen. Used for the discussion and its participants, so
/// it can be a file name and a slug.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// What the owner asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub id: String,
    pub question: String,
    /// The checklist a claim-checker verifies; at least one.
    pub criteria: Vec<String>,
    /// Who may speak: a profile name each, from the owner's prompt.
    pub participants: Vec<String>,
    /// Tokens the whole discussion may spend.
    pub budget_tokens: u64,
    pub max_rounds: u32,
    /// Background files (#1038), by reference: names relative to the
    /// discussion's working folder, `/`-separated, never content. Added later:
    /// a record written before it reads as none, and a contract without any
    /// is written exactly as before, so old logs replay unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The SHA-256 (lowercase hex) of each file's bytes as the discussion
    /// started, one per entry of `files` (#1038). A resume refuses a file that
    /// is gone or whose digest differs, so every round reads the same
    /// evidence. Digests and names only: the ledger never holds the content.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_sha256: Vec<String>,
    /// The connected (MCP) tools the owner allows the helpers of this
    /// discussion to ask for (#1039), by registry name (`mcp_<server>_<tool>`).
    /// Set only by the owner when the discussion starts, never by model
    /// output. Naming a tool allows nothing by itself: the first call of each
    /// one in a discussion still goes to the owner's approval surface
    /// ([`ToolApproval`]). A contract without any is written exactly as before
    /// and a ledger from before the field replays unchanged; a binary from
    /// before it ignores the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The parallel engine (#902): the voices of a round are asked at the
    /// same time. One mode for the whole discussion, set by the owner at the
    /// start. Written only when on, so a sequential ledger is what it always
    /// was; a binary from before the field goes on one voice at a time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel: bool,
    /// Web searches each participant may make in the whole discussion (#902);
    /// 0, the default, is none and is not written. A binary from before the
    /// field offers no search.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub web_searches: u32,
}

/// Most web searches a contract may give one participant.
pub const MAX_WEB_SEARCHES: u32 = 20;

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What the owner decided about a helper's first call of an allowed tool
/// (#1039), as the host saw it and the ledger records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolVerdict {
    /// "Allow for this discussion": every later call of this tool in this
    /// discussion runs without asking, until it closes or is stopped.
    Allow,
    Deny,
    /// Nobody answered in time: no answer is a denial.
    Expired,
}

/// One approval decision about an allowed tool, folded from the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolApproval {
    /// The approvals-queue request this answers (its id), so a decision is
    /// recorded once however often the host sees it.
    pub req: String,
    pub tool: String,
    pub verdict: ToolVerdict,
}

/// The registry name a connected tool gets: `mcp_<server>_<tool>`, with every
/// character a provider rejects in a function name replaced by `_` and the
/// whole cut to 64 characters. MCP registration names its tools with this, and
/// the owner's `--tool <server>.<tool>` is turned into the same name, so what
/// the owner typed is what the helper's registry holds (#1039).
pub fn mcp_registry_name(server: &str, tool: &str) -> String {
    let sanitized: String = tool
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut name = format!("mcp_{server}_{sanitized}");
    // A byte limit, cut on a character boundary: a server name that is not
    // ASCII must not make `truncate` panic.
    let mut end = name.len().min(MAX_TOOL_NAME_CHARS);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.truncate(end);
    name
}

/// Whether `name` is a registry name of a connected tool a contract may
/// allow: `mcp_` and then letters, digits, `_` and `-`, at most
/// [`MAX_TOOL_NAME_CHARS`]. Only connected tools qualify: they are always
/// `Write`, so every one is asked about; a built-in is never named here.
pub fn tool_name_ok(name: &str) -> bool {
    name.len() <= MAX_TOOL_NAME_CHARS
        && name.len() > 4
        && name.starts_with("mcp_")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A background file as an inline voice sees it: read from the working
/// folder by the host and already through [`sanitize`] (secrets redacted,
/// control characters and fence markers neutralized, capped at
/// [`MAX_BACKGROUND_EXCERPT_CHARS`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    pub path: String,
    pub text: String,
    /// The SHA-256 (lowercase hex) of the file's bytes.
    pub sha256: String,
    /// The text is the first [`MAX_BACKGROUND_EXCERPT_CHARS`] characters of a
    /// longer file.
    pub truncated: bool,
    /// A secret value was replaced.
    pub redacted: bool,
}

impl Contract {
    /// This contract run by the parallel engine, with `web_searches` searches
    /// for each participant (#902). Neither goes with helper tools: a helper is
    /// a child process that runs one at a time and searches with the connected
    /// tools the owner named.
    pub fn with_engine(mut self, parallel: bool, web_searches: u32) -> Result<Contract, String> {
        if web_searches > MAX_WEB_SEARCHES {
            return Err(format!(
                "{web_searches} web searches for each participant: at most {MAX_WEB_SEARCHES}"
            ));
        }
        if !self.tools.is_empty() && (parallel || web_searches > 0) {
            return Err(
                "the parallel engine and web searches are for participants the discussion voices \
                 itself: they cannot be combined with helper tools"
                    .into(),
            );
        }
        self.parallel = parallel;
        self.web_searches = web_searches;
        Ok(self)
    }

    /// This contract allowing its helpers to ask for `tools` (#1039): at most
    /// [`MAX_ALLOWED_TOOLS`] registry names that pass [`tool_name_ok`], none
    /// twice. The host has checked them against the configured servers.
    pub fn with_tools(mut self, tools: &[String]) -> Result<Self, String> {
        if tools.len() > MAX_ALLOWED_TOOLS {
            return Err(format!(
                "{} tools: at most {MAX_ALLOWED_TOOLS} may be allowed",
                tools.len()
            ));
        }
        let mut seen = BTreeSet::new();
        for t in tools {
            if !tool_name_ok(t) {
                return Err(format!(
                    "tool {t:?} is not a connected tool name (`mcp_<server>_<tool>`: letters, \
                     digits, `_` and `-`, up to {MAX_TOOL_NAME_CHARS} characters)"
                ));
            }
            if !seen.insert(t.as_str()) {
                return Err(format!("tool {t:?} is listed twice"));
            }
        }
        self.tools = tools.to_vec();
        Ok(self)
    }

    /// This contract naming `files` as background (#1038), with the SHA-256
    /// of each (`sha256`, one per file): at most [`MAX_BACKGROUND_FILES`],
    /// each a name that passes [`background_name_ok`], none twice. The host
    /// has already confined them to the working folder; this checks what the
    /// ledger will hold.
    pub fn with_files(mut self, files: &[String], sha256: &[String]) -> Result<Self, String> {
        if files.len() > MAX_BACKGROUND_FILES {
            return Err(format!(
                "{} background files: at most {MAX_BACKGROUND_FILES} are accepted",
                files.len()
            ));
        }
        if sha256.len() != files.len()
            || !sha256
                .iter()
                .all(|d| d.len() == 64 && d.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        {
            return Err("each background file needs its SHA-256 (64 lowercase hex digits)".into());
        }
        let mut seen = BTreeSet::new();
        for f in files {
            if !background_name_ok(f) {
                return Err(format!(
                    "background file {f:?} is not a relative name of plain components \
                     (up to {MAX_BACKGROUND_PATH_CHARS} characters, `/` separated, no `..`, \
                     no backslash or colon)"
                ));
            }
            if !seen.insert(f.as_str()) {
                return Err(format!("background file {f:?} is listed twice"));
            }
        }
        self.files = files.to_vec();
        self.file_sha256 = sha256.to_vec();
        Ok(self)
    }
}

/// Whether `f` is a name a contract may hold for a background file: relative,
/// `/`-separated plain components (none empty, `.` or `..`), at most
/// [`MAX_BACKGROUND_PATH_CHARS`] characters, no control or fence character,
/// no backslash and no colon (a Windows drive prefix). The host checks it
/// again on every read, so a name planted in a ledger is never trusted.
pub fn background_name_ok(f: &str) -> bool {
    !f.is_empty()
        && f.chars().count() <= MAX_BACKGROUND_PATH_CHARS
        && !f.contains(['\\', ':'])
        && !f.chars().any(char::is_control)
        && f.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
        && sanitize(f, &SecretSet::default(), MAX_BACKGROUND_PATH_CHARS).text == *f
}

/// The SHA-256 of `bytes` as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Contract {
    /// Validate and clean a contract. The question and criteria go through
    /// the sanitizer; nothing else is free text.
    pub fn new(
        id: &str,
        question: &str,
        criteria: &[String],
        participants: &[String],
        budget_tokens: u64,
        max_rounds: Option<u32>,
        secrets: &SecretSet,
    ) -> Result<Self, String> {
        if !id_ok(id) {
            return Err(format!(
                "discussion id {id:?}: lowercase letters, digits and '-', up to 48"
            ));
        }
        let q = sanitize(question, secrets, MAX_QUESTION_CHARS);
        if q.truncated {
            // Never cut the question silently: every participant and the
            // ledger contract would see a partial payload and believe it whole.
            return Err(format!(
                "the question is {} characters, over the {MAX_QUESTION_CHARS}-character limit; \
                 nothing was dropped and nothing started. Shorten it (long data can go in a file \
                 in the working folder, named with `tole discuss start --file`) and try again",
                question.chars().count()
            ));
        }
        let question = q.text;
        if question.trim().is_empty() {
            return Err("the question is empty".into());
        }
        if criteria.is_empty() || criteria.len() > MAX_CRITERIA {
            return Err(format!(
                "1 to {MAX_CRITERIA} acceptance criteria are needed (the gate checks them), got {}",
                criteria.len()
            ));
        }
        let criteria: Vec<String> = criteria
            .iter()
            .map(|c| {
                let s = sanitize(c, secrets, MAX_CRITERION_CHARS);
                if s.truncated {
                    return Err(format!(
                        "an acceptance criterion is {} characters, over the \
                         {MAX_CRITERION_CHARS}-character limit; nothing was dropped and nothing \
                         started. Shorten it and try again",
                        c.chars().count()
                    ));
                }
                Ok(s.text.trim().to_string())
            })
            .collect::<Result<_, String>>()?;
        if criteria.iter().any(String::is_empty) {
            return Err("an acceptance criterion is empty".into());
        }
        if participants.is_empty() {
            return Err("participants: at least one is needed".into());
        }
        if participants.len() > MAX_PARTICIPANTS {
            return Err(format!(
                "{} participants: at most {MAX_PARTICIPANTS} are accepted, because a round kept as \
                 written must fit one {}-byte ledger record (more than {RECOMMENDED_PARTICIPANTS} \
                 is advised against anyway)",
                participants.len(),
                log::MAX_RECORD_BYTES
            ));
        }
        let mut seen = BTreeSet::new();
        for p in participants {
            if !id_ok(p) {
                return Err(format!("participant {p:?} is not a valid profile name"));
            }
            if !seen.insert(p.as_str()) {
                return Err(format!("participant {p:?} is listed twice"));
            }
        }
        if budget_tokens == 0 {
            return Err("the token budget must be above zero".into());
        }
        let max_rounds = max_rounds.unwrap_or(DEFAULT_MAX_ROUNDS);
        if !(1..=MAX_ROUNDS_CEILING).contains(&max_rounds) {
            return Err(format!("max rounds must be 1 to {MAX_ROUNDS_CEILING}"));
        }
        Ok(Self {
            id: id.to_string(),
            question,
            criteria,
            participants: participants.to_vec(),
            budget_tokens,
            max_rounds,
            files: Vec::new(),
            file_sha256: Vec::new(),
            tools: Vec::new(),
            parallel: false,
            web_searches: 0,
        })
    }
}

/// One participant's turn in a round, already sanitized. `entry` is its id
/// in the discussion log: the raw record every digest line links back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contribution {
    pub round: u32,
    pub participant: String,
    pub entry: String,
    pub text: String,
}

/// A digest line: a statement, who made it and the raw entry it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub text: String,
    pub by: String,
    pub entry: String,
}

/// A topic the participants split on, every position kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disagreement {
    pub topic: String,
    pub positions: Vec<Item>,
}

/// Sanitizer pass 2: the fixed schema a scribe fills in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Digest {
    #[serde(default)]
    pub round: u32,
    #[serde(default)]
    pub decisions: Vec<Item>,
    #[serde(default)]
    pub claims: Vec<Item>,
    #[serde(default)]
    pub disagreements: Vec<Disagreement>,
    #[serde(default)]
    pub open_questions: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Item>,
    /// What is new against the previous digest. Empty twice in a row stalls
    /// the discussion.
    #[serde(default)]
    pub delta: Vec<String>,
}

/// What the next round reads about this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoundSummary {
    /// A small round, passed on as written.
    Verbatim {
        round: u32,
        contributions: Vec<Contribution>,
    },
    /// A scribe's validated digest.
    Digest(Digest),
    /// A big round whose digest was refused (the scribe failed or its reply
    /// did not pass [`parse_digest`]): passed on as written after pass 1,
    /// with why. Nothing of the refused reply is kept.
    Fallback {
        round: u32,
        contributions: Vec<Contribution>,
        reason: String,
    },
}

/// Longest reason a [`RoundSummary::Fallback`] keeps, in characters.
pub const MAX_FALLBACK_REASON_CHARS: usize = 300;

impl RoundSummary {
    pub fn round(&self) -> u32 {
        match self {
            RoundSummary::Verbatim { round, .. } | RoundSummary::Fallback { round, .. } => *round,
            RoundSummary::Digest(d) => d.round,
        }
    }

    /// Whether the round added nothing: only a digest can say so (a fallback
    /// never stalls a discussion).
    pub fn delta_empty(&self) -> bool {
        matches!(self, RoundSummary::Digest(d) if d.delta.is_empty())
    }
}

/// Whether a round is small enough to skip the scribe.
pub fn is_small(contribs: &[Contribution]) -> bool {
    contribs
        .iter()
        .map(|c| c.text.chars().count())
        .sum::<usize>()
        <= VERBATIM_ROUND_CHARS
}

/// Read a scribe's reply as a digest of `round`, or say why it is refused.
/// Every line must name a participant of the round and one raw entry of the
/// round that this participant wrote; a disagreement needs two or more
/// positions from different participants; every contribution must appear in
/// at least one line.
pub fn parse_digest(
    raw: &str,
    round: u32,
    contribs: &[Contribution],
    secrets: &SecretSet,
) -> Result<Digest, String> {
    if raw.len() > MAX_REPLY_BYTES {
        return Err(format!("the digest is over {MAX_REPLY_BYTES} bytes"));
    }
    let mut d: Digest = serde_json::from_str(extract_json(raw))
        .map_err(|e| format!("the digest is not the expected JSON: {e}"))?;
    d.round = round;
    let by_entry: std::collections::BTreeMap<&str, &str> = contribs
        .iter()
        .filter(|c| c.round == round)
        .map(|c| (c.entry.as_str(), c.participant.as_str()))
        .collect();
    if by_entry.is_empty() {
        return Err(format!("round {round} has no contributions"));
    }
    let line = |s: &str| sanitize(s, secrets, MAX_LINE_CHARS).text.trim().to_string();
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    let mut check = |item: &mut Item, section: &str| -> Result<(), String> {
        match by_entry.get(item.entry.as_str()) {
            None => {
                return Err(format!(
                    "{section}: entry {:?} is not a contribution of round {round}",
                    item.entry
                ))
            }
            Some(who) if *who != item.by => {
                return Err(format!(
                    "{section}: entry {} was written by {who}, not {}",
                    item.entry, item.by
                ))
            }
            Some(_) => {}
        }
        item.text = line(&item.text);
        if item.text.is_empty() {
            return Err(format!("{section}: an empty line"));
        }
        referenced.insert(item.entry.clone());
        Ok(())
    };
    for (name, items) in [
        ("decisions", &mut d.decisions),
        ("claims", &mut d.claims),
        ("actions", &mut d.actions),
    ] {
        if items.len() > MAX_LINES {
            return Err(format!("{name}: more than {MAX_LINES} lines"));
        }
        for it in items.iter_mut() {
            check(it, name)?;
        }
    }
    if d.disagreements.len() > MAX_LINES {
        return Err(format!("disagreements: more than {MAX_LINES}"));
    }
    for dis in d.disagreements.iter_mut() {
        dis.topic = line(&dis.topic);
        if dis.topic.is_empty() {
            return Err("disagreements: an empty topic".into());
        }
        let who: BTreeSet<&str> = dis.positions.iter().map(|p| p.by.as_str()).collect();
        if dis.positions.len() < 2 || who.len() < 2 {
            return Err(format!(
                "disagreement {:?} needs positions from at least two participants",
                dis.topic
            ));
        }
        for p in dis.positions.iter_mut() {
            check(p, "disagreements")?;
        }
    }
    for (name, list) in [
        ("open_questions", &mut d.open_questions),
        ("delta", &mut d.delta),
    ] {
        if list.len() > MAX_LINES {
            return Err(format!("{name}: more than {MAX_LINES} lines"));
        }
        for s in list.iter_mut() {
            *s = line(s);
        }
        list.retain(|s| !s.is_empty());
    }
    for c in contribs.iter().filter(|c| c.round == round) {
        if !referenced.contains(&c.entry) {
            return Err(format!(
                "the digest drops {}'s contribution ({}): every voice must appear, a minority most of all",
                c.participant, c.entry
            ));
        }
    }
    Ok(d)
}

/// A reply may wrap its JSON in a fence or a sentence: take the outermost
/// object.
fn extract_json(raw: &str) -> &str {
    match (raw.find('{'), raw.rfind('}')) {
        (Some(a), Some(b)) if b > a => &raw[a..=b],
        _ => raw,
    }
}

/// The checker's call on one criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CriterionVerdict {
    pub met: bool,
    /// The raw entries that show it; required when `met`.
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// Read a claim-checker's reply: one verdict per criterion, in order. A
/// criterion called met needs evidence, and every cited entry must exist in
/// the discussion (`known_entries`). Without that the criterion is not met.
pub fn parse_checker(
    raw: &str,
    criteria: usize,
    known_entries: &BTreeSet<String>,
) -> Result<Vec<CriterionVerdict>, String> {
    if raw.len() > MAX_REPLY_BYTES {
        return Err(format!("the verdicts are over {MAX_REPLY_BYTES} bytes"));
    }
    let text = match (raw.find('['), raw.rfind(']')) {
        (Some(a), Some(b)) if b > a => &raw[a..=b],
        _ => raw,
    };
    let verdicts: Vec<CriterionVerdict> = serde_json::from_str(text)
        .map_err(|e| format!("the verdicts are not the expected JSON array: {e}"))?;
    if verdicts.len() != criteria {
        return Err(format!(
            "expected {criteria} verdicts, one per criterion, got {}",
            verdicts.len()
        ));
    }
    for (i, v) in verdicts.iter().enumerate() {
        if v.evidence.len() > MAX_LINES {
            return Err(format!(
                "criterion {}: more than {MAX_LINES} evidence entries",
                i + 1
            ));
        }
        if v.met && v.evidence.is_empty() {
            return Err(format!(
                "criterion {} is called met with no evidence",
                i + 1
            ));
        }
        if let Some(bad) = v.evidence.iter().find(|e| !known_entries.contains(*e)) {
            return Err(format!(
                "criterion {} cites {bad:?}, which is not an entry of this discussion",
                i + 1
            ));
        }
    }
    Ok(verdicts)
}

/// Why a discussion is handed back to the owner instead of continuing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// A Write is waiting for the owner's approval.
    PendingApproval,
    /// A disagreement only the owner can decide.
    OwnerDecision,
    Budget,
    MaxRounds,
    /// No new information for [`STALL_ROUNDS`] rounds.
    Stalled,
    /// Someone with the right to (the owner, or the orchestrator that
    /// started it) stopped it before it finished.
    Stopped,
}

/// What happens after a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "gate", content = "reason")]
pub enum Gate {
    /// Every acceptance criterion is met, on the checker's evidence.
    Report,
    Escalate(Reason),
    Continue,
}

/// What the gate looks at after round `round`.
#[derive(Debug, Clone, Copy)]
pub struct GateInput<'a> {
    pub round: u32,
    pub max_rounds: u32,
    pub tokens_used: u64,
    pub budget: u64,
    /// The checker's verdicts for the criteria, if it has run.
    pub verdicts: Option<&'a [CriterionVerdict]>,
    /// Rounds in a row (up to this one) whose digest had an empty delta.
    pub stalled_rounds: u32,
    pub owner_only_disagreement: bool,
    pub pending_approval: bool,
}

/// The gate, deterministic checks first. The order is fixed: an approval or
/// an owner-only decision hands over at once, then a checked success
/// reports, then the limits escalate, then a stall, else continue.
pub fn gate(g: &GateInput<'_>) -> Gate {
    if g.pending_approval {
        return Gate::Escalate(Reason::PendingApproval);
    }
    if g.owner_only_disagreement {
        return Gate::Escalate(Reason::OwnerDecision);
    }
    if g.verdicts
        .is_some_and(|v| !v.is_empty() && v.iter().all(|c| c.met && !c.evidence.is_empty()))
    {
        return Gate::Report;
    }
    if g.tokens_used >= g.budget {
        return Gate::Escalate(Reason::Budget);
    }
    if g.round >= g.max_rounds {
        return Gate::Escalate(Reason::MaxRounds);
    }
    if g.stalled_rounds >= STALL_ROUNDS {
        return Gate::Escalate(Reason::Stalled);
    }
    Gate::Continue
}
