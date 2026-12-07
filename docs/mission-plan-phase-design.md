# A plan phase for a mission (design note, #1358)

Status: **decided, option C (owner, 2026-12-02): the pattern is documented in
[mission-patterns.md](mission-patterns.md) section 4 and no code is written.**
Option B stays described here as the way to a single command if it is ever
wanted; nothing in this note promises it. The note answers the five questions of
#1358. Where it says "today", the
statement was read from `develop` (2026-11-30); where it says "proposal", it is
a suggestion, not a fact.

Two earlier drafts of this note were wrong about the code and were corrected
after independent review. The first put the plan phase inside the mission loop
and said every piece existed; section 4 records why that fails. The second said
the process-boundary option avoids all of those problems; section 3 now says two
of them remain. Where this note can still be wrong, it says so.

## 1. Today

- `tole mission` refuses `--plan-mode`: "--plan-mode has no meaning for a
  mission (missions mutate by definition)" (`crates/tole-cli/src/main.rs`). The
  guard is lifted when the process looks like a delegated child
  (`spawned::may_plan`: a discussion participant or any delegation environment;
  in practice the host passes `--plan-mode` for a `consult` child, #994, and for a
  participant, #704). That check reads environment variables the host sets.
- Plan mode is a registry filter. `ToolRegistry::retain_read_only` drops every
  tool that is not `ReadOnly`; `retain_read_only_and(keep)` also keeps named
  `Write` tools (never `Destructive`). The filter is irreversible and
  `ToolRegistry` is not `Clone` (`crates/tole-core/src/tool.rs`).
- `tole run --plan-mode "<prompt>"` starts a normal session with that read-only
  registry and prints the final answer to stdout, after a `session: <id>` line.
  `POST /sessions {"plan_mode": true}` is the serve form. The flag belongs to the
  process that starts the session, not to the ledger.
- `run_mission_outcome` takes one registry by value and builds the provider once
  with that registry's specs (`mission.rs`). It registers `todo_write` (a `Write`
  tool) unconditionally (`register_todo(..., false)`), and the mission's system
  prompt is written once, in the session header, and tells the model to keep its
  plan in `todo_write` and to end with `MISSION_COMPLETE`. A resume reuses that
  header.
- With `--verify`, **every** `Final` answer runs the gate ("the ground truth
  every turn", `mission.rs`); `complete` needs a passing gate and a line that is
  exactly `MISSION_COMPLETE`. Without `--verify`, a `Final` without the marker
  queues "Mission continues... keep working the plan". `run_mission` exits nonzero
  for any status other than `complete`.
- A denied or unanswered approval ends the turn: `gate::authorize` runs before the
  intent entry is written, a refusal appends a turn error and a denial note and
  returns `TurnOutcome::ApprovalRequired` (`crates/tole-core/src/turn/mod.rs`),
  and the mission loop treats that as terminal (`mission.rs`, the `other =>` arm:
  status `stopped`). Nothing goes back to the model inside the loop, and a denied
  call leaves no intent entry. A headless mission needs the allow flags of the
  recipe in `docs/mission-patterns.md` section 1 (`--trust workspace --allow
  todo_write --allow 'job_*' --allow run_command --allow git`) or it stops at its
  first `todo_write`.
- On serve, an approval's allow resumes a session that is live in the server or a
  parked cron run; otherwise it answers `409` with `"resuming": false` and a text
  that says the owner can reopen the session as an ordinary session
  (`POST /sessions {"resume"}`) and send a new prompt (`serve.rs`). A
  `POST /missions` mission is neither a live session nor a cron run, and serve
  has no route that continues the mission loop. Discussions have
  `/discussions/{id}/resume`, which is the nearest precedent.
- Budgets default to 160 steps, 60 minutes and 4M tokens; `tole mission` has
  `--goal-file`, `--resume` and `--verify`.

## 2. The problem

An unattended mission that picks a wrong approach spends its whole budget before
anyone can say no. Plan mode shows an approach first, but only outside a mission.

Not a goal: a second model judging the plan (`docs/approval-auto-mode.md`), a new
approval mechanism, or a change to what the verify gate does.

## 3. Options

**C. Use what exists, document the pattern (no code).** The plan phase is an
ordinary read-only session and the approval is the owner starting the mission:

```bash
# 1. a read-only plan; the first line of stdout is `session: <id>`, delete it
tole run --plan-mode "Plan how to <goal>. Reply with the plan only, as a numbered list." > plan.md
# 2. read and edit plan.md: this review is the approval, and it is mandatory
# 3. the mission, with the plan file in the workspace as its input
tole mission --workspace . --trust workspace \
  --allow todo_write --allow 'job_*' --allow run_command --allow git \
  --verify ./check.sh --max-steps 120 "Execute the plan in plan.md" < /dev/null
```

The goal ("Execute the plan in plan.md") is recorded in the mission session and
in the `fact/mission` summary, and `plan.md` is a file in the workspace the owner
approved. Nothing runs without the owner's explicit command, so there is no
approval to bypass and no gate that `--yes` can turn into a no-op. Notes: the
goal is pinned in the system prompt of every request (`--goal-file` is capped at
64 KiB, a serve goal at 8000 characters), which is why the goal is one line and
the plan stays in a file; `check.sh` must be
reachable under the verify sandbox (in the workspace is fine, another directory
ends in exit 127, `docs/mission-patterns.md`); the plan phase keeps the `ReadOnly`
web tools where they are configured, so a page can steer text that then reaches
the mission, which is why reading and editing the plan is not optional. The costs:
two commands, a plan session separate from the mission session, and a plan phase
with no `run_command`, so it cannot check a build or a test. This needs a section
in `docs/mission-patterns.md` and nothing else.

**B. A plan-only mission run, then a resume (code).** The phase boundary is a
process boundary, so each run builds its own registry and provider, which removes
most of the problems of section 4. Two remain and must be designed:

- *The pinned prompt.* It is written once and reused by a resume, so a "plan only"
  prompt pinned at the start would still be there in phase 2. The proposal is to
  pin the normal mission prompt and carry the plan instruction in the first
  continuation message, as the `MISSION GOAL` continuation already does.
- *`todo_write`.* The mission registers it unconditionally, so the plan-mode
  filter would be undone. `register_todo` already takes a plan-mode argument, so
  the call has to become plan-aware.

What B is: `tole mission --plan-only` runs the loop with the plan-mode registry,
ends after the first `Final` with a new status `planned` (skipping the verify gate
for that run), and records the answer in `fact/mission_plan`; `tole mission
--resume ID` on a `planned` session runs phase 2 with the normal registry and a
continuation prompt, and the owner's act of resuming is the approval. Because
`run_mission` exits nonzero for every status but `complete`, a `planned` run would
exit nonzero unless that rule changes, which matters for `plan-only && resume`
scripts. The serve face is the open point: serve's mission start refuses a
plan-mode server, builds its roster with plan mode off and accepts a closed list of
keys, and has no route to continue the loop, so execution would be CLI-only (a row
in `docs/faces.md`) unless a `/missions/{id}/resume` route is added.

**A. The plan phase inside the loop (rejected).** See section 4.

Recommendation: **C now.** It needs no code and answers the problem for anyone
willing to run two commands. Build B only if the single-command, one-session
experience is worth the serve question and the two design points above; never A.

## 4. Why not a `propose_plan` tool inside the loop

The first draft proposed a single `Write` tool, `propose_plan`, in a
`retain_read_only_and` registry, approved through the existing approver, with the
loop switching to the normal registry afterwards. It does not work as written:

- **A denied plan is not a replan.** A denial returns `ApprovalRequired` and the
  mission settles `stopped` (section 1). A loop that replans, with a cap and a
  `plan_refused` status, is new loop logic. The denial note tells the model "do
  not repeat it unchanged", so a resume after a headless stop would tell it not to
  propose the plan the owner now wants to allow.
- **The plan is not a durable intent unless it is allowed.** The intent entry is
  written after `authorize`. A denied, unanswered or end-of-file plan leaves no
  intent, only an error entry and a note that names the tool, which is exactly
  the unattended case.
- **Serve cannot continue the loop.** An allow of the plan's approval answers
  `409` because the mission is not a live session; the owner could reopen the
  session as an ordinary session, but the phase switch lives in the mission loop.
- **The phase switch needs two registries and a new provider.** The registry is
  not `Clone`, the filter is irreversible, the provider is built once with one
  set of tool specs, and connected MCP servers would be started twice. The turn in
  which the plan is allowed keeps running with the phase 1 registry until the
  model answers.
- **The pinned prompt contradicts phase 1.** It says to keep the plan in
  `todo_write` and to end with `MISSION_COMPLETE`; phase instructions can only
  come from a continuation prompt.
- **Phase 1 finals are mishandled.** A line `MISSION_COMPLETE` in phase 1 can
  settle `complete` with no approval once the gate passes. A prose plan runs the
  verify gate on the plan text, which counts toward the verify failure cap, or,
  without `--verify`, is told to keep working.
- **The gate is by tool name, not by plan text.** `todo_write` in phase 1 is a
  second `Write` gate that a headless run hits first; an allow-list entry or
  `--yes` removes the gate; approvals are not stored across a resume.

## 5. The five questions

1. **Flag or separate command, on which faces?** C: neither, it is a documented
   pattern. B: a flag of `tole mission` (`--plan-only`), with serve limited to what
   serve's mission start can express until a mission-resume route exists (a
   `docs/faces.md` row).
2. **Where does the plan live?** C: a file in the workspace, the mission's goal
   line and the `fact/mission` summary. B: the `Final` assistant entry plus
   `fact/mission_plan`; a plan-only run also writes `fact/mission` with status
   `planned`, and the resumed run overwrites it. No new entry type is expected, and
   no ledger format change (a new status string and a new register key are the only
   additions).
3. **What approves it?** C and B: the owner's act of starting or resuming, never an
   approver call, so no allow list, `--yes` or `--trust` level can approve it by
   accident.
4. **Budget and rejection?** C: the plan session is outside the mission budget and
   the mission has its own, which is easy to explain. B: one budget for the
   session (the plan phase's steps and tokens stay in the usage ledger), and a
   rejected plan is simply a plan the owner does not resume. The existing patience
   values are configurable (`[mission] turn_cap_trips`, default 3; the verify cap
   is 3); a replan cap would be new.
5. **What may the plan phase read?** The plan-mode registry as it is: all
   `ReadOnly` tools, which includes web fetch and search where those are
   configured (and, for B only, the advisor if the mission registers it; `tole run
   --plan-mode` never does). The owner decides whether web access in the plan phase
   is wanted; the cost is that the plan cannot run a build or a test.

## 6. What implementing B would need

- `mission.rs` and `main.rs`: the plan-only mode, the `--plan-mode` guard, a plan
  instruction in the first continuation message, a plan-aware `register_todo`, the
  end after the first `Final` without the verify gate, the `planned` status and
  `fact/mission_plan`, the continuation prompt of the resumed phase, the exit rule
  of `run_mission`, and the verify preflight order (it runs before turn 0);
- `MissionConfig` gets a field; it has two construction sites (`main.rs` and
  `serve/missions.rs`), and the mission tests reach it through the CLI and HTTP;
- serve, if it should have it: the roster's plan-mode flag, the refusal of
  missions on a plan-mode server, the closed `KEYS` list and its error text, and
  `docs/mobile-control.md` line for `POST /missions`;
- `skill/outcome.rs` (`classify_mission` falls to Skip for an unknown status), the
  `tole-client` typed client and its schema, which enumerate statuses
  (`crates/tole-client`);
- `docs/faces.md` (the rows that say plan mode and missions are separate),
  `docs/mission-patterns.md`, CHANGELOG, and the README status line and
  `docs/epics.md` if a statement there goes stale;
- tests with the mock provider: the plan-only run sees no mutation tool (todo_write
  included), ends `planned` without running the verify gate, records the plan; the
  resume runs with the normal registry in the same session; a text-only `Final` is
  the plan; the exit code of a `planned` run.

## 7. Open points

- the status and flag names, whether a plan needs a size cap, and the exit code of
  a `planned` run;
- whether serve should get a mission-resume route at all (a larger decision than
  this note);
- whether discussion participants and `consult` children, which already run as
  `mission --plan-mode`, should share the plan-only code.
