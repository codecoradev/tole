# `edit_file` failures and retyped old text

Measured 2026-12-18 on `develop` at 7fbd84d, for issue #1356. This page records
the method, the sample and what it can and cannot say. It records no
threshold and no decision: both are the owner's (section "Decision").

## Question

`edit_file` takes `path`, `old_hash`, `old_text` and `new_text`. The hash
refuses a stale file; `old_text` must still be reproduced exactly and match
once (`crates/tole-core/src/tools/file_tools.rs`). How often does that fail,
how many calls does it take to land an edit, and how much of what the model
writes into an edit is the old text it had to retype? The answer decides
whether an additive anchored edit mode deserves a design issue (candidate A1 of
#1353). Nothing here implements one.

## Method

The measurement is `evals/ledger_stats.py --only edit` (on `develop` since
d20caf2 per `git log`; the issue thread names #1361 as its PR; hardened for this
page, see "Changes to the script"). It reads session ledgers
(append-only JSONL), never writes to them, and prints counts only: no prompt,
path, command or file content.

- A call is an `intent` entry whose tool is `edit_file`. Its outcome is an
  `error` entry (or a `tool_result` with `ok: false`) under that intent, or a
  successful `tool_result`.
- Only the tool's own verdict counts as a failure. The turn loop also writes
  `error` entries for a call that never ran: `not executed: an earlier call in
  this batch failed` (the rest of a batch after one failure), `cancelled before
  execution`, `interrupted: ...` (the process stopped before the call settled)
  and `replay denied ...` (a crash replay refused). These are counted apart as
  `not_executed`, `cancelled`, `interrupted`, `replay_denied`, and a call with
  no outcome as `unsettled`. They stay out of `failed`, the retry counts and
  the failure share, whose denominator is the calls that got a tool verdict.
- The failure reason is read from the tool's own error text: `stale anchor`
  (`old_hash` no longer matches the file), `old_text not found`, `old_text
  matches N times` (ambiguous), `bad_args` (a required field is missing),
  `path_refused` (path escapes the jail, is not inside the workspace, not found
  there), `file_unusable` (a directory, unreadable, over the size cap). Anything
  else is `other`.
- Retries, two counts. `retried on the same path`: calls whose directly
  preceding `edit_file` failed on the same path. `landed after an earlier
  failure`: a successful edit of a path that had at least one failed edit since
  its last successful one, in the same session, with other calls allowed in
  between; the failed attempts before it are summed. Edge cases, by decision:
  paths are compared as written (`a.rs` and `./a.rs` are different paths); a
  `write_file` of the path does not clear a pending failure; only a settled,
  successful `edit_file` lands; a call with no outcome neither fails nor lands;
  a non-verdict call is invisible to both counts.
- Old versus new text: characters of `old_text` and `new_text` in the intent's
  input; "tokens" are characters / 4, an estimate. The ledger does not record
  the tokens of one call's arguments, only provider usage per step. The share is
  of `old_text` + `new_text` characters, not of all output tokens of a turn.
- Model: the session's `fact/model` register at the time of the call, which is
  an override. A session that never set one is `default (no override)`; the
  ledgers read here do not record which model the default was (ledgers written
  since #1521 do, in the usage row, and the script prefers that). A fork's model reads as
  `default (no override)` too, and a fork's copied prefix is not counted twice.

Run it (Python 3 standard library only; the default directory is
`.tole/sessions` under the current directory, the default of `tole
--sessions-dir`):

```
python3 evals/ledger_stats.py <session dirs or files>... --only edit [--json]
python3 evals/test_ledger_stats.py          # self-test, synthetic ledgers
```

Robustness (covered by the self-test): lines are streamed, so memory is bounded
by the longest line and by the number of tool calls, not by the file size; the
scan keeps the path and the two lengths of an `edit_file` call, not its text; a
torn last line, a bad line, a record of an unexpected shape and a file that does
not start with a `header` record are skipped, never fatal.

## Sample

Ledgers reachable from the development container on 2026-12-18:

| source | sessions | `edit_file` calls |
|---|---|---|
| `evals/traces` (scripted Tier 2 missions, glm models) | 8 | 0 |
| `crates/tole-cli/.tole/sessions` in five other worktrees (`srv-*`, artifacts of the serve tests, not real use) | 72 | 0 |

There is no real daily-use ledger on this machine: no `~/.local/share/tole`,
no `~/.tole`, and the only session index (`~/.codecora/tole/sessions-index.jsonl`)
lists `srv-*` test sessions. So this page has **no measured numbers of its own,
per model or overall**: 0 calls in 80 sessions, and none are invented.

The scripted missions of `evals/traces` were written to read and answer; they
say nothing about editing (their 19 tool calls are `read_file`, `run_command`
and one `write_file`).

### The one real measurement on record

The issue thread holds an owner run of the same script over the real ledgers
on the operations box (7 session directories, 43 sessions, 2026-12-01). It is
quoted here, not reproduced, and it was not re-run for this page:

| metric | value |
|---|---|
| `edit_file` calls | 14, in 6 sessions |
| failed | 5 (35.7%), all `other` at the time (0 stale anchor, 0 not found, 0 ambiguous) |
| retried on the same path | 5 |
| `old_text` share of edit characters | 40.9% (about 774 of 1894 estimated tokens) |
| model | not recorded (`default (no override)`) |

Two readings of it need care. At that time the script knew three classes
(stale anchor, not found, ambiguous), so every other error entry was `other`.
The 5 `other` failures are therefore not necessarily the "retype the old text"
class the issue asks about, and they need not be the tool's verdict at all:
calls skipped after an earlier failure in the same batch, cancelled or
interrupted calls are error entries too, and the old script counted them as
failures. The script now separates those (`not_executed`, `cancelled`,
`interrupted`, `replay_denied`) and splits `bad_args`, `path_refused` and
`file_unusable` out of `other`, so a re-run over the same ledgers shows which
they were; the 35.7% may drop. And 14 calls is too few to put a per-model number
on anything.

## Honest limits

- Sample: 0 calls here, 14 on the operations box. No per-model comparison is
  possible; the default model is not in the ledger, so even a larger sample
  groups most sessions under `default (no override)`. Recording the model in
  the session header would fix that, and is a product change this spike does not
  make.
- `failed` is a verdict of `edit_file` on a call that ran. It does not say
  whether the model then succeeded some other way (for example `write_file` of
  the whole file), and `landed after an earlier failure` looks at `edit_file`
  only.
- The classes come from matching the tool's current error texts. A ledger
  written by an older tole with different texts lands in `other`.
- The `old_text` share is of edit arguments, estimated at 4 characters per
  token. It overstates tokens for code with short identifiers and understates
  them for dense text; treat it as a ratio of characters.
- Ledgers hold only what the host recorded: a session run with another
  `--sessions-dir`, or deleted, is invisible. The sample is whoever ran tole
  where the owner could read it.

## What to run, where

On a machine with real mission and chat history (the owner's):

```
python3 evals/ledger_stats.py ~/path/to/project/.tole/sessions ... --only edit
```

Put the output (counts only) and the number of directories and sessions into
the issue; the script prints the sample size per model group. Exclude `srv-*`
sessions, which come from serve tests.

## Decision

The decision rule in #1356 (issue body): if the failure share or the `old_text`
share of edit output passes a threshold, open a design issue for an additive
anchored mode that keeps today's `old_text` mode; otherwise close the issue.
The threshold is the owner's.

What the owner has recorded on the issue (comment of 2026-12-02, quoted, not
extended by this page): the sample (14 `edit_file` calls, 5 failed, 35.7%, model
behind `default` unknown) is too small to justify an anchored edit mode
(candidate A1 of #1353); the issue stays open as the measurement gate, to be
re-run with `evals/ledger_stats.py` once at least 100 `edit_file` calls exist and
the ledger records the model; the owner's threshold proposal for that run is a
failure rate above 15% with `old_text` above 30% of edit output, which opens a
design issue for the additive anchored mode, and below that the issue is closed.
This page makes no decision. It adds no data to that gate: the sample here is 0
calls. Note for that re-run: the script's failure rate now excludes calls that
never ran, so it is not directly comparable to the 35.7%, and the ledger did
not record the model when this page was written, so no ledger read here meets the
"model recorded" condition. Since #1521 every new usage row names its model.

## Changes to the script made for this page

`evals/ledger_stats.py` already existed. The changes: streaming read instead of
reading a whole file; no path argument defaults to `.tole/sessions`; the edit
scan keeps the path and two lengths, and at most 200 characters of the error
text of `edit_file` calls only; new fields `bad_args`, `path_refused`,
`file_unusable`, `not_executed`, `cancelled`, `interrupted`, `replay_denied`,
`unsettled`, `verdict_calls`, `landed_after_failure` and
`failed_attempts_before_landing`. Two numbers change meaning: `failed` and
`failure_share` no longer count calls that never ran (the share is failed over
`verdict_calls`), and `other` shrinks by what moved into the new classes.
