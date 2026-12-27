//! What a discussion may cost and what to know before it runs, as text for the
//! owner (or the model that starts one).

use tole_core::discussion::{self, Background, Contract};

use super::{host, web};

/// What the dry run and the start say about the content of background files,
/// whether or not anything was replaced: what is redacted is only what tole
/// can recognise.
const NOTE: &str = "Secrets: only known values and token shapes are redacted from the \
files (a `.env`-style file is redacted line by line); anything else in a file, such as a password in \
prose or in a config file, goes as written to the provider of every inline participant. Name only \
files you would paste into the question.";

/// What the discussion may cost, before it runs: the budget is a hard cap
/// (every call is reserved in the ledger before it runs), the rounds and
/// calls are the most the contract allows, and the cost of a round grows
/// with the number of participants ([`host::round_floor`]).
pub fn cost_plan(c: &Contract) -> String {
    cost_plan_with(c, &[])
}

/// [`cost_plan`] for a contract whose inline voices also read `background`:
/// the excerpts are in every participant's request, so they are in the
/// estimate and listed. Helpers with tools read the files themselves, so for
/// them the files are only named (#1582).
pub fn cost_plan_with(c: &Contract, background: &[Background]) -> String {
    let n = c.participants.len();
    let floor = host::round_floor_with(c, background);
    let fit = match c.budget_tokens / floor.max(1) {
        0 => format!(
            "This budget does not fit one round of {n} participants (about {floor} tokens \
             reserved)."
        ),
        k => format!(
            "This budget covers about {} round(s) at that floor.",
            k.min(u64::from(c.max_rounds))
        ),
    };
    let q_chars = c.question.chars().count();
    let tools = if c.tools.is_empty() {
        String::new()
    } else {
        format!(
            "Helper tools: {}. Every participant runs as an independent read-only child (at \
             least {} tokens reserved per turn), and the first call of each tool is asked of you \
             in the delegation approvals queue (`tole delegation approvals list|allow|deny`, from the same folder): allow covers that tool for this \
             discussion only.\n",
            c.tools.join(", "),
            host::INDEPENDENT_MIN_TOKENS
        )
    };
    let engine = web::plan_lines(c);
    let files = if background.is_empty() {
        String::new()
    } else if !c.tools.is_empty() {
        let list: Vec<&str> = background.iter().map(|b| b.path.as_str()).collect();
        format!(
            "Background files, which every participant reads itself: {}. They are not sent with \
             its task and not counted in the estimate below; a file it reads goes to its \
             provider, so name only files you would paste into the question.\n",
            list.join("; ")
        )
    } else {
        let list: Vec<String> = background
            .iter()
            .map(|b| {
                format!(
                    "{} ({} characters shown{}{})",
                    b.path,
                    b.text.chars().count(),
                    if b.truncated {
                        ", cut to the excerpt cap"
                    } else {
                        ""
                    },
                    if b.redacted { ", values redacted" } else { "" },
                )
            })
            .collect();
        format!(
            "Background files, read by every inline participant each round and counted in the \
             estimate below: {}.\n\
             {NOTE}\n",
            list.join("; ")
        )
    };
    format!(
        "Discussion `{}`: {} participants ({}), up to {} rounds, up to {} model calls \
         (each round: one per participant, a scribe and a claim-checker; the one retry of a call \
         that times out comes on top).\n\
         Question: {q_chars} characters (about {} tokens), sent with every call and counted \
         in the estimate below.\n\
         {files}{tools}{engine}\
         Estimate: a round reserves at least {floor} tokens ({n} participant calls and a \
         claim-checker, plus a scribe for a large round); {fit}\n\
         Budget: {} tokens, a hard cap: a call that does not fit stops the discussion \
         with an escalation.",
        c.id,
        n,
        c.participants.join(", "),
        c.max_rounds,
        web::max_calls(c),
        c.question.len() / 4,
        c.budget_tokens
    )
}

/// What to tell the owner (or the model) before the discussion spends
/// anything, as lines: the participant advice when there are more than
/// [`discussion::RECOMMENDED_PARTICIPANTS`], and a warning when the budget
/// cannot fit one round. Neither refuses the discussion.
pub fn advice(c: &Contract) -> Vec<String> {
    advice_with(c, &[])
}

/// [`advice`] with the background files the voices read counted in the floor.
pub fn advice_with(c: &Contract, background: &[Background]) -> Vec<String> {
    let mut out: Vec<String> = discussion::participants_advice(c.participants.len())
        .into_iter()
        .collect();
    // A helper child is reserved at least this many tokens a turn (#1039).
    let helpers = c.participants.len() as u64 * host::INDEPENDENT_MIN_TOKENS;
    let warned = out.len();
    if !c.tools.is_empty() && c.budget_tokens < helpers {
        out.push(format!(
            "helpers with tools are independent children, each reserved at least {} tokens a \
             turn: the budget ({} tokens) does not fit one round of {} of them ({helpers} \
             reserved), so the discussion will stop with a budget escalation in round 1",
            host::INDEPENDENT_MIN_TOKENS,
            c.budget_tokens,
            c.participants.len()
        ));
    }
    let floor = host::round_floor_with(c, background);
    // One warning is enough when the helpers' turns alone do not fit.
    if out.len() == warned && c.budget_tokens < floor {
        out.push(format!(
            "the budget ({} tokens) does not fit one round of {} participants (about {floor} \
             reserved): the discussion will probably stop with a budget escalation in round 1",
            c.budget_tokens,
            c.participants.len()
        ));
    }
    out
}
