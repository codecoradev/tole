# tole evals — agentic regression harness (issue #73)

Unit tests verify **mechanisms**. This directory verifies **agentic
outcomes**: does a tole release still *behave* like the last one when
driven end-to-end? (Mandate: arXiv:2607.03691 — harness evolution itself
causes regressions practitioners misattribute to the model.)

## Tiers

### Tier 1 — deterministic harness behavior (`evals/tier1/`, wired into CI)

Runs on every PR via the `Evals` job. No network, no provider, fast.
These are *behavioral contracts of the harness itself*, exercised
through the real turn loop + storage (not unit-asserted internals):

- **Wire-shape stability** — the provider request body for a canonical
  transcript is byte-identical across releases. This is the
  cache-friendliness contract: any drift must be a deliberate,
  reviewed change (KV-cache prefix hits depend on it).
- **Resume equivalence** — replaying a crashed session produces the
  same durable outcome as the uninterrupted run (extends the E5
  golden-file property to the CURRENT tool set).
- **Abort-path contracts** — every abort (approval required, unknown
  tool, budget, loop guard, provider failure, transient retry) parks at
  a resumable state with a durable audit record.
- **Approval interaction matrix** — allow/deny × read/write/destructive
  × fresh/crashed: the verdicts that #68 hardened, as a table.

Run locally: `cargo test -p tole-core --test evals_tier1`

### Tier 2 — small live missions (`evals/tier2/`, nightly/manual)

Real provider (BYOK via `TOLE_*/OPENAI_*` env), cost-capped missions.
Each mission is a directory: `mission.txt` (the user prompt), optional
fixtures, and an expected-outcome spec. The runner scores:

- task success (model answer / produced artifacts match the spec)
- steps used, tokens in/out (from the durable usage ledger — #66)
- tool-error rate

Run locally: `python3 evals/tier2/run.py --all` (requires provider env
and the freshly built release binary — see CONTRIBUTING binary
hygiene).

### Shell-feature usage report (`evals/shell_usage.py`, issue #531)

`run_command` runs argv with no shell, so `a | b`, `cd sub && cmd` and
`cmd > file` are literal characters. This read-only script scans session
JSONL (any directory or file, recursively) and counts how often
`run_command` / `job_start` inputs use those features (pipe, chain,
redirect, substitution, leading `cd`, `bash -c` wrapper; quoted operators
are not counted), how many of those calls failed, and how many directly
follow a failed one.

```
python3 evals/shell_usage.py ~/.local/share/tole/sessions evals/traces [--examples N] [--json]
python3 evals/test_shell_usage.py
```

First run (2026-11-10) over everything in this repository: 8 session
files, 9 `run_command` calls, 5 shell-shaped (4 `bash -c` wrappers, 1
redirect), 0 failures. That sample comes from scripted Tier 2 missions that
were written to use `bash -c`, so it says nothing about real use. Run it on
real daily-use sessions before deciding anything about `workdir` or
pipeline support; until then `run_command` is unchanged.

### Ledger statistics (`evals/ledger_stats.py`, issues #1356, #1357, #1359)

Three decisions wait for data that only real sessions hold, so this read-only
script measures them from session JSONL (any directory or file, recursively;
counts only, no content is printed):

- `edit` (#1356): grouped by the session's model override (`fact/model`; a
  session that never set one is `default (no override)`, because the ledger does
  not record the default model), how many `edit_file` calls failed (stale anchor,
  `old_text` not found, ambiguous, other), how many were retried on the same
  path, and how much of the edit text is the old text the model had to retype
  (an estimate, characters / 4).
- `compaction` (#1357): how many sessions reach a compaction, the gap in front
  of the compaction entry (an upper bound of the summary call) and its share of
  the wall time of those sessions.
- `cycles` (#1359): how many tool calls lie between a failed build or check
  command and the edit that follows it (the default command pattern is a
  heuristic; `--build-re` overrides it).

```
python3 evals/ledger_stats.py ~/.local/share/tole/sessions [--only edit|compaction|cycles] [--build-re RE] [--json]
python3 evals/test_ledger_stats.py
```

First run (2026-11-30) over `evals/traces`: 8 session files, 217 records, 19
tool calls (9 `read_file`, 9 `run_command`, 1 `write_file`), 0 `edit_file`
calls, 0 compactions, 0 build or check commands. That sample comes from scripted
Tier 2 missions, so it says nothing about the three questions; the numbers
belong to the ledgers of real missions.

### Tier 2.5 — offline trace replay (`evals/replay/`, issue #107)

The Dream-RSI replay-evaluation pattern (arXiv:2609.14858) applied to
this harness: with `run.py --archive`, each Tier-2 run keeps a
**redacted** copy of its session JSONL under `evals/traces/<model>/<mission>/`
(secret-shaped tokens and host paths scrubbed). A recorded trace is an
exact simulator of what the model saw, so a candidate prompt can be
**replayed** over the recorded tool outcomes at zero tool executions —
one completion call per (candidate, mission) is the whole cost.

```sh
python3 evals/tier2/run.py --all --archive     # record (real provider)
cargo build -p tole-cli --features replay --bin tole-replay
target/debug/tole-replay --traces evals/traces \
  --revised evals/replay/prompts/my-candidate.txt [--model <id>] [--json]
```

The scorer ALWAYS evaluates the incumbent (the shipped default prompt,
extracted from the CLI source — never a drifting copy) in the same run
and only reports `SHIP: revised` when the revision's average score over
the trace corpus is strictly better (monotone selection, Dream-RSI §3).
Scoring: a COMPLETED walk scores 0.7 × positional tool-path agreement +
0.3 × final-answer match; a walk that diverges or errors scores 0 —
dreaming is exact only inside the recorded world, so credit past the
divergence point would be fiction (`path_agreement` is still reported
for diagnosis).

Rules: replay is an **advisory pre-check** for prompt/policy revisions —
it cannot see real tool effects, so it does not replace Tier 2; live
missions remain the release gate. Traces are model-pinned (the
`--model` filter exists for a reason); do not compare scores across
models. `evals/traces/` is still reviewed like any committed artifact:
the archiver redacts, but grep before committing.

### Tier 3 — baselines (`evals/baselines/`)

`baselines/<tag>.json` stores Tier-2 results per release tag.
`evals/tier2/diff.py baseline.json results.json` emits PASS/REGRESS per
metric with thresholds (success must not drop; steps/tokens must not
grow >25% with the same pinned model). A PR that regresses is a HARNESS
regression by definition — discuss before merging, don't blame the
model.

## Rules

- Never run Tier 2 in CI — it costs money and needs secrets.
- Tier 1 must stay under ~5 s total.
- New harness feature → add a Tier-1 contract; new "smart" behavior →
  add a Tier-2 mission before trusting it.
