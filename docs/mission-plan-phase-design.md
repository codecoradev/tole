# A plan phase inside a mission (design note, #1358)

Status: **proposal, for the owner's decision. No code is written or promised by
this note.** It answers the five questions of #1358 with options and one
recommendation each. Where a statement says "today", it was read from `develop`
(2026-11-30); where it says "proposal", it is a suggestion and not a fact.

## 1. Today

- `tole mission` refuses `--plan-mode`: "--plan-mode has no meaning for a
  mission (missions mutate by definition)" (`crates/tole-cli/src/main.rs`). The
  one exception is a discussion participant, which the host launches as
  `mission --plan-mode` for its read-only voice.
- Plan mode is a registry filter. `ToolRegistry::retain_read_only` drops every
  tool that is not `ReadOnly`, so the model cannot even see a mutation tool, and
  the filtered registry cannot grow Write tools back. `retain_read_only_and(keep)`
  also keeps the named `Write` tools (never `Destructive`); every call of a kept
  tool still goes through the approver (`crates/tole-core/src/tool.rs`). Sessions
  and serve have it (`--plan-mode`, `POST /sessions {"plan_mode": true}`).
- A mission's loop needs `todo_write` (a `Write` tool); that is why it cannot
  run with the plain plan-mode registry (`mission.rs`: "mission refuses
  --plan-mode, so todo_write is always present").
- A Write that nobody answers ends the turn as `ApprovalRequired`; the mission
  settles `stopped`, the session stays resumable (`docs/mission-patterns.md`,
  sections 1 and 3). `--yes` auto-allows every Write tool; `Destructive` tools
  are never covered.
- Budgets are shared by the whole run: 160 steps, 60 minutes, 4M tokens by
  default; statuses `complete`, `exhausted_*`, `verify_failed`, `stopped`, ...
- `tole mission` and `POST /missions` run the same loop
  (`mission::run_mission_outcome`); the serve body accepts exactly four keys
  (`goal`, `max_steps`, `max_minutes`, `max_tokens`), anything else is a `400`
  (`crates/tole-cli/src/serve/missions.rs`).

## 2. The problem

An unattended mission that picks a wrong approach spends its whole budget before
anyone can say no. Plan mode shows the approach first but needs a second run, and
the plan is not part of the mission's record.

Not a goal: a second model judging the plan (`docs/approval-auto-mode.md` covers
who judges), a new approval mechanism, or a change to what the verify gate does.

## 3. Proposal: two phases of one session

1. **Phase 1 (plan).** The mission starts with a registry built by
   `retain_read_only_and(["todo_write", "propose_plan"])`: the read-only tools,
   the todo tool the loop needs, and one new `Write` tool, `propose_plan`.
   `propose_plan` takes the plan text (bounded length) and does nothing else.
2. **Approval.** Calling `propose_plan` goes through the same approver as any
   Write: the allow list, then the interactive prompt, the TUI, the serve queue
   (`GET /approvals`), the gateway. The plan is the tool call's input, so it is
   already a durable `intent` entry and is shown in the approval's action summary
   (#1041). No new approval kind, no bypass of the approver (AGENTS.md, section
   6). Unanswered or denied, the mission settles `stopped` and is resumable.
3. **Phase 2 (execute).** After an allow, the loop continues in the same session
   with the normal registry and a continuation prompt ("the plan was approved,
   carry it out"). The plan is already in the transcript; nothing is copied. A
   `fact/mission_plan` register records the plan and its state (proposed,
   approved) so `tole status` can show it.
4. **Denied plan.** The model sees the denial and plans again (the existing
   denial path), up to a small cap; past it the mission ends with a status that
   names the plan (`plan_refused`), as `verify_failed` names the gate.

Why this shape: every piece exists (registry filter with a keep list, durable
approvals, resume, one loop for both faces). The only new things are one tiny
tool, one register fact and the phase switch in the loop.

## 4. The five questions

**1. Flag or separate command, on which faces?** Recommendation: a flag on the
existing mission, `--plan-first` (and `[mission] plan_first` in the owner's
config), because a separate command would be two sessions and the plan would not
be part of the mission's record. `POST /missions` gets an optional boolean that
can only turn it on (a request may ask for more care, never less, as with
`plan_mode` on sessions). Both faces share one loop, so one implementation covers
both; `docs/faces.md` needs a row only if one face lacks it.

**2. Where does the plan live?** Recommendation: the tool call's `intent` entry
(already durable and replayable) plus the `fact/mission_plan` register. No new
entry type, no ledger format change.

**3. What approves it?** Recommendation: the existing approver, nothing new. The
owner decides how: interactively, in the serve queue, or by an allow-list entry
for `propose_plan`. Two limits to state in the docs: `--yes` auto-allows every
Write tool, so with `--yes` the plan gate is a no-op; and an unattended run with
stdin closed stops at the proposal with the tool named, which is the intended
unattended use. Auto-approving a plan under a policy tier
(`docs/approval-auto-mode.md`) is possible but defeats the purpose; leave it to a
later decision.

**4. Budget and rejection.** Recommendation: the plan phase shares the mission
budget (the point is to spend less on wrong tracks, and a second budget is more
to explain). The replan cap is small and fixed; the existing patience constants
are 3 (`TURN_CAP_TRIPS`, `VERIFY_FAILURE_CAP`), so 3 is the consistent value.

**5. What may phase 1 read?** Recommendation: exactly the read-only tools plus
`todo_write` and `propose_plan`; no `run_command`, because a command is not
read-only and the plan phase should not need one. The cost: the plan cannot
check a command's output (a build, a test) before it is approved. If that proves
too limiting, a read-only allow list of commands is a separate, later decision.

## 5. Alternatives considered

- **A `tole plan` command that writes a plan file, then `tole mission --plan
  FILE`.** Two sessions, the plan lives outside the ledger, nothing ties the
  approval to what runs.
- **A mission flag that prompts once before the first Write.** No durable plan,
  and the approval says nothing about intent.
- **A judge model approving the plan.** Out of scope here; see
  `docs/approval-auto-mode.md`.

## 6. What an implementation issue would need

- tests with the mock provider: phase 1 sees no mutation tool and cannot call
  one; `propose_plan` parks the mission when nobody answers; after an allow the
  loop continues with the normal registry in the same session; a denied plan
  replans and stops at the cap with the plan status; the plan is in the ledger
  and the register; a resume after the approval works;
- the serve face: the optional body key, the `400` for a non-boolean, an
  approval visible in `GET /approvals` with the plan in its action summary;
- docs: `docs/mission-patterns.md` (a section and the new status),
  `docs/mobile-control.md` (the key), CHANGELOG.

## 7. Open points this note does not settle

- whether the plan text needs a size cap beyond the tool schema, and what the
  approval prompt shows for a long plan;
- the name of the new status and the exact flag name;
- whether discussion participants (which already run as `mission --plan-mode`)
  should share the plan-phase registry code.
