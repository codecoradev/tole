# Approval setup: why it asks, and how to make it stop

tole asks before every tool call that is not a pure read. At a terminal the
built-in **`routine` preset** already skips the prompt for a few routine calls.
Beyond that, three things stop the asking: a **user-config allow list** (one
file, once; the prompt's `a` answer adds to it), a **per-invocation `--allow`**
(headless missions), or a **one-shot `[y/N]`** (that call, that session).
Destructive tools are covered by none of them.

## The three tiers

| Tier (`crates/tole-core/src/tool.rs`) | Behaviour | Allowlistable? |
|---|---|---|
| `ReadOnly` (`read_file`, `job_poll`, `cora_search`, …) | Auto-runs, never asks | n/a |
| `Write` (`write_file`, `edit_file`, `run_command`, `git`, `gh`, `job_start`, `todo_write`, every MCP tool, …) | Asks unless an allow pattern covers it | Yes |
| `Destructive` (`delete_file`) | **Always asks** on an interactive face | **Never** |

Three layers enforce the last row (`crates/tole-core/src/approval.rs`): the registry refuses to register a Destructive tool unless the approver is interactive, `AllowlistApprover` denies it before it looks at any pattern, and the host prompt asks regardless — `--yes` does not cover it either. A deny pattern (`!delete_file`, `!*`) does reach it: it refuses the call before any prompt (#1548), so a deny is final for every risk. The reasoning is in [threat-model.md](threat-model.md) ("Destructive is never allowlistable via the config") and [AGENTS.md §6](../AGENTS.md). A face with no interactive approver (`serve`, `acp`, `mcp`) does not register it at all; a mission that reaches one prompts, and with stdin at end of file it is denied and the mission stops.

**An approval is per call, never per tool.** The serve-face queue consumes it with `take_one_shot`, keyed by session id and call fingerprint (`crates/tole-cli/src/approvals.rs`); the CLI prompt asks again for the next call, and nothing is stored in the session — a resumed session asks again. Only an allow pattern in a config file stops a Write tool asking for good.

## Built-in defaults at a terminal: the `routine` preset (#1490)

With no configuration at all, `run`, `chat` and `resume` with stdin AND stdout on a terminal, and the TUI, add the trust preset `routine` (`crates/tole-cli/src/config/trust.rs`). It allows, without a prompt:

- the `git` tool (no push, redacted output) and `todo_write`;
- `write_file@workspace` and `edit_file@workspace`: the path guard still asks for dot-paths (`.git`, `.github/`, `.envrc`, ...), any path with a `target` component, build and task files (`build.rs`, `Cargo.toml`, `Makefile`, `package.json`, ...), instruction files and scripts;
- ten exact `run_command` lines, no extra argument: `cargo build`, `cargo build --workspace`, `cargo test`, `cargo test --workspace`, `cargo check`, `cargo check --workspace`, `cargo clippy`, `cargo clippy --workspace --all-targets`, `cargo fmt`, `cargo fmt --all`.

It does not cover `gh`, `job_*`, any `run_command:git ...` or `cora ...`, any other program, shell or interpreter, or `delete_file`. A run without a terminal (CI, a pipe, `</dev/null`, `--prompt-file -`) and the headless faces (`mission`, `serve`, `mcp`, cron) get none of it; `--trust routine` opts one in. A child the session starts (`delegate`, `agent_start`) and a cron job it creates never inherit these implicit defaults (#1547): they run with nobody watching, so they get your own `allow` entries, every deny and every preset you named yourself (`--trust internal`, ...); an explicit `--trust routine` (or `trust = ["routine"]`) is your choice for every run and is inherited. `trust = ["none"]` (or `--trust none`) turns it off; a `!pattern` in `allow` narrows it, since a deny wins over every allow. Your own `allow` is **added** to it, never replaced by it. `tole config check` prints whether it is ON or OFF.

`cargo build` and `cargo test` run the repository's `build.rs` and tests, which the agent may have just written: review its changes as you would a pull request.

## The `a` (always) answer

Where the prompt can offer it, it reads `[y/a/N]` and shows the exact pattern and the file it goes to. `a` allows this call, adds the pattern to this session's list at once and saves it to the **user config** (`crates/tole-cli/src/approval_grant/`). If the save fails, the call is still allowed for this session only, and the prompt says so. In the TUI, `a` must be pressed twice, each time after the prompt has gone 400 ms without a key, so a key typed ahead of the prompt never saves a pattern (#1542, `docs/tui.md`); the stdio prompt needs a whole line and Enter, typed after its question is shown.

- **What is offered** (a positive list, derived by code from the request, never from text the model wrote): `todo_write`, `git`, `write_file@workspace`, `edit_file@workspace` (the path guard keeps asking for guarded paths), and for `run_command` **exactly the argv shown**, no wildcard, only for a bare program among `cargo`, `ls`, `cat`, `head`, `tail`, `wc`, `grep`, `rg`, `stat`, `which`. An argument with a `/`, `..`, a glob or shell character, or an option that writes a file, reads configuration or runs another program (`-o`, `--config`, `--manifest-path`, `--target-dir`, `--pre`, ...) gets no offer, nor do `cargo install`, `publish`, `run`, `bench` and the like. Every other tool (`gh`, `job_start`, `delegate`, MCP tools, ...) gets no offer; write its pattern by hand.
- **Never `Destructive`.** `delete_file` is never offered.
- **Only for a human at a terminal**: stdin and stdout of the stdio prompt are terminals, or the TUI. Elsewhere `a` is a denial. A process an agent session started (`TOLE_UNDER_SESSION` / `TOLE_AGENT_DEPTH`, #684) is never offered it.
- **Nothing typed ahead answers the plain prompt** of `run`, `chat` and `resume`, with or without an `a` offer (#1516, #1591, Linux and macOS). The request is printed first; the question follows once no line has arrived for 400 ms. Everything typed or pasted before the question is dropped, a `y` without Enter included, and the prompt says how many lines that were (the rest of a message pasted into `chat` is then lost, not sent). Input that is still arriving after 3 seconds, a waiting Ctrl+D, or a terminal that is not in line mode (`stty -icanon`) denies, and the prompt says why. The rest of a paste that pauses for longer than the 400 ms is not covered. On Windows nothing is dropped. Piped input is never touched.
- **Builds without the `shell-tools` feature** offer it too, for `todo_write`, `write_file@workspace` and `edit_file@workspace`; they have no `git` or `run_command` tool to offer.
- **Where it saves**: without `--profile`, the top-level `allow`; with `--profile <name>`, `[profiles.<name>] allow`. A profile with no `allow` yet is seeded with the top-level list first, because a non-empty profile list replaces the top-level one. The file is edited as text (comments stay), the result is parsed back and must equal the old config plus that one pattern, or nothing is written.
- **Two `tole` at once**: every `tole` command that edits the user config (`a`, `tole hook add|remove`, `tole sandbox set`, `tole pack apply`, `tole config onboard`) holds an exclusive lock on `config.toml.lock` next to it from the read to the rename, so none loses another's edit (#1516). The empty lock file stays there. A lock still taken after 5 seconds is an error (the call is then allowed for this session only), never a hang. A text editor does not take the lock: a file that changed since it was read is not overwritten, but a save in the microseconds between that check and the rename is lost.
- **Where it applies**: every face that reads the user config, `mission`, `serve`, `mcp` and cron included, not only the terminal where you answered. Remove the entry from the file to take it back.

## `tole config onboard`

Explains what asks and, after one `y` at a terminal (or with `--yes`), writes a **comments-only** user config template: it sets no key, because a key there (`allow`, `trust`) would reach every headless face too. It only ever creates the file (exclusive create, mode 0600): an existing file is never touched. Without a terminal and without `--yes` it prints a hint and writes nothing; it refuses under an agent session. While no user config exists, `run`, `chat`, `resume` and the TUI print one hint line on stderr (only for a human at a terminal); any file at the user config path silences it.

## One-time setup: all tools stop asking

In the **user config**, `$CODECORA_HOME/tole/config.toml` (default `~/.codecora/tole/config.toml`) — one file, written once, read by every `tole` command in every repository:

```toml
allow = ["gh", "git", "git_*", "run_command", "todo_write", "job_*", "cora"]

[sandbox.consumers]
verify = "off"
```

- The top-level `allow` applies to every command. `[profiles.<name>]` is a persona selected with the global `--profile <name>` (there is no default profile: without `--profile` no `[profiles]` table is read), and a non-empty profile `allow` replaces the top-level one. The list holds **globs over tool names** (`*` = any run of characters): `git_*` covers `git_add`, `git_commit`, …; `job_*` covers `job_start`, `job_poll`; `run_command:<argv pattern>` allows one command only; `!x` denies and wins.
- `[profiles]` is **user config only** — a project's `[profiles]` is ignored, so a cloned repository cannot hand you one.
- `sandbox.consumers.verify = "off"` silences the "verify runs UNSANDBOXED" warning on hosts without bubblewrap ([docs/sandbox-design.md](sandbox-design.md) §9.4).

`tole config check` validates both files, prints each key's effective value and source, and exits non-zero on a schema error; its `trust:` line is about the **project** file only — the user config needs no trust record because it lives outside any repository.

## Project config = narrowing only

`<repo>/.tole/config.toml` is loaded by every command (except `config`, `upgrade`, `approvals`), but it is untrusted input: anyone who can commit to the repo can edit it.

1. **Trust is content-bound.** The first time tole finds the file it prints the content (and a diff against the previously trusted version) and asks `[y/N]`; a `y` stores a byte-for-byte snapshot in `$CODECORA_HOME/tole/trusted-configs.json`, outside the repo. A later edit is `CHANGED` and asks again (`tole config trust` records it — `--yes` skips the question but still prints the content; `untrust` forgets it). A non-interactive run with an untrusted or changed file fails closed, naming the command to run.
2. **It cannot widen.** `profiles`, `redaction_allowlist` and the hooks are **user config only**; `review_gate` can be kept or tightened, never loosened; the router may only set `enabled = false` or a narrower `allow_tiers` (`crates/tole-cli/src/config/render.rs`). An explicit `--config <path>` is trusted without a record; `--no-config` ignores every file. Use it for per-repo defaults, never for the list that ends your prompts.

## Headless missions

A mission has no terminal, so a Write no allow pattern covers settles `ApprovalRequired` and stops:

```
mission: turn settled: ApprovalRequired { name: "gh" }   # log: approval required / tool: gh [Write]
status: stopped
```

- **Do not call the tool.** If the mission only needs information (an issue body, a PR description), embed it in the brief instead of letting the model fetch it.
- **Allow it for that invocation.** Every subcommand has its own `--allow`. Its patterns are **added to** the selected profile's `allow` list (profile entries first, flag extras after, duplicates dropped), so a short flag list cannot drop what your user config already allows (#1493):

  ```bash
  tole mission --allow 'gh' --allow git --allow 'git_*' --allow run_command \
    --allow todo_write --allow 'job_*' "<goal>" < /dev/null
  ```

  `< /dev/null` makes a missing pre-approval stop the mission at once with a name instead of waiting at a prompt nobody answers. Quote globs.

A stopped mission is resumable, and **approvals are not stored in the session**: `tole mission --resume <id> --sessions-dir <dir> --allow 'gh' … < /dev/null`, adding the pattern the stop line names. More: [docs/mission-patterns.md](mission-patterns.md) §1.

## What still asks after setup

- **`delete_file`** (Destructive). No pattern, trust preset or `--yes` covers it, and none should: it is the one irreversible call in the roster, and the guarantee that no config file — yours or a repository's — can make it silent is worth one prompt. A mission that needs a file gone can `git rm` through the `git` tool: reviewed, and revertable.
- **A tool no pattern names.** That is the gate working. Add a glob once you have seen what it does; `allow = ["*"]` also silences the next tool you have not reviewed.

## Precedence

**flag > env > config > user config > default**, key by key; a higher layer replaces a list wholesale, never merges it. The exceptions are `--allow`, which extends the profile `allow` list (#1493), and trust presets (`routine` included), whose patterns are appended to the effective `allow`. Booleans (`plan_mode`, `no_auto_mcp`, `no_skills`) can only be turned **on** by a flag (`effective = flag || config`); nothing forces one off, so a config `true` goes away only with `--no-config` or by editing the file.

See also: [docs/approval-auto-mode.md](approval-auto-mode.md) (automatic review of unanswered `tole serve` approvals: the `[approvals.auto]` keys are read from the user config, but no class of call is released, so in this version no judge runs and nothing is approved by it), [docs/approving-delegated-work.md](approving-delegated-work.md) (answering a delegated child), [docs/mobile-control.md](mobile-control.md) (approving from a phone).
