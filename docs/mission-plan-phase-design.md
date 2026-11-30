# A plan phase for a mission (design note, #1358)

Status: **proposal, for the owner's decision. No code is written or promised by
this note.** It answers the five questions of #1358. Where it says "today", the
statement was read from `develop` (2026-11-30); where it says "proposal", it is
a suggestion, not a fact.

An earlier draft of this note proposed running the plan phase inside the mission
loop with a `propose_plan` tool and said every piece already existed. An
independent review against the code showed that is not so: section 4 records
what is wrong with that design, and sections 3 and 5 recommend something much
smaller.

## 1. Today

- `tole mission` refuses `--plan-mode`: "--plan-mode has no meaning for a
  mission (missions mutate by definition)" (`crates/tole-cli/src/main.rs`).
  The guard is lifted only for the hosts' own spawns: a discussion participant
  (#704) and a delegated `consult` child (#994), which the host launches as
  `mission --plan-mode` (`spawned::may_plan`).
- Plan mode is a registry filter. `ToolRegistry::retain_read_only` drops every
  tool that is not `ReadOnly`; `retain_read_only_and(keep)` also keeps named
  `Write` tools (never `Destructive`). The filter is irreversible, and
  `ToolRegistry` is not `Clone` (`crates/tole-core/src/tool.rs`).
- `tole run --plan-mode`, `tole chat --plan-mode` and `POST /sessions
  {"plan_mode": true}` start a normal session with that read-only registry. The
  flag belongs to the process that starts the session, not to the ledger.
- `run_mission_outcome` takes one registry by value and builds the provider once
  with that registry's specs (`mission.rs`). The mission's system prompt is
  written once, when the session is created, and tells the model to keep its
  plan in `todo_write` and to end with `MISSION_COMPLETE`.
- A denied or unanswered approval ends the turn: `gate::authorize` runs before
  the intent entry is written, a refusal appends a turn error and a denial note
  and returns `TurnOutcome::ApprovalRequired` (`crates/tole-core/src/turn/mod.rs`),
  and the mission loop treats that as terminal (`mission.rs`, the `other =>` arm:
  status `stopped`). Nothing goes back to the model inside the loop. A denied
  call leaves no intent entry.
- On serve, an approval's allow resumes a session that is live in the server or a
  parked cron run, and otherwise answers `409` with `"resuming": false`
  (`serve.rs`). A `POST /missions` mission is neither, and serve has no mission
  resume route.
- A `Final` answer in a mission goes to the verify gate when it declares
  `MISSION_COMPLETE` (`mission.rs`); budgets default to 160 steps, 60 minutes and
  4M tokens; `tole mission` has `--goal-file`, `--resume` and `--verify`.

## 2. The problem

An unattended mission that picks a wrong approach spends its whole budget before
anyone can say no. Plan mode shows an approach first, but only outside a mission.

Not a goal: a second model judging the plan (`docs/approval-auto-mode.md`), a new
approval mechanism, or a change to what the verify gate does.

## 3. Options

**C. Use what exists, document the pattern (no code).** The plan phase is an
ordinary read-only session and the approval is the owner starting the mission:

```bash
tole run --plan-mode "Plan how to <goal>. Reply with the plan only, as a numbered list."   # read-only
# read the plan, edit it, save it
tole mission --goal-file plan.md --verify ./check.sh --max-steps 120 < /dev/null
```

The approved plan is the mission's goal, so it is recorded in the mission session
and in the `fact/mission` summary. Nothing runs without the owner's explicit
command, so there is no approval to bypass and no gate that `--yes` can turn into
a no-op. The costs: two commands instead of one; the plan session is separate from
the mission session; the plan phase has no `run_command`, so it cannot check a
build or a test before it is approved. This needs a section in
`docs/mission-patterns.md` and nothing else.

**B. A plan-only mission run, then a resume (small code).** The phase boundary is
a process boundary, so each run builds its own registry and provider and none of
the problems of section 4 arise:

- `tole mission --plan-only` runs the loop with the plan-mode registry and a
  plan-specific system prompt, ends after the first `Final` answer with a new
  status `planned`, skips the verify gate, and records the answer in
  `fact/mission_plan`. The final assistant entry is durable even when nobody
  answered anything.
- `tole mission --resume ID` on a `planned` session starts phase 2 with the normal
  registry and a continuation prompt (the plan is already in the transcript). The
  owner's act of resuming is the approval.
- The serve face is the open point: `POST /missions` could start a plan-only run,
  but serve has no way to resume a mission, so execution would be CLI-only (a row
  in `docs/faces.md`) unless a mission-resume route is added.

**A. The plan phase inside the loop (rejected).** See section 4.

Recommendation: **C now.** It needs no code and answers the problem for anyone
willing to run two commands. Build B only if the single-command, recorded-in-one-
session experience is wanted enough to pay for the serve question; never A.

## 4. Why not a `propose_plan` tool inside the loop

The draft proposed a single `Write` tool, `propose_plan`, in a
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
- **Serve cannot continue it.** An allow of the plan's approval answers `409`
  because the mission is not a live session (section 1).
- **The phase switch needs two registries and a new provider.** The registry is
  not `Clone`, the filter is irreversible, the provider is built once with one
  set of tool specs, and connected MCP servers would be started twice. The turn in
  which the plan is allowed keeps running with the phase 1 registry until the
  model answers.
- **The pinned prompt contradicts phase 1.** It says to keep the plan in
  `todo_write` and to end with `MISSION_COMPLETE`; phase instructions can only
  come from a continuation prompt.
- **Phase 1 can finish the mission.** A prose plan or a `MISSION_COMPLETE` in
  phase 1 would run the verify gate and could settle `complete` with no approval.
- **The gate is by tool name, not by plan text.** `todo_write` in phase 1 is a
  second `Write` gate that a headless run hits first; an allow-list entry or
  `--yes` removes the gate; approvals are not stored across a resume.

## 5. The five questions

1. **Flag or separate command, on which faces?** C: neither, it is a documented
   pattern. B: a flag of `tole mission` (`--plan-only`), with serve limited to the
   plan-only start until a mission-resume route exists (a `docs/faces.md` row).
2. **Where does the plan live?** C: the mission's goal and the `fact/mission`
   summary. B: the `Final` assistant entry plus `fact/mission_plan`. No new entry
   type and no ledger format change in either.
3. **What approves it?** C and B: the owner's act of starting or resuming, never
   an approver call, so no allow list, `--yes` or `--trust` level can approve it
   by accident.
4. **Budget and rejection?** C: the plan session is outside the mission budget and
   the mission has its own, which is easy to explain. B: one budget for the
   session, and a rejected plan is simply a plan the owner does not resume. The
   existing patience values are configurable (`[mission] turn_cap_trips`, default
   3; the verify cap is 3); a replan cap would be new.
5. **What may the plan phase read?** The plan-mode registry as it is: all
   `ReadOnly` tools, which includes web fetch and search where those are
   configured and the advisor if it is on. The owner decides whether web access in
   the plan phase is wanted; the cost is that the plan cannot run a build or a test.

## 6. What implementing B would need

- the plan-only mode in `mission.rs` and `main.rs`: the guard of `--plan-mode`,
  a plan-specific system prompt, the end after the first `Final`, the `planned`
  status and `fact/mission_plan`, and the continuation prompt of the resumed
  phase; the verify preflight order (it runs before turn 0) stated;
- the `tole-client` typed client and its schema, which enumerate statuses
  (`crates/tole-client`);
- `docs/faces.md` (the rows that say plan mode and missions are separate), the
  serve key list and error text (`serve/missions.rs`) and `docs/mobile-control.md`
  if serve gets the key, `docs/mission-patterns.md`, CHANGELOG, and the README
  status line and `docs/epics.md` if a statement there goes stale;
- tests with the mock provider: the plan-only run sees no mutation tool, ends
  `planned` without running the verify gate, records the plan; the resume runs
  with the normal registry in the same session; a text-only `Final` is the plan.

## 7. Open points

- the status and flag names, and whether a plan needs a size cap;
- whether serve should get a mission-resume route at all (a larger decision than
  this note);
- whether discussion participants and `consult` children, which already run as
  `mission --plan-mode`, should share the plan-only code.
