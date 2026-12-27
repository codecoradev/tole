# Running a mission unattended

`tole mission` chains turns toward a goal (see [Mission mode](../README.md#mission-mode)).
Started in the background, from CI or by a script, nobody is there to press
`y`, and two things decide whether it finishes: **which tools you pre-approve**
and **what `--verify` checks**. The first real coding mission (#1223: one function, an
index migration and tests, on 0.12.0, in the background) hit the `todo_write`
and `job_*` stalls, the goal required on `--resume` (no longer: it is read back
from the session), two budget ceilings and a verify gate that failed twice before it passed. The rest of this page is read
from the code of the tree at `develop` of 2026-11-26 (references are to it), not
observed in that run. What #1223 saw: the `todo_write` stall, the `job_*` stall,
the goal required on `--resume`, two ceilings and the gate failing twice.
Everything else here, the end-of-file behaviour included, is derived from the
code.

## 1. Approvals when nobody can answer

A mission asks for a Write the way `tole run` does: the allow list first, then
a `[y/N]` prompt on stdout with the answer read from stdin
(`InteractiveApprover::stdio` in `crates/tole-cli/src/approver.rs`; the prompt
and the read are `ask` in `crates/tole-cli/src/stdio_prompt.rs`, which denies on
end of file, on a read error and on any answer but `y` or `yes`, or `a` / `always` where the prompt offers "always allow", #1490). Two ways it
goes wrong headless:

- **stdin stays open and nobody types**: the mission waits at the prompt. It
  looks like a hang at step 1.
- **stdin is at end of file** (a closed pipe, `< /dev/null`): the read gives
  no answer and the call is denied (fail closed). A denied call ends the turn
  as `ApprovalRequired`, and the mission settles `stopped` and exits nonzero.
  stderr names the tool: `mission: turn settled: ApprovalRequired { name: "..." }`.

Start an unattended mission with `< /dev/null` so a missing pre-approval stops
it at once with a name, instead of waiting for ever. A `stopped` session stays
resumable (section 3).

`--yes` would end the question for every Write (`--yes` auto-allows each Write
tool, `run_command` and `git` included), so most unattended runs use a narrow
allow list instead. `Destructive` tools (`delete_file`) are never covered by
`--yes`, `--allow` or `--trust`: they always prompt, so with stdin at end of
file they are denied and stop the mission, and with stdin open they wait at the
prompt.

### What `--trust workspace` does not cover

`--trust workspace` is `read_only` plus `write_file` and `edit_file` inside
the `--workspace` jail (and not for dot-paths, build files or scripts, which
keep prompting; `crates/tole-cli/src/config/trust.rs`). It needs an explicit
`--workspace <dir>` that is not your home or `/`. Everything else a mission
normally does still asks:

| Tool | Risk | Covered by `--trust workspace`? | Add |
|---|---|---|---|
| `todo_write` | Write | no | `--allow todo_write` |
| `job_start` | Write | no (`job_poll`, ReadOnly, is) | `--allow 'job_*'` |
| `run_command` | Write | no | `--allow run_command`, or one command: `--allow 'run_command:cargo test *'` |
| `git` | Write | no | `--allow git` |
| `delete_file` | Destructive | never | nothing; it stops the mission |

`todo_write` matters most: the mission prompt tells the model to keep its plan
with it, so a mission without that allow stops at its first step.
`--trust internal` covers `todo_write` too, but also `uteke_*`,
`mcp_cora_*`, `agent_poll` and `tole_session_*`, and none of the file writers
and not `job_start` (it runs any command, #1545: pass `--allow job_start` to
let a mission start background jobs unasked); presets add up
(`--trust internal --trust workspace`).

The tool is called `git`. `--allow 'git_*'` is a glob over tool names and
matches no tool of this tree. Patterns are globs over tool names, with two
special forms, `run_command:<argv>` (matches the command by argument) and
`<tool>@workspace` (a resolved-path guard; `--trust workspace` is built on it),
and `!` to deny (README, "Useful flags"); a tool you did not name keeps asking.

### The recipe

```bash
cd /path/to/worktree
tole mission --workspace . --sessions-dir /path/to/sessions \
  --trust workspace \
  --allow todo_write --allow 'job_*' --allow run_command --allow git \
  --verify /usr/local/bin/mission-gate.sh \
  "<goal>" < /dev/null
```

- A long goal does not have to sit in argv, where `ps` shows it: write it to a
  file and pass `--goal-file goal.md` instead of `"<goal>"` (not both). `-`
  reads stdin, which is then at end of file for any approval prompt, so a
  missing pre-approval stops the mission as above (on a terminal tole prints a
  hint that it waits for Ctrl-D). The file is at most 64 KiB, UTF-8, must be a
  regular file, and has a leading byte order mark and its trailing line breaks
  dropped; an empty goal, in a file or on the line, is refused. The goal is
  pinned in the system prompt of every request, so keep it a goal and put the
  detail in a file the model reads.
- The gate runs as `sh -c <command>`, so it must be executable (`chmod +x`).
  Under the default sandbox on a bubblewrap host it sees only the system
  directories (`/usr`, `/bin`, `/lib*`, `/sbin`), the workspace and a fresh `/tmp`
  and `$HOME`; the gate's own directory is not bound. A gate in some other directory
  (`/home/x/gates`) is not there and ends in exit 127 on every run. Keep a
  tamper-proof gate in a system directory such as `/usr/local/bin`, or in the
  workspace's `.tole/` (bound read-only, but only while sandboxed), or set
  `verify = "off"` ([sandbox-design.md](sandbox-design.md) §9.4).
- `--allow` takes **one pattern per flag**: `--allow gh --allow git --allow 'git_*'`.
  In `--allow gh git 'git_*' ...` the second word is parsed as the goal and the
  third is a usage error (exit 2, nothing runs); a `hint:` line then shows the
  repeated form (#1538). With exactly two words and no other goal, `--allow gh git`
  parses: it is a mission whose goal is `git`.
- `--workspace` is the jail of the file tools. `run_command`, `git` and the
  `--verify` command run in the process's working directory, so start tole in
  the checkout you want changed. There is no `--worktree` flag.
- If `[sandbox.consumers]` in your user config turns a command consumer on
  (`run_command`, `job_start`, ...), the `git` tool refuses a linked git
  worktree and any layout other than a plain `.git` directory at the root
  ([sandbox-design.md](sandbox-design.md) §9.3). An implicit default `verify`
  does not count as a consumer written in config. Use a clone in that case.
- With cora (>= 0.20.0) on the PATH, attached automatically unless `--no-auto-mcp`, the
  review gate is on by default (`block`): a `git commit` (also through
  `run_command` or `job_start`) is refused until the staged diff has been
  reviewed. That is a tool refusal, not an approval stop, so the mission goes
  on and the model sees the refusal; if it repeats the identical commit three
  times in a row the loop guard trips, and a second trip without progress settles
  the mission `stopped`. The gate fails
  open on tooling trouble. Review before the commit, or pass `--review-gate off`
  (or `warn`) for the run (README, "Review gate before commit").
- A mission refuses `--on-pretool`, `--on-posttool`, `--on-turnend` and
  `--memory`.
- A project `.tole/config.toml` must be trusted before a headless run:
  without a terminal tole refuses an untrusted config and runs nothing
  (`tole config trust`; README, "Configuration (project and user files)").

## 2. The verify gate

`--verify <cmd>` (or `[mission] verify` in the config) is the only ground
truth a mission has. How the loop uses it (`crates/tole-cli/src/mission.rs`):

- It runs (`sh -c`) after every turn that ends in a final answer, not only
  when the model says it is done.
- The mission completes only when the command **exits 0 and** the same turn's
  final message has a line that is `MISSION_COMPLETE` on its own (trimmed). A
  pass without the marker keeps the mission going; the marker without a pass
  does too.
- On a failure the model gets `verify FAILED (exit N):` and the last 800
  characters of the command's output (stdout, then stderr), which it uses to
  fix the cause and try again. Three failures in one run end it as
  `verify_failed`; they add up and a pass does not reset the count. A run that
  does not finish in `--verify-timeout` seconds (default 300), or that cannot
  be spawned unsandboxed, counts as a failure and the model gets the error text
  instead of an output tail. A sandbox that exists but cannot run the gate is
  not a failure of the gate: see `verify_refused`.
- Without `--verify`, the marker alone completes the mission.

So: **always pass a gate whose only success path is exit 0.** A gate that
always exits 0 (`true`, `echo ok`, a script that swallows the test runner's
status) lets the model's own `MISSION_COMPLETE` through: a false completion
with a green exit code. tole warns about the two obvious cases and nothing
else, once at every start (a `--resume` included), on stderr, and goes on
(#1335; a warning is never a refusal, and a mission without a gate is a
legitimate throwaway run):

- ``mission: no --verify gate; MISSION_COMPLETE alone will settle this mission as complete``
- ``mission: --verify gate looks like it always succeeds (it ends with `|| true`); MISSION_COMPLETE will be accepted as verified``
  when the whole command (trimmed, a trailing `;` ignored) is empty, `true`,
  `:` or `exit 0`, or ends with `|| true`, `; true`, `|| :`, `; exit 0`,
  `|| exit 0` or `|| /bin/true`. The parentheses name the rule that matched,
  never the command: the command is not printed, because it may hold a
  credential and on `tole serve` stderr is a log.

This is a heuristic with known gaps, a fixed list and not a shell parser. It
does not parse comments (`cargo test # never || true` is flagged as written,
`cargo test || true # why` is missed), it does not follow `set -e` beyond
leaving the `;` forms alone when the script sets it (`set -e; cargo test; true`
is not flagged, since a failing `cargo test` stops it; `set -e; cargo test ||
true` still is), and it cannot see a wrapper script or a pipe that swallows a
status (`echo ok`, `cargo test | tee log`). A multi-line command is judged as
one text, by how it ends.

The same lines come out of `POST /missions` on `tole serve`, on the server's
stderr (the verify command is the owner's configuration there).

A gate worth passing:

- runs the real checks, such as `cargo test`, the linter and a build, and
  returns their status (`set -euo pipefail` in a script; no `| tee` that
  replaces it);
- fails when it cannot run what it checks (a missing test binary is a failure,
  not a skip);
- prints enough on failure to act on, since the tail of that output is all the
  model sees;
- lives outside the workspace when the model must not be able to change it. A
  script inside the writable workspace can be rewritten by the agent, and the
  sandbox does not protect it ([sandbox-design.md](sandbox-design.md) §9.4).

The gate has no secrets unless a `[secrets]` entry grants `verify` one. By
default it also runs sandboxed where it can (`[sandbox.consumers] verify` is
`optional`: sandboxed where bubblewrap works, unsandboxed with a warning on a
host with no sandbox at all): a `cargo` gate cannot see `~/.cargo` there, so
set `verify = "off"` in the user config or make the gate self-contained (README,
"Sandbox" in the status list at the top; [sandbox-design.md](sandbox-design.md)
§9.4). When a backend exists but cannot run the gate (a refused workspace
layout or grant, a launcher that fails), the mission stops as `verify_refused`,
never as a pass; only the default, on a host with no backend at all, falls back
to unsandboxed. A preflight checks the sandbox plan (backend, layout, grant)
before the first turn; it never checks that the gate path exists, and a
launcher that fails at run time stops the mission as `verify_refused` after a
turn.

## 3. Budgets, statuses and resuming

How a mission ended is its `status` (printed at the end, and in the
`fact/mission` register that `tole status` renders). Only `complete` exits 0.

| Status | Meaning | Next step |
|---|---|---|
| `complete` | marker declared and, with `--verify`, the gate passed | review the diff |
| `exhausted_steps`, `exhausted_tokens`, `exhausted_time` | `--max-steps`, `--max-tokens` or `--max-minutes` reached | resume with a larger `--max-steps` or `--max-tokens`; `--max-minutes` restarts per invocation anyway |
| `exhausted_turn_cap` | three turns in a row used the per-turn step cap (32 steps) without finishing and without progress | look at the transcript, then resume |
| `verify_failed` | the gate failed three times | read the last failure, fix the gate or the goal |
| `verify_refused` | the owner's sandbox could not run the gate | fix the sandbox setting |
| `stopped` | a turn settled for a reason the mission does not continue from: a denied approval, a second loop-guard trip without progress, a provider failure, an unknown tool, a blocked stop gate, a cancel, or the 120-poll budget | read the `mission: turn settled:` line on stderr |
| `error` | a storage failure or a loop error | the session file is the record |

A ceiling does not arrive unannounced (#1336): before a turn starts, the
first time tokens, steps or minutes pass 80% of their ceiling, tole prints one
stderr line for that resource and goes on, for example `mission: token budget at
83% (3.3M of 4.0M); steps 41/160; 17 of 60 minutes used`. Each resource is
reported once per start; a `--resume` that begins past 80% says so before its
first turn. It changes no settlement and does not compact.

A turn that hits the per-turn step cap does not end the mission: it gets a
"produce the deliverable now" nudge and the mission goes on; only the third such
turn in a row **without progress** ends it as `exhausted_turn_cap` (#1539).
Progress is read from the session ledger entries of that turn
(`mission/progress.rs`): a `write_file` or `edit_file` call that succeeded with
something new (an edit that leaves the file as it was, or a write that brings
back a text that an earlier write or edit of this session left or replaced
there, does not count; a text only seen by `read_file`, or another spelling of
the path such as an absolute one, is not recognised), or more
completed todos at the end of the turn than before it. Reads, refused edits and
`run_command` alone are not progress, and neither is an MCP tool, whose effect
tole cannot know. A capped turn with progress is not counted and resets the
count (stderr: `turn hit the 32-step cap (with progress, 0/3)`); a turn that
ends in a final answer resets it too, and the count starts again on `--resume`.
A mission that keeps writing is therefore bounded by its step, token and time
budgets, not by the turn cap. The count is the `[mission] turn_cap_trips`
config key (default 3, minimum 1, at most u32). The step budget is enforced
inside the turn: before each turn, the per-turn step cap is clamped to the
steps the mission has left (`--max-steps` minus the steps already used, at
most 32), so a turn that starts under `--max-steps` ends at that budget
instead of running a whole cap past it (the 120 polls of a model waiting on a
job are inside that cap too; they count as steps in the mission's total). The
token and time budgets are checked between turns, not inside one, so a turn
that starts under them runs to its own end: the overshoot is bounded by one
turn. The mission then ends as `exhausted_tokens` or `exhausted_time` at the
next check, unless that turn ends the mission itself first: a final answer
with `MISSION_COMPLETE` (`complete`), the poll budget or a second loop-guard
trip (`stopped`).

The loop guard ends a turn when the model makes the same call, same tool and
identical input, three times **in a row**. Editing, compiling and editing again is
not that, even with the same edit text, because another call comes between. A
mission does not stop at the first trip (#1539): the model gets one continuation
that names the call and tells it to re-read the target and change its approach
(stderr: `loop guard: ... one more try`). A second trip with no progress since
the first ends the mission as `stopped`; progress earns another try, but the
repeated call itself is never progress, even when it is a write that succeeds.
Identical polls of one job trip the guard at the poll limit (120), and that still
stops the mission at once.

The end of a mission also says what it did (#1539): `files written: 2 (src/a.rs,
src/b.rs)  commands run: 5`, over the whole session. The same figures are
`work.files_written`, `work.paths` (each path once as the model wrote it, at most 20) and
`work.commands_run` in the `fact/mission` summary, so `POST /missions` clients
read them in `summary`. Commands are the `run_command` and `job_start` calls that
ran, whatever they exited with, except one that the timeout stopped; a file a command wrote is not listed.
Every status reached inside the loop (`error` included) writes a summary to the
session; a failure before the loop (provider config, creating or opening the
session) returns an error and writes none. A stopped or exhausted mission can
be resumed.

### Resuming

```bash
tole mission --resume <session-id> --sessions-dir /path/to/sessions \
  --max-steps 320 --max-tokens 8000000 \
  --workspace . --trust workspace \
  --allow todo_write --allow 'job_*' --allow run_command --allow git \
  --verify /usr/local/bin/mission-gate.sh \
  < /dev/null
```

- **The goal is optional with `--resume`.** Left out, it is read back from
  the session: the mission prompt pins it in the session header between
  `<goal>` and `</goal>`, and that header exists even for a mission cut off
  before its first summary. The text comes back exactly as it was given, a
  goal that itself holds `</goal>` included. A session with no such block (a
  `tole run` session, say) is refused with a message that says to pass the
  goal. Give the goal on the line, or with `--goal-file`, and that text is
  used instead. On a resume the goal is not sent to the model again, since the
  original is pinned in the session's system prompt; it is recorded in the new
  summary and named in the advisor's context. The session keeps its pinned
  system prompt, which names the original `--verify` command: resume with the
  same gate. The session is looked up in `--sessions-dir` (the same one as the
  first run).
- **Approvals are not stored in the session.** Repeat `--trust` and `--allow`.
  If the mission stopped on a denied call, add the pattern it names.
- **Steps and tokens count the whole session**, from its durable usage
  ledger. A resume whose `--max-steps` or `--max-tokens` is at or under what
  the session already used is refused before the first turn (#1494), with the
  counter and the smallest value that leaves room: `mission: cannot resume
  <id>: 186/160 steps used; pass --max-steps >= 187`. Nothing is written to
  the session and the exit is nonzero. `--max-minutes` is the wall clock of
  one invocation, not of the session: each resume gets the full N again, so it
  needs no `+N` (`+7` reads as plain 7; #1518). The count of verify failures
  restarts with each resume too.
- **Extend instead of calculating** (#1494): `--max-steps +100` and
  `--max-tokens +2000000` mean 100 steps / 2,000,000 tokens MORE than the
  session already used, so a resume never needs the arithmetic against the
  hidden cumulative counters. On a fresh mission `+N` is just N. A plain
  number stays the ceiling of the whole session, the two forms mix freely
  (`--max-steps +100 --max-tokens 8000000`), and `+N` is only for these two
  flags (not for config keys). A malformed value (`++5`, `-5`, `5k`) is a
  usage error, exit 2.
- **`tole mission status <session-id> [-s DIR]`** (#1494) prints, read-only (the
  session file is replayed without the writer lock and nothing is written, so
  it is safe next to a running mission), `status:`, `steps:` and `tokens:`
  as used/ceiling/left with the flag value that resumes, `minutes:` of the
  last run, and `stalled:` with the last error of the session when it ended
  on one (for example the poll limit). The ceilings are those of the last
  run, from its summary; a session that never settled prints the used counts
  only. It needs no provider key. A goal that is literally the word `status`
  is given after a double dash, `tole mission -- status`, or with `--goal-file`. Give `-s` after the id (or before
  `mission`), not between `mission` and `status`.
- **What `--max-tokens` counts** (#1494): for every provider step recorded in
  the session ledger, the `prompt_tokens` the provider reports plus its
  `completion_tokens`, summed over the whole session (every resume, and the
  advisor's and the compaction's own calls, which are steps too). The prompt
  is the WHOLE request, sent again at every step, so the sum grows by about
  the context size per step; a prompt cache makes those tokens cheaper, not
  fewer, and cached tokens are a subset of `prompt_tokens` (OpenAI contract,
  and the `cached/prompt` ratio of the end-of-mission summary), never added on
  top. The same number feeds the `token budget at N%` warning, the
  `exhausted_tokens` check, the `tokens_in_out` field of `fact/mission` and
  the resume refusal. It is checked between turns, so the last turn may go
  past the ceiling. Two limits: a gateway that reports `prompt_tokens`
  without its cached part makes the count smaller than the request really was;
  and the first request of a retried full prompt-cache miss is billed by the
  provider but its usage is dropped from the ledger. A figure from a provider's
  invoice (cached and uncached added up, or counted per request) can therefore
  differ from this one; the ledger in the session file is the reference.
  `--max-steps` counts provider steps (rows of that ledger that carry provider
  usage); the 120 polls of a model waiting on a job are steps here too.
- **`turn settled: BudgetExhausted` is not a mission budget.** The mission's
  own budgets settle as `exhausted_steps`, `exhausted_tokens` or
  `exhausted_time`, with their own stderr line. A mission that stops with
  `stopped` and `turn settled: BudgetExhausted (the poll limit: 120 polls in
  one turn ...)` polled a job or a child 120 times within one turn: raising
  `--max-*` does not change that, resume it (the model restarts the wait in a
  new turn) or give it a longer-running way to wait.
- **Every run says what is left.** The start of a run (fresh or resumed)
  prints `mission: budget steps 26/160 (134 left); tokens 1.2M/4.0M (2.8M
  left); time 0/60 min (60 left, this run)`, and every line that ends or
  stalls the mission (a budget exhausted, the per-turn cap, `verify failed`,
  `verify refused`, `turn settled`) ends with the same figures.
- Defaults are 160 steps, 60 minutes and 4,000,000 tokens
  (README, "Mission mode").

### Keeping a long mission affordable

Each step sends the history again, so cost per step grows with the
transcript. tole compacts between turns once a prompt reaches `--compact-at`
(default 0.8) of the model's context window, which it learns from
`TOLE_CONTEXT_WINDOW` or the provider's `/models`. A gateway whose `/models`
reports no window never compacts on its own: set `TOLE_CONTEXT_WINDOW`
(README, `TOLE_CONTEXT_WINDOW`). Compaction follows the context window, not the
budget; nothing compacts because a ceiling is near.
Missions (`tole mission`) default to `low` reasoning effort when `--effort`,
`TOLE_REASONING_EFFORT`, and config `reasoning_effort` are unset; set any of
them for higher effort on hard tasks.

### Passing the effort down to children

A mission that delegates (`delegate` / `delegate_poll`) passes its reasoning
effort to its children (#1481). A child runs at the spawn call's `effort`
parameter when it has one, and otherwise inherits the parent's effective
effort — so a `tole mission` at the `low` default (#1474) runs its whole
tree at `low`, and `--effort high` runs it at `high`. Because the inherited
effort reaches the child as a flag, it beats the child's own
`TOLE_REASONING_EFFORT` and config `reasoning_effort`; set `effort` on the
spawn call to give one child a different level. A parent with no effort
configured (a chat session that delegates, say) launches children with no
flag: they keep their own chain, exactly as before.

## 4. Plan first, then run

A mission that picks a wrong approach spends its whole budget before anyone can
say no, and `tole mission` has no plan phase of its own: it refuses
`--plan-mode` ("missions mutate by definition"). The pattern that works today
needs no new flag. The plan is an ordinary read-only session, and the approval
is you starting the mission (the reasoning and the options that were rejected
are in [mission-plan-phase-design.md](mission-plan-phase-design.md), #1358):

```bash
cd /path/to/worktree

# 1. A read-only plan. `tole run` prints `session: <id>` first (and `name: ...`
#    with --name): delete those lines, the rest is the plan.
tole run --plan-mode \
  "Plan how to <goal>. Reply with the plan only, as a numbered list." > plan.md

# 2. Read and edit plan.md. This review is the approval, and it is not optional.
#    If step 1 exited nonzero (provider failure, budget, cancel) the plan is not
#    finished: plan.md then holds only the `session:` line, so do not run step 3.

# 3. The mission, with the plan file in the workspace as its input.
tole mission --workspace . --trust workspace \
  --allow todo_write --allow 'job_*' --allow run_command --allow git \
  --verify ./check.sh --max-steps 120 \
  "Execute the plan in plan.md" < /dev/null
```

- **The approval is your own command.** Nothing in the second step runs
  without you starting it, so there is no approval for an allow pattern,
  `--yes` or a trust preset to answer by accident. Edit the plan before step 3:
  the model follows the file, not the text it first produced.
- **Keep the goal one line and the plan in the file.** The goal is pinned in the
  system prompt of every request (see the recipe above); `plan.md` is read by
  the model like any other workspace file. Keep `plan.md` out of the commit
  (for instance in `.git/info/exclude`) if you do not want it in the history.
- **Pass `--plan-mode` on the command line of step 1, not in a config file.** A
  mission refuses a `plan_mode` that arrives from the config (README,
  "Configuration (project and user files)"), so a user or project config that sets it would stop step 3.
- **`./check.sh` must be reachable under the verify sandbox**, so keep it in the
  workspace; another directory ends in exit 127 (section 1, "The recipe").
- **What the plan phase can and cannot do.** It has every `ReadOnly` tool,
  including web fetch and search where those are configured, so a page it read
  can steer the text that then reaches the mission: this is why reading and
  editing `plan.md` is part of the pattern. It has no `run_command`, so it
  cannot try a build or a test while planning.
- **Budgets are separate.** The plan session is outside the mission's budget;
  the mission has its own (section 3).

A single-command variant (a plan-only mission run that a later `--resume`
executes) was considered and is not built: it needs a plan-aware `todo_write`,
a new status and an answer for serve, which has no route that continues a
mission. See the design note, section 3.

## 5. Temporary files: use the session scratch directory

A mission that stages a helper script, a scan result or a download outside the
workspace has nowhere safe to put it: `/tmp` is not cleaned, and the agent cannot
clean it itself, because a recursive `rm` rooted outside the workspace is refused
(threat model, RC-1). Since #1491 every session has a scratch directory the
harness owns:

- **Where.** `<tole data dir>/scratch/<session id>/` (`$CODECORA_HOME/tole/` when
  that is set), outside every workspace, created on first use with mode 0700.
- **How the agent finds it.** `run_command` sets `TOLE_SCRATCH` to it for the
  command it runs, and the tool's description tells the model to use it instead
  of `/tmp`. There is no shell, so `$TOLE_SCRATCH` in an argument is not
  expanded: a command reads the variable itself (`python3 -c ...`,
  `sh -c 'cp x "$TOLE_SCRATCH"'`), or the agent learns the path once with
  `printenv TOLE_SCRATCH`.
- **Who removes it.** The harness, never an agent tool call: when the session's
  registry goes (the mission ends, a `tole serve` session is closed or the server
  stops, a `tole run` ends) and, for a session whose process was killed, the next
  session that uses a scratch directory removes the directories idle for more than
  7 days. After a clean end the directory is gone, so a resumed session starts
  with a new empty one; after a crash it was never removed, and the resumed session
  (same id) reuses it, old contents included (the sweep skips the current id).
  Every removal is confined to the scratch root: a link or an odd name there is
  refused, never followed.
- **Where it is not set.** Not when the `run_command` sandbox consumer is on (the
  sandbox hides the data directory; its own `/tmp` is private and goes with the
  command), not for `job_start`, and not on `tole mcp` / the MCP-over-HTTP file
  tools, which run no session. Without it the agent keeps temporary files inside
  the workspace, where `rm -rf` of a relative path is an ordinary `Write` call;
  a scan script has no business being committed, so ignore or delete it before
  the mission's verify gate and its worktree-hygiene checks run.

The guard itself is unchanged, with one narrow exception (RC-1 row of the
[threat model](threat-model.md)): a recursive `rm` is let through to the normal
approval gate when every target is a file or directory the session itself created
with `write_file`. Those files are inside the workspace (the file tools are
jailed to it), so this covers, for example, `rm -rf /abs/path/to/ws/scan.sh`,
which RC-1 would refuse for being absolute. A file made through `run_command`,
a pre-existing file, another session's file and a directory that holds anything
else stay refused. On a file system that reports no
birth time the exception never applies.

When such an `rm` asks for approval, the request says so (#1517): `note: this rm
is normally refused; it is let through only because this session created
everything it names.` It comes before the command (in the TUI prompt on
rows of its own), so the text of a command cannot imitate it, on every face that asks (the plain prompt, the TUI, the
`serve` queue, ACP, a relayed child approval). It is only information: the check runs again when the command runs. An `rm` your own
allow list already covers does not ask, so it shows no note.

The exception does not cover `/tmp` (unless the workspace itself is there): the
file tools cannot write outside the workspace, so nothing out there is ever
recorded as the session's own, and `rm -rf /tmp/x` stays refused. The scratch directory is the answer for
temporary files, and it needs no `rm` at all.

The exception is a check followed by a separate `rm`, not one atomic step. What
another process puts into a covered directory between the two is deleted with
it, so do not let a detached job write into a directory the agent is about to
remove (the residual is in the RC-1 row of the threat model).

## See also

- [approving-delegated-work.md](approving-delegated-work.md): a child that
  `delegate` starts is a headless run too, and can ask the owner instead of
  being denied when `[delegation] approvals` is on.
- [crash-resume.md](crash-resume.md): what a kill leaves in a mission session
  and what recovers it (`tole resume <id>` first, then `tole mission --resume`).
- [mission-plan-phase-design.md](mission-plan-phase-design.md): why a plan
  phase is a pattern and not a flag (#1358).

## What is not here

The one open ask of #1223 that needs code, not a page, is compaction as a budget
ceiling nears: a design question of its own, because compaction follows the
context window, not the budget, and would change what the model sees. The
recipe of this page is also in `tole mission --help`, the goal is optional with
`--resume` (or `--goal-file`), and tole warns at the start about a missing or
trivial gate and once per resource as a ceiling nears; this page and the flags
above are the rest of the answer.
