//! The nested clap subcommand enums of `tole delegation`, `tole approvals`,
//! `tole discuss` and `tole config`.

use clap::Subcommand;

#[derive(Subcommand)]
pub(crate) enum SessionsAction {
    /// Move old, settled session files, unchanged, to a directory you name
    /// (#1020). Lists what it would move; moves only with --execute. Owner
    /// command: refused under an agent session.
    Archive {
        /// The archive directory, outside the sessions directory. Created
        /// owner-only if missing. No default.
        #[arg(long, value_name = "DIR")]
        to: std::path::PathBuf,
        /// Only sessions last written more than this many days ago.
        #[arg(long, value_name = "DAYS", value_parser = clap::value_parser!(u64).range(1..))]
        older_than: u64,
        /// Do the move (default: a dry run that changes nothing).
        #[arg(long)]
        execute: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum MissionAction {
    /// Steps, tokens and minutes a mission session used and has left, and
    /// why it stopped (#1494). Read-only: nothing is written or locked.
    Status {
        /// The mission's session id.
        id: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum DelegationAction {
    /// Approval requests of this workspace's delegated children.
    Approvals {
        #[command(subcommand)]
        action: ApprovalsAction,
    },
}

#[derive(Subcommand)]
pub(crate) enum ApprovalsAction {
    /// The pending requests (all of them with `--all`).
    List {
        #[arg(long)]
        all: bool,
    },
    /// One request in full: who asked, the chain, what it would do.
    Show { id: String },
    /// Allow ONE call of ONE request: shows it, then asks for the id typed
    /// back. The child runs the call once, if it is still waiting.
    Allow {
        /// The full request id (no prefix, no pattern).
        id: String,
        /// Skip typing the id back (the id above is the confirmation).
        #[arg(long)]
        yes: bool,
        /// Pin the content: 12 or more hex characters of the fingerprint
        /// `show` prints.
        #[arg(long, value_name = "HEX")]
        fingerprint: Option<String>,
    },
    /// Deny a request (no answer is a denial too).
    Deny { id: String },
}

/// `tole config <action>` — an enum so later parts can add variants.
#[derive(Subcommand)]
pub(crate) enum DiscussAction {
    /// Start a discussion and run it to its end (the gate reports or
    /// escalates; the budget and `--max-rounds` always stop it).
    Start {
        /// The question to settle.
        #[arg(long)]
        question: String,
        /// An acceptance criterion the claim-checker verifies. Repeat for
        /// more (1 to 12).
        #[arg(long = "criterion", required = true)]
        criteria: Vec<String>,
        /// A participant: a profile name from your user config. Repeat for
        /// more (any number; 8 is recommended, more only adds cost).
        #[arg(long = "participant", required = true)]
        participants: Vec<String>,
        /// Tokens the whole discussion may spend (a hard cap).
        #[arg(long)]
        budget: u64,
        /// Most rounds before an escalation (default 4, at most 10).
        #[arg(long)]
        max_rounds: Option<u32>,
        /// Discussion id (default: d-<unix seconds>).
        #[arg(long)]
        id: Option<String>,
        /// A background file inside the current folder, passed by reference:
        /// inline participants read a capped, sanitized excerpt (fenced as
        /// data), counted in the cost estimate. Repeat for more (at most 4).
        /// A path outside the folder, a symlink or a FIFO is refused. Only
        /// known secret values and token shapes are redacted (a .env-style
        /// file line by line): anything else in the file, such as a password
        /// in prose, goes as written to every inline participant's provider.
        /// Name only files you would paste into the question. A resume
        /// refuses a file that is gone or changed.
        #[arg(long = "file")]
        files: Vec<String>,
        /// A connected (MCP) tool the participants may use, as
        /// <server>.<tool> (e.g. nginjen.search); repeat for more (at most
        /// 8). The server must be in the `mcp_server` list of your config (or
        /// be the cora preset): the helpers are separate processes that do
        /// not get a `--mcp-server` flag. The tool name must need no change
        /// to be registered (letters, digits, `_`, `-`; the name `mcp_<server>_<tool>`
        /// is printed). With any, every participant
        /// runs as an independent read-only child (it cannot write or run
        /// programs) and the FIRST call of each tool in this discussion is
        /// asked of you in the delegation approvals queue (answer it with
        /// `tole delegation approvals list|allow|deny` from the same folder): allow
        /// covers that tool for this discussion only, never another one. It
        /// needs `[delegation] approvals = "owner"` in your user config.
        #[arg(long = "tool")]
        tools: Vec<String>,
        /// Ask the participants of a round at the same time instead of one
        /// after the other (at most 4 calls at once). They read the same as
        /// without it: the digest of the previous round, never each other's
        /// turn of the same round. Fixed for the whole discussion; the whole
        /// round's calls are reserved before the first one starts. Also
        /// TOLE_DISCUSSION_PARALLEL=1. Not with --tool.
        #[arg(long)]
        parallel: bool,
        /// Give every participant web searches (`web_search` only, no page
        /// fetch) through the search backend you configured
        /// (TOLE_WEB_SEARCH_URL, or NGINJEN_BASE_URL and NGINJEN_API_KEY; the
        /// built-in search is not used). A model that has read your question
        /// and files writes the queries. Also TOLE_DISCUSSION_WEB=1. Not with
        /// --tool.
        #[arg(long)]
        allow_web: bool,
        /// Searches each participant may make in the whole discussion (1 to
        /// 20, default 10); used up, it goes on without the web.
        #[arg(long = "web-budget-per-participant", value_name = "N")]
        web_budget: Option<u32>,
        /// Validate the contract and show what it may cost; call no model
        /// and write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Continue a discussion where its ledger stands (after a crash or a
    /// failed call). A finished one prints its outcome again.
    Resume {
        /// The discussion id.
        id: String,
        /// Add something for the participants (at most 12000 characters),
        /// handled like the question: sanitized, fenced as data, read by every
        /// later call. It changes no participant, tool, file, budget or round
        /// limit. An open discussion goes on with it; a closed one stays
        /// closed and a new discussion (`<id>-n2`) continues it, once, with
        /// what the original budget has left.
        #[arg(long)]
        note: Option<String>,
        /// With --note: show what it would start and what it may cost; call
        /// no model and write nothing.
        #[arg(long, requires = "note")]
        dry_run: bool,
    },
    /// List the discussions.
    List {
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Show one discussion: rounds, gate decisions, cost; never a raw
    /// contribution.
    Show {
        /// The discussion id.
        id: String,
        /// Print JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum ConfigAction {
    /// Validate `<cwd>/.tole/config.toml` (or --config) and print what was
    /// parsed plus the effective value and source of each applied key.
    /// Exits non-zero on any error.
    Check,
    /// Trust `<cwd>/.tole/config.toml` (or --config): shows the full
    /// content (and a diff vs the previously trusted version), then asks
    /// `[y/N]`. The approval is content-bound and stored outside the repo
    /// (`$CODECORA_HOME/tole/trusted-configs.json`).
    Trust {
        /// Skip the question (the content is still printed). Required
        /// when there is no terminal to ask on.
        #[arg(long)]
        yes: bool,
    },
    /// Forget the trust record for the config (no error if absent).
    Untrust,
    /// First-run setup (#1490): explain what asks, then write a commented
    /// user-config template (no key is set) once, after a `y`. Never touches
    /// an existing file; with no terminal it prints a hint and writes nothing
    /// unless `--yes` is given.
    Onboard {
        /// Write without asking (required where there is no terminal).
        #[arg(long)]
        yes: bool,
    },
}
