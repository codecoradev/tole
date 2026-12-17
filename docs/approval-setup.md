# Approval setup: why it asks, and how to make it stop

tole asks before every tool call that is not a pure read. Three things stop the
asking: a **user-config allow list** (one file, once), a **per-invocation
`--allow`** (headless missions), or a **one-shot `[y/N]`** (that call, that
session). Destructive tools are covered by none of them.

## The three tiers

| Tier (`crates/tole-core/src/tool.rs`) | Behaviour | Allowlistable? |
|---|---|---|
| `ReadOnly` (`read_file`, `job_poll`, `cora_search`, …) | Auto-runs, never asks | n/a |
| `Write` (`write_file`, `edit_file`, `run_command`, `git`, `gh`, `job_start`, `todo_write`, every MCP tool, …) | Asks unless an allow pattern covers it | Yes |
| `Destructive` (`delete_file`) | **Always asks** on an interactive face | **Never** |

Three layers enforce the last row (`crates/tole-core/src/approval.rs`): the registry refuses to register a Destructive tool unless the approver is interactive, `AllowlistApprover` denies it before it looks at any pattern, and the host prompt asks regardless — `--yes` does not cover it either. The reasoning is in [threat-model.md](threat-model.md) ("Destructive is never allowlistable via the config") and [AGENTS.md §6](../AGENTS.md). A face with no interactive approver (`serve`, `acp`, `mcp`) does not register it at all; a mission that reaches one prompts, and with stdin at end of file it is denied and the mission stops.

**An approval is per call, never per tool.** The serve-face queue consumes it with `take_one_shot`, keyed by session id and call fingerprint (`crates/tole-cli/src/approvals.rs`); the CLI prompt asks again for the next call, and nothing is stored in the session — a resumed session asks again. Only an allow pattern in a config file stops a Write tool asking for good.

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

**flag > env > config > user config > default**, key by key; a higher layer replaces a list wholesale, never merges it. The one exception is `--allow`, which extends the profile `allow` list (#1493). Booleans (`plan_mode`, `no_auto_mcp`, `no_skills`) can only be turned **on** by a flag (`effective = flag || config`); nothing forces one off, so a config `true` goes away only with `--no-config` or by editing the file.

See also: [docs/approval-auto-mode.md](approval-auto-mode.md) (auto mode and `--yes`), [docs/approving-delegated-work.md](approving-delegated-work.md) (answering a delegated child), [docs/mobile-control.md](mobile-control.md) (approving from a phone).
