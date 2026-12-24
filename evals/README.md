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

- `edit` (#1356): grouped by the model that answered (`tole_model` in the step's
  usage row, #1521; a row without it falls back to the session's `fact/model`
  override, and to `default (no override)` when there is none), how many `edit_file` calls failed (stale anchor,
  `old_text` not found, ambiguous, missing arguments, refused path, unusable file, other; calls that never ran are counted apart), how
  many were retried on the same path or landed after an earlier failure on it,
  and how much of the edit text is the old text the model had to retype
  (an estimate, characters / 4).
- `compaction` (#1357): how many sessions reach a compaction, the gap in front
  of the compaction entry (an upper bound of the summary call) and its share of
  the wall time of those sessions.
- `cycles` (#1359): how many tool calls lie between a failed build or check
  command and the edit that follows it (the default command pattern is a
  heuristic; `--build-re` overrides it).

```
python3 evals/ledger_stats.py [DIR_OR_FILE...] [--only edit|compaction|cycles] [--build-re RE] [--json]   # no path: .tole/sessions under the cwd
python3 evals/test_ledger_stats.py
```

Edit failure report (#1356, 2026-12-18): [docs/perf/edit-file-failures.md](../docs/perf/edit-file-failures.md).
The self-tests run in the `Evals Tier 1` CI job (#1521); locally:
`python3 -m unittest discover -s evals -p 'test_*.py'`.

First run (2026-11-30) over `evals/traces`: 8 session files, 217 records, 19
tool calls (9 `read_file`, 9 `run_command`, 1 `write_file`), 0 `edit_file`
calls, 0 compactions, 0 build or check commands. That sample comes from scripted
Tier 2 missions, so it says nothing about the three questions; the numbers
belong to the ledgers of real missions.

#### Compaction measurement report (#1357, 2026-12-01)

Question: does a synchronous compaction block a turn long enough to justify a
design note for background compaction? Method: `python3 evals/ledger_stats.py
<dir> --only compaction` over every session directory reachable from the
development machine (the script is read-only and prints counts only).

| source | sessions | reached a compaction |
|---|---|---|
| `<home>/development/project-latest/.tole/sessions` | 1 | 0 |
| `cosy/.tole/sessions` | 4 | 0 |
| `tole/.tole/sessions` (ACP runs) | 2 | 0 |
| `evals/traces` (scripted Tier 2 missions) | 8 | 0 |
| operations box, 7 directories (owner run, see the #1357 comment) | 43 | 0 |

The 414 `srv-*` sessions under `crates/tole-cli/.tole` are artifacts of the
serve tests, not real use, and are excluded; they also hold 0 compactions.

Not measurable: the gap in front of the summary call, the summary call's tokens
and how often a "request too long" error triggered compaction as a retry. All of
them need at least one compaction entry, and there is none in about 58 real or
scripted sessions. Those numbers are not estimated here.

Conclusion: no session in the sample has crossed `--compact-at 0.8`, so a
background variant would optimise a path no session has taken; missions end
before they compact. Recommendation: do not write the design note now. Re-run
the script when long chat sessions or long missions exist (any session with a
compaction entry); if the gap is a visible share of a session, write the note
with the guarantees listed in #1357 (one atomic commit, a crash before the
commit leaves the session as it was, the summary call's usage row counted).
The owner records the final decision on the issue.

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
the archiver redacts, but grep before committing. Usage rows name the
provider's host (`tole_model.provider`, #1521); the archiver keeps it.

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
