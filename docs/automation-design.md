# Automation (cron, scheduler, webhook) — design note

Status: **proposal, nothing implemented.** Scope: unattended runs of tole
(scheduled and event-triggered). Chat channels (Telegram, Slack, …) are
explicitly **out of scope** for this note.

**Placement (owner decision 2026-11-11):** the scheduler lives **inside
tole**, not in a separate repository: the ledger core in `tole-core`, the
host (ticker in `tole serve`, `tole cron tick`) in `tole-cli`. This
supersedes the 2026-11-09 proposal to put the scheduler in a new repository.

Model to follow: [Hermes Agent](https://hermes-agent.nousresearch.com/docs/user-guide/features/cron)
(`cron`, `webhook subscribe`, `no_agent` jobs, per-job model pin, catch-up
window). Where Hermes and tole's design rules (`AGENTS.md` §6) disagree, the
design rules win.

## 1. Goals and budgets

| Goal | Concrete budget (proposed; measure against `docs/perf.md` before merge) |
|---|---|
| Light | No new async runtime, no SQLite, no `chrono`. Idle cost = one sleeping timer armed for the next due job; zero polling. |
| Auditable | Scheduler core readable in one sitting, one module, deterministic (injected clock, no hidden globals). All state is JSONL readable with `jq`. |
| Durable | Crash at any byte boundary loses no job and double-fires none. Proven by a crash-injection test (kill between every append). |
| Safe | Unattended ≠ unapproved. Same three enforcement layers; no new bypass path. |

**Priority order when goals conflict:** correctness and durability, then
runtime performance (latency, idle and per-run overhead), then auditability,
then binary size and LOC. Size and line counts are **reported, not gated**:
each PR records measured binary delta, idle wakeups/RSS and scheduler
latency against `docs/perf.md`, and a larger or longer design is accepted
when it is measurably faster or safer. Shrinking at the cost of performance
or correctness is not a goal.

## 2. Problem → guardrail reference (so it does not repeat)

Each row is a failure users actually hit in a competitor; the right column is
the rule this design commits to. Sources are linked or named.

| # | Observed failure | Source | Guardrail here |
|---|---|---|---|
| P1 | **Silent skip.** Serial `tick()` blocked by a long job; later jobs missed their grace window and were fast-forwarded with an INFO log. | Hermes [#9086](https://github.com/NousResearch/hermes-agent/issues/9086) | Runs execute concurrently (bounded). A job is never skipped without an appended `missed` record carrying the reason, shown in `tole cron list`. |
| P2 | **Delivered, then marked failed.** Heartbeat/fence timeout overwrote a successful run with "Interrupted by shutdown"; watchdogs alerted and retries duplicated work. ~12% of one operator's runs; fix took 5+ competing PRs. | Hermes [#105861](https://github.com/NousResearch/hermes-agent/issues/105861) (+#100401) | Append-only: a `done` record is never overwritten. Run outcome and delivery outcome are **separate fields**. No heartbeat/lock-timeout ownership; ownership = pid + start-time lease checked on recovery only. |
| P3 | **Duplicate or lost fires across processes.** `jobs.json` rewritten ~3×/min by three writer classes; in-flight guard was per-process. | #105861 follow-up (auditd measurement) | One file, one writer role: the appender. Claim = append a `fire` record with `fire_id` *before* running; a second claimer sees it. No rewrite-in-place ever. |
| P4 | **Heartbeat bleeding.** Always-on heartbeat burns tokens 24/7; bootstrap files re-injected each call ($300–500/mo unoptimized). | OpenClaw users (r/openclaw cost threads, vibecoding.app roundup) | No heartbeat. Jobs are explicit. Per-job model pin + budget; `no_agent` jobs cost zero tokens; webhook `filters` run before any LLM call. |
| P5 | **Tasks "just don't run."** Daily task set up, never executed, no signal. | OpenClaw user reports | Cron validated on save; `next_run` shown immediately; `tole cron status` reports whether a ticker is alive; a stale ticker is a `tole doctor` failure. |
| P6 | **Amnesia after compaction** — standing instructions summarized away (an agent deleted email after "don't act until I say so"). | OpenClaw / Meta alignment anecdote | A job's instruction lives in the job record and is re-sent verbatim as the pinned prompt every run; never subject to compaction. |
| P7 | **Over-proactive/unsafe unattended agent.** "Don't ask permission" defaults; exposed instances; prompt injection via payloads. | OpenClaw security reports (SecurityScorecard, Microsoft) | See §5: allowlist-only, parked approvals, ReadOnly default for webhook runs, payloads wrapped as untrusted. |
| P8 | **Agent self-grants power.** A job/route created by the agent could widen its own tools. | Hermes design (toolsets only by manual edit) | Agent-created jobs are created **paused** and can never exceed the creator's allowlist; elevated tools are config-file-only. |
| P9 | **Poll-reload gap.** One-time schedule created just after the worker's 5-min reload was missed, and `runAt` disabled itself before the first run, so a failed run could not be retried. | Nakama docs (automations) | No reload polling: the timer is re-armed from the log on every append. One-shots disable *after* a terminal record, not before. |
| P10 | **Misconfigured job spends tokens.** | Hermes `blocked_config` | Pre-dispatch validation (skill present, delivery target valid, MCP/tools resolvable). Failure ⇒ `blocked` record, one alert, **zero tokens**. |
| P11 | **Setup tax / weekly maintenance rituals.** | OpenClaw, Nakama landing | One binary, no daemon required: `tole cron tick` from systemd timer or crontab works; `tole serve` can host the ticker in-process. |

## 3. Data model (append-only JSONL, no mutation)

`~/.tole/cron/jobs.jsonl` — a log of job definitions and run records; current
state is a pure fold over it (same pattern as sessions). Entries:

- `job` — `{id, name, schedule, prompt, mode: agent|script, allow[], model?,
  budget{steps,minutes,tokens}, workdir?, skills[], timezone?,
  catch_up: skip|one, grace_minutes, deliver[], paused, created_by,
  watch?{kind, target, notify_on_no_change}}`
  (a later `job` with the same `id` supersedes; `paused`/`removed` are new
  entries, never deletions). `watch` is host-owned and written only by
  `tole cron create|edit --watch` (change watch, section 4).
- `fire` — `{fire_id, job_id, scheduled_for, claimed_at, lease{pid,start_time}}`
  appended **before** execution (the at-most-once claim; `fire_id` is the
  idempotency key everywhere downstream).
- `done` — `{fire_id, session_id, status: ok|error|cancelled|budget|awaiting_approval|interrupted, usage}`
- `delivery` — `{fire_id, target, status: sent|failed|skipped, error?}` —
  appended separately; never changes `done.status` (P2).
- `missed` / `blocked` — `{job_id, scheduled_for, reason}` (P1, P10).
- `hook_seen` — `{route, delivery_id, at}` webhook idempotency, durable
  (survives restart, unlike an in-memory TTL cache).

A run **is a normal session**: its transcript is the existing JSONL session,
resumable and replayable; `done` links to it. No second history store.

Layering: schedule math, fold, claim/recovery state machine live in
`tole-core` as pure functions taking `now` and a `Storage`-style handle
(platform-agnostic, deterministic tests). The ticker, signal handling, HTTP
and process spawning live in `tole-cli`.

## 4. Scheduler

- **Triggers:** `manual`, `schedule` (5-field cron / `every <dur>`), `at`
  (one-shot). Same shapes as Hermes and Nakama.
- **Loop:** compute next due from the fold → sleep until then (single timer) →
  append `fire` for each due job → spawn runs concurrently, bounded
  (default 4, `cron.max_concurrent`). A new `job` append wakes the timer
  (in-process) or is seen at next tick (external).
- **`tole cron tick`:** one pass then exit, for crontab/systemd-timer
  hosting. Takes an exclusive `flock` only around "read due + append `fire`"
  (milliseconds), never around execution.
- **Recovery** (on tick/start): a `fire` with no `done` whose lease pid is dead
  (or start-time mismatch) gets an `interrupted` `done`; the run's session is
  resumable with the existing crash-resume (E5). Policy per job: `retry_once`
  or leave for the operator. No automatic infinite retry.
- **Catch-up:** `catch_up=skip` (default) records `missed`; `one` fires a
  single late run within `grace_minutes`. Always logged (P1).
- **Time zones: explicit, and pluggable.** Every job has an explicit
  `timezone` (default: `cron.timezone` from config, else `UTC`); `tole cron
  list` always prints it next to `next_run` (local and UTC). Accepted forms:
  `UTC`, a fixed offset (`+07:00`), or an IANA name (`Asia/Jakarta`). The
  source of zone rules is a config choice, `cron.tz_source`:
  - `system` (default on Unix): parse TZif files from the host's
    `/usr/share/zoneinfo` at runtime — a few hundred lines, **no embedded
    database**, so zero binary cost and rules follow OS updates.
  - `bundled` (cargo feature `tz-bundled`, for Windows/minimal containers/
    embedders without zoneinfo): ships rules inside the binary at a measured size cost.
  - `offset-only`: UTC and fixed offsets only; an IANA name is rejected.
  A name that cannot be resolved by the chosen source is rejected **on save**
  with a message naming the source, never silently treated as UTC.
  DST semantics (Hermes-compatible: wall clock is preserved, `0 9 * * *`
  stays 09:00 local across changes), recorded in each `fire`:
  a local time that does not exist (spring-forward gap) fires once at the
  first valid instant after the gap; an ambiguous local time (fall-back)
  fires once, on the first occurrence. `every <dur>` jobs are plain
  durations and unaffected. These cases get table-driven tests.
  **As implemented, part 1 of #580:** the zone layer is in `tole-core`
  (`tz`):
  - UTC, fixed offsets (at most ±14:00) and rules from TZif data. TZif
    versions 1 to 4 are read, and the POSIX TZ footer that slim zoneinfo
    files use for every future date is evaluated. A POSIX TZ string can
    also be used alone.
  - `Zone::from_local` gives one instant, the first instant after a gap,
    or both instants of an overlap.
  - Sources are a trait, `ZoneSource`. `OffsetOnly` is the default with no
    data; `ZoneinfoDir` reads `/usr/share/zoneinfo` at run time. It follows
    alias links only inside the directory, refuses anything but a regular
    file of at most 512 KiB, and never waits on a FIFO.
  - Leap-second zones are refused.
  - `bundled` is not built: an embedder or a later feature plugs bundled
    data in as another `ZoneSource`, so core embeds no database.
  **Part 2 (schedules and the CLI):**
  - **Schedules.** A `Zoned` schedule walks matching wall-clock minutes. A
    minute in a gap fires at the gap's end, and a minute in an overlap fires
    at its first instant. A minute whose instant has already passed is
    skipped, so nothing fires twice, even when the cursor sits inside the
    repeated hour. `@every` ignores the zone.
  - **The ledger** resolves each job's `timezone` through its
    `ZoneSource` (`Ledger::open_with_zones`). A `fire` of a zoned job
    records `tz {zone, offset, case}`, where `case` is `gap` or
    `first_of_two`.
  - **Old jobs are untouched.** A job without `timezone` uses the plain UTC
    code path and writes byte-identical records.
  - **Bad zones.** A zone the source cannot resolve is refused on save,
    naming the source. A hand-written one leaves the job unscheduled and
    shown without a next run, never silently UTC.
  - **CLI.** `tole cron create|edit --timezone`. `cron.timezone` is the zone
    of a job created without one; an edit never adds one. `cron.tz_source`
    is `system` (default on unix, `$TZDIR` honoured) or `offset-only`, and
    both are user-config only. `tole cron list` shows each job's zone and
    its next run as local time and UTC.
  - **Not built:** `bundled`; the source is pluggable for it.
- **Change watch (#1392).** `tole cron create --watch KIND:TARGET` makes a
  job whose body runs only when something changed. KIND is `file`, `folder` or
  `command`. A watch job is an ordinary job (no new record kind, no change of
  the ledger format of `tole-core`): its `schedule` is `@every <dur>`, the
  CHECK interval (at least 5 minutes, at most 1 day; a cron expression is
  refused on save, and by `edit`), and its host-owned `extra.watch` is
  `{kind, target, notify_on_no_change}`. The body is the job's script or its
  agent prompt, unchanged.
  - **The check runs first, on a due tick only.** `tole cron tick` and the
    `tole serve --cron` ticker run the check before the script or the agent
    session; `tole cron run` and a webhook fire stay UNCONDITIONAL (the owner
    asked for that run) and take no baseline. The check is I/O, so it runs in
    the execute phase, outside the ledger lock, with the same cancel marker
    and `max_concurrent` bound as a run.
  - **What is looked at, and what is kept.** Nothing keeps content. A `file`
    is read with the same no-symlink, regular-file, size-capped read the
    other host files use (16 MiB) and hashed (SHA-256). A `folder` is a
    recursive listing from `lstat` (a symlink is listed, never followed), its
    sorted relative names, sizes and modification times hashed (a name that is
    not UTF-8 is listed by its escaped bytes, so two names that differ only
    in invalid bytes stay two entries; a top-level `.tole` and `.git` of the
    watched folder are not listed; a subdirectory or entry that cannot be read
    is listed as `unreadable`, and becoming readable is a change), at most
    5000 entries (more is a failed check). A `command` is argv (no shell) run
    through the SAME launcher as a script job (`cron/launch.rs`: env scrub,
    `[sandbox.consumers] cron`, `check_destructive_argv`, the job's
    `timeout_secs`); its RAW stdout bytes are hashed, and stdout over
    1 MiB is a failed check (`output over the 1 MiB cap`, like a file over its
    cap), never a hash of a cut output. A `file` or
    `folder` target is a relative path resolved INSIDE the job's `workdir`
    by the rule of the `file:` delivery target: no `..`, not absolute, the
    parent directory canonicalized and re-checked against the canonical
    workdir, a final component that is a symlink refused.
  - **The first look is a baseline and never fires.** It is taken at the first
    due tick (one interval after the job was saved), so a change inside that
    first interval is not seen. A watch on a target that does not exist yet
    fails every interval (an `error` run each time) and takes no baseline:
    "tell me when X appears" is not supported in v1 (create the watch once
    X exists). A change that happens while the job is paused is dropped on
    resume (resume re-baselines).
  - **A watch must not see its own output.** A walk of a folder skips a
    top-level `.tole` and `.git` entry, because an agent run writes its session
    to `<workdir>/.tole/sessions/cron-*.jsonl`; a watch of `.` would fire
    itself every interval. `create` and `edit` refuse, on save, a watch whose
    path equals or contains the path of one of the job's own `file:`
    deliveries (also with `--notify-on-no-change`), and an agent job's watch of
    `.tole` or inside it. Not detectable, so documented: a script body that
    writes into its own watched folder, and a `command:` delivery that does.
    The save-time comparison of paths is textual, so it also misses a
    symlinked directory inside the workdir that leads back into the watched
    folder (`file:` delivery follows such a directory through its parent
    check), a hard link, and a case-insensitive filesystem (`folder:Inbox`
    with `file:inbox/log.txt`); each of them lets the job fire itself every
    interval. For a script job nothing refuses a watched folder that holds the
    cron dir (the ledger's own appends would then trigger it every interval);
    `trust::check` blocks that layout for agent jobs only. A `cron remove`
    while a check is in flight can leave one orphan snapshot
    (`<cron dir>/watch/<hash>.json`, names only), which nothing deletes.
  - **A tick that finds nothing new still settles.** It keeps the normal
    `fire`, settles `ok` with output `[SILENT]` (or, with
    `notify_on_no_change`, a visible `no change: <target>` / `baseline:
    <target>` line), does not run the body and writes no `runs/<fire>.out`
    file. A delivery of a silent run is recorded `skipped` as ever. There is
    no new `RunStatus` (an older binary would read it as a corrupt ledger)
    and no `blocked` record for it. `tole cron runs` and `tole cron list`
    label it (`watch: no change`, `baseline`, `changed`, `check failed`; a
    `watch <kind>:<target>` marker on the job); the serve JSON, the client
    types and the schema are unchanged.
  - **The fingerprint lives in the `done`, not in a new record.** The `done`
    of every settled check carries `usage.watch = {changed, baseline, key,
    fp}`: `fp` is the SHA-256, `key` a hash of the kind and the resolved
    target, so a different target is a new baseline and never a change. The
    last look is the `done` of this job with the greatest `at` that carries
    `watch.fp` AND whose fire was claimed AFTER the job version's `at` (a fire
    claimed in the very second of an edit predates it).
    Why not `last_outcome`: a run cut short by a crash is settled
    `interrupted` by recovery and carries no `usage`, so the latest outcome
    cannot be the baseline. Why the `at` rule: `edit`, `pause`, `resume` and
    the serve resume all write a new job version with `at = now`; every look
    from before it is ignored, so the next tick is a fresh baseline and an
    edit never causes a surprise run. A crash between the check and the
    settle leaves an `interrupted` done with no `fp`, so the next tick
    fires again (at-least-once for a change, the safe side). The `watch`
    record is the one part of `usage` the redaction does not rewrite (a
    shape detector masks a high-entropy value under a field named `key`,
    which would turn every later check into a baseline); it holds a hash and
    flags only.
  - **A body that fails does not retry the same change.** The fingerprint is
    recorded with the run, whatever its status, so a script that exits 1 or an
    agent past its budget is not re-run every interval for one change
    (that would spend tokens without bound). A body that ends `error` or
    `cancelled` consumes the change too, including a transient provider
    outage during an agent run: that change is not retried. Only a crash (an
    `interrupted` done with no fingerprint) re-fires.
  - **A failed check is an `error` run**: a missing file, a command that
    exits non-zero or times out or prints more than 1 MiB, a target outside
    the workdir, a folder over 5000 entries, a refused sandbox. The reason is the run's output, no body
    runs, and `usage.watch` has no `fp`, so the baseline is unchanged: the
    same state coming back is "no change", never a spurious fire.
  - **What a watch-fired agent run is told.** Metadata only, through the
    webhook mechanism: `Trigger.context`, the one fenced JSON string between
    markers the text cannot produce, with `read_only: true` (a watch-fired
    agent run never gets the Write tools, whatever its `--allow`). It names
    the kind, the relative target and what changed: for a folder the counts
    and (up to 20 each, 120 characters each) the names added, removed and
    changed; for a file or a command its size and hash prefix and the
    previous ones. The previous listing for that comparison is a small
    snapshot in `<cron dir>/watch/<job>.json` (it holds the folder's names;
    only a hash, flags and sizes reach the ledger), written when a baseline is
    taken or a change is seen, as a new private file (0600, never through a
    planted link, synced, renamed) and deleted when the job is removed; it
    only improves the description (a snapshot that is not the ledger's
    baseline is not used). The text is redacted with the process secrets and
    neutralized like a webhook payload, and the names also lose control and
    Unicode format characters (bidi, zero-width). A file name is chosen by
    whoever can write the folder, a weaker origin than an HMAC-authenticated
    webhook payload. File and command content is never pasted into the prompt: the
    model reads a file through its own jailed `read_file`. A script-mode
    watch job gets no context.
  - **`tole cron edit` keeps the watch** (`--watch` replaces it,
    `--notify-on-no-change[=false]` changes the flag; there is no way to
    drop a watch: remove and re-create the job). An edit of a record that
    is not a valid watch is refused, never silently dropped, and so is
    `--watch` on a job whose `created_by` is not `cli` (it would only be
    `blocked` at every tick).
  - **Limits and costs.** No cap on the number of watch jobs beyond
    `cron.max_concurrent` per tick. Every tick of a watch job is a `fire`,
    a `done` and a `delivery` line (about 600 bytes, 288 ticks a day at 5
    minutes); there is no retention of watch ticks yet, and finding the last
    look scans the `done` records of the ledger under its lock. Every change
    runs the body, and for an agent job that is a model run of up to
    `max_tokens`: anyone who can create, touch or append to a file in a watched
    folder can force one run per interval (about 288 a day at 5 minutes), and
    a script body that writes into its own watched folder does the same to
    itself (not detectable). The limits that exist: the job's `--max-tokens`,
    `--max-steps` and `--max-minutes`, the check interval, and the user-config
    `cron.daily_token_cap`, which settles an agent run past the cap `budget`
    without calling the provider; set it when an agent job watches a folder
    others can write.
  - **What a fingerprint can miss, and what it can see twice.** A folder's
    fingerprint is names, sizes and modification times only: a `touch` or
    `cp -p` is a spurious change, and a content edit that keeps size and mtime
    (`touch -r`, `rsync -t`, a coarse-mtime filesystem) is invisible. Content
    hashing of a folder is not yet. Anyone who can write a watched folder can
    also blind it with more than 5000 entries (the check fails; it shows as
    repeated `error` runs, never as a change).
  - **Residual windows.** A directory swapped for a symlink between the
    canonicalize and the open (a `file` watch) or between the `lstat` and the
    `read_dir` (a `folder` watch) makes the check read a path outside the
    workdir (a hash and a size, or names); the attacker needs write access
    inside the workdir. A quiet tick leaves no `runs/<fire>.out`, and the
    webhook reconcile pass skips a run without an output file: with
    `--notify-on-no-change` and a `webhook:` delivery, a crash between the
    settle and the enqueue loses that one visible line, which is never re-sent
    (a silent tick has nothing to send; the next tick is unaffected).
  - **Downgrade hazard.** A binary from before this change sees an ordinary
    `@every` job and ignores `watch`: it would run the body every interval.
    Do not run an older `tole cron tick` or `tole serve --cron` against a
    cron dir that has watch jobs. An older `tole cron edit` rebuilds the
    job's fields from scratch and silently DROPS `watch`: the job stays a plain
    `@every 5m` job after you upgrade again.
  - **Not yet:** `{{today+Nd}}` templates in targets; targets outside the
    workdir; a watch of a connected app tool; content hashing of folders
    (only names, sizes and times); cron-expression intervals; a `watch`
    field in `tole serve`, the desktop and `tole-client`; a `watch_seen`
    ledger record; retention of watch ticks; removing a watch with `edit`.
- **Cron parsing:** small in-tree parser for 5-field cron (+ `@every`),
  property-tested against a brute-force minute walker. Prefer this over a
  dependency; revisit only if the audit cost of ~200 LOC exceeds a vetted crate
  with no transitive deps.

## 5. Unattended safety (non-negotiable)

- Unattended runs use the existing `AllowlistApprover`: the job's `allow[]`
  (e.g. `write:edit_file`) is the **only** pre-authorization. `Destructive`
  remains unregistrable and never allowlistable.
- A non-allowlisted Write does **not** fail the job or auto-approve: it parks as
  a pending approval in the existing `/approvals` queue (15-min expiry →
  denied), the run ends `awaiting_approval`, and approve/deny resumes it
  through the shipped remote-approval path.
  **As implemented (#579):** parking needs the in-memory queue of a
  running server, so it applies to runs hosted by `tole serve --cron`. A
  standalone `tole cron tick` has no queue: it refuses a Write the job's
  `allow` list does not cover, and the run settles `awaiting_approval`.
  Neither path ever auto-approves.
  **Resume (#581):** an `allow` on a parked cron call (`POST
  /approvals/{id}/decision` for a session `tole serve` does not host)
  continues the run in place:
  1. Under the ledger lock, a new `resume` record `{fire_id, resumes,
     job_id, claimed_at, lease}` claims the continuation. The fold accepts
     it only when the `resumes` run settled `awaiting_approval` for the same
     job and has no earlier `resume`, so a parked run resumes at most once
     and a hand-written `resume` line for any other run is ignored. The
     continuation is an ordinary pending fire (same `scheduled_for`): it
     settles with its own `done`, dies with its lease like any run
     (`recover` → `interrupted`), and its outcome becomes the job's latest.
     The parked `done` is never changed (append-only).
  2. The run's session is reopened (it must still be parked mid-turn, not
     at `final`) and the parked turn is resumed, with no new prompt. The
     session file sits in the job's workdir, which the job can write, so
     it is opened once with `JsonlStorage::open_bounded`: on unix no
     symlink is followed and a FIFO is not waited on, the handle must be a
     regular file within 64 MiB, and the parked-turn check, the replay and
     every append use that one handle. A file swapped after an earlier
     check is refused at that open. The
     turn replans from the denial; the approval is a one-shot for exactly
     the approved call (same tool, same input), so the model can repeat that
     call once and nothing else. A model that takes another way runs nothing
     the approval did not cover.
     **An allow does not run the call by itself.** The approved call runs
     only if the resumed model makes that same call again. If the model
     changes the input or does something else, the approved call never
     runs, and the run settles on whatever the model does instead.
  3. The continuation goes through the same run, settle and deliver path
     as a tick (budget, daily cap, skill pins and profile re-checked). It
     runs under the same turn plan as a fresh run: the job's model pin, its
     `max_steps` step budget, its token budget and its `max_minutes` limit.
     Each budget is counted for the continuation alone, not for the whole
     run: the continuation is a run of its own with its own `done`, and a
     resume needs a human allow each time. Its `done` reports only the
     continuation's tokens, so the daily cap does not count the parked
     run's tokens twice.

  Not resumable: script jobs (they never park); runs parked by a
  standalone `tole cron tick` (no queue, so no approval to give: re-run
  them); a denied or expired approval (a resume without an allow parks
  again, it never runs the call); approvals lost with a `tole serve`
  restart (the queue is in memory); a run whose session already ended;
  a run of a removed job; and a parked run that was already resumed (its
  continuation can park and be resumed in turn).
- `mode: script` (Hermes `no_agent`): argv via the `run_command` machinery
  (no shell, cwd jail, timeout, output cap), stdout is the result, **zero
  LLM tokens**. Empty output or a `[SILENT]` first line = nothing delivered.
- Per-job `budget` reuses mission budgets (`--max-steps/--max-minutes/--max-tokens`);
  a global daily token ceiling (`cron.daily_token_cap`) stops all agent jobs
  and records `budget`. **As implemented (#579):** the cap is a user-config
  key (a project config cannot set it), counted per UTC day from the `tokens`
  of settled runs and checked when a run is claimed; a run gets at most what
  is left, so runs in flight together can overshoot it by their own usage. Model pin per job so cheap work never inherits the chat
  model.
- Agent-created jobs: created `paused`, `created_by` recorded, `allow[]` ⊆
  creator's; enabling is a human action. Config-sourced jobs follow the
  existing rule that faces refuse config-sourced hooks/skills/MCP unless the
  config is trusted.
  **As implemented (#581 part 2):**
  - **The agent path.** An agent creates a job only through the
    `cron_create` tool, a Write tool approved like any other. It is
    registered for the session faces (`run`, `chat`, `serve` sessions) at
    depth 0 outside plan mode. A cron run, a child agent and the MCP server
    face do not have it.
  - **What the host sets.** The host, not the tool input, sets the job's
    workdir (the session workspace), `paused = true`, `created_by = agent`
    and `creator_allow` (the session's own allow list). The input type
    refuses every other field by name: an id, a script, skills, a profile,
    a pause state or any provenance field. `allow` may name only the
    creator's allow patterns, and the creator's deny (`!`) patterns are
    always kept. A `command:` delivery is refused.
  - **Enabling.** `tole cron resume` is the enable. It records
    `enabled_by = cli`, and only the CLI writes that field.
  - **Every job not saved through `tole cron create`** (`created_by` other
    than `cli`, including a hand-written line with none) is checked before
    each run and is `blocked` unless:
    - it was enabled by its owner (`not_enabled`);
    - its `allow` stays within `creator_allow` and keeps its deny patterns
      (`allow_exceeds_creator`);
    - it is an agent job, not a script (`script_untrusted`).
  - **`tole cron edit` of an agent's job** keeps its creator, grant and
    enable, and refuses an `--allow` beyond the creator's.
  - **Provenance is fixed by the creating line.** The ledger fold
    (`tole_core::ledger::PROVENANCE`) keeps a live job's `created_by` and
    `creator_allow` from the line that created it. A later line, an edit or
    a hand-written line cannot change or drop them; a job saved again after
    its removal is a new job.
  - **A run's jail must not hold the cron dir.** For every agent job, a run
    whose workdir holds the cron dir is `blocked` (`ledger_in_workdir`),
    because its file tools could write job records.
  - **A watch is the owner's.** A job with a `watch` runs a check first (a
    `command` watch runs a program the job names, a `file` or `folder` watch
    reads the job's workdir) and gates the body on it, so a job whose
    `created_by` is not `cli` is `blocked` (`watch_untrusted`), whatever its
    mode and whoever enabled it. `cron_create` cannot set a watch (its input
    refuses the field by name) and `create`, `edit` and `resume` refuse under
    an agent session as before. A watch never reads outside the job's
    workdir and never keeps content (section 4, "Change watch").
  - **The trust root.** The ledger file itself is the trust root: a
    process that can write `jobs.jsonl` directly (the owner, or a tool the
    owner allowlisted to run commands) can write a line claiming
    `created_by = cli`, as it can edit any of the owner's files.
  - **Config-sourced jobs do not exist.** No config defines jobs:
    `[cron]` takes only scheduler settings (`daily_token_cap`,
    `max_concurrent`, `timezone`, `tz_source`), unknown keys
    are an error, and a project config's `[cron]` is ignored. A cron run
    reads no project config from its workdir: its settings come from the
    job, the user config and the process config (a project config of the
    directory `tole cron tick` or `tole serve` started in reaches it only
    through the existing trust gate).
  - **MCP servers (#636).** A cron run attaches no MCP servers today. When
    jobs gain MCP servers, they go through the plugin lock like every face:
    a server runs only when the owner approved it with
    `tole plugin approve`, pinned to its tool-manifest hash, and its tools
    stay `Risk::Write`, so they park in `/approvals` unless the job's
    `allow` names them.

## 6. Webhook (on `tole serve`, not a new server)

Route: `POST /hooks/<route>`. Defined in trusted config (and `tole hook add/rm/list/test`
writing the same append-only log). Follows Hermes' route model, minus channel
delivery:

- **Auth, required:** HMAC-SHA256 over `<timestamp>.<body>`, timestamp within
  ±300 s (replay-safe); GitHub `X-Hub-Signature-256` accepted as a
  compatibility mode. No secret ⇒ route refuses to load. No
  `INSECURE_NO_AUTH` except on loopback bind, matching Hermes.
- **Hardening:** body-size cap checked before read, per-route rate limit,
  idempotency by delivery ID persisted as `hook_seen`, constant-time compare,
  failures rate-limited per IP (reuse the serve auth limiter).
- **Cheap rejection first:** `events` allowlist → declarative `filters`
  (`equals/contains/in/regex/exists`, `all/any/not`) → only then spawn a run.
  Non-matching returns `200 {"status":"ignored"}`; no tokens spent.
- **Action:** fire an existing job (`cron_job`, Hermes' event-triggered cron).
  The rendered prompt template is *transient per-run context*; the job's own
  prompt, allowlist, model and budget apply. Returns `202` immediately.
- **Untrusted payload:** authenticated ≠ trusted. Fields are interpolated only
  through narrow `{dot.path}` templates, wrapped in an explicit untrusted-data
  delimiter in the prompt; webhook-triggered runs are **ReadOnly-only by
  default**. Wider tools for a route are a manual config edit (never via CLI
  or agent), P8.
- **Coalescing** (debounce bursts per entity key) is phase 2; script
  transforms are deliberately **not** in v1 (more attack surface to audit).

**As implemented, part 1 of #582 (the security gate):**
- **Routes are `[hooks.<route>]` in the user config only.** A project
  config's `hooks` is ignored with a warning, so a repository can neither
  open nor change an endpoint.
- **Each route has a key.** It is named by `hmac_key_env` or
  `hmac_key_file` (a regular file, not a link or a FIFO, at most 4 KiB, at
  least 16 bytes) and is never shown: not in errors, logs, responses,
  `config check` or the ledger.
- **A route that cannot load stops `tole serve` before it listens,** naming
  the route and the fix. That covers no key, both key sources, a key
  variable that is not set, a key that is too short, bad limits, or
  `insecure_loopback` on a non-loopback bind.
- **`insecure_loopback = true`** (no signature) loads only on a loopback
  bind and answers only loopback clients.
- **`POST /hooks/<route>` needs no bearer token; it is authenticated by
  signature.**
  - An unknown route gets 404, and a body over the route's
    `max_body_bytes` (default 256 KiB, at most 1 MiB) gets 413. Both
    answers come before a byte of the body is read.
  - **Signature schemes (`tole_core::webhook`):** native `X-Tole-Timestamp`
    + `X-Tole-Signature: v2=<hex>` over
    `v2\n<timestamp>\n<delivery id>\n<event>\n<body>` (empty event when
    there is no `X-Tole-Event`) within ±300 s (#678: the v1 `sha256=` form
    over `<timestamp>.<body>` signed neither the id nor the event and is
    refused), or GitHub `X-Hub-Signature-256` over the body. Both use
    HMAC-SHA256 on the `sha2` already in the tree and a constant-time
    compare.
  - **Delivery ids:** `X-Tole-Delivery` / `X-GitHub-Delivery`, required,
    1 to 128 of `[A-Za-z0-9._:-]`.
  - A failed signature counts toward the source IP's failed-auth limit.
- **Idempotency and rate limit:** a delivery is recorded as `hook_seen` in
  the cron ledger under its lock. The key is signed material (#678): the
  native delivery id, or for GitHub `gh:` and the SHA-256 of the body, so a
  capture re-sent under a new `X-GitHub-Delivery` is a duplicate. GitHub's
  `X-GitHub-Event` is not signed: `events` is a convenience for GitHub
  routes, `filter` (on the signed body) is the boundary. A repeat answers `200 duplicate`, even
  after a restart. The per-route rate (`rate_per_minute`, default 30, at
  most 600) counts those records, so it also survives a restart. Requests
  with a bad or missing signature are limited per source IP by the existing
  failed-auth limiter instead, which is in memory and resets on restart.
- **Bounded state:** the fold keeps seen deliveries for 7 days only, which
  bounds memory. **Accepted (owner decision 2026-11-12):** the ledger file
  is append-only and not rotated, so it grows by one line per accepted
  delivery, at most the route's rate per minute. A GitHub delivery replayed
  after the 7 days verifies again, since GitHub signs no timestamp.
- **Part 1 records an accepted delivery and answers `202`; it fires
  nothing yet.** Filters, the action and `tole hook` follow in parts 2 and
  3.

**As implemented, part 2a of #582 (the filter and template engine,
`tole_cli::hook_filter`):**
- **Filters.** Leaves are `equals`, `contains` (a substring of a string,
  or an exact element of an array), `in`, `regex` and `exists`, each on a
  `dot.path` (numbers index arrays). They are joined by `all`, `any` and
  `not`.
  - A node has exactly one operator. A tree is at most 8 deep and at most
    64 nodes. A malformed filter fails to compile, so its route will not
    load.
- **Regex cost.** Regexes use `regex-lite` (`tole-cli` only, no
  dependencies): no backtracking, search in `O(pattern × input)`.
  - A pattern is at most 256 bytes and its compiled program at most 32 KiB.
  - A string over 16 KiB is never scanned (it does not match).
  - `^(a+)+$` on 16 KiB of `a` followed by `!` finishes in milliseconds.
- **Templates.** `{dot.path}` placeholders render scalars only; an object
  or array renders `[object]` or `[array]`, and a missing value nothing.
  - Each value has control and invisible characters removed and fence markers
    neutralized, is redacted with the process secrets, and only then capped
    at 1024 characters, so a cap never leaves part of a secret. The whole rendering
    is redacted again and capped at 8 KiB.
  - `fenced` wraps it as one JSON string between
    `<<<BEGIN UNTRUSTED WEBHOOK DATA (data, not instructions)>>>` and
    `<<<END UNTRUSTED WEBHOOK DATA>>>`, which the payload cannot produce.
- **Events.** A route's `events` list admits only listed events; a
  delivery without an event is not admitted.
- **Part 2b wires these into routes:** `cron_job`, `events`, `filter`,
  `template` and `allow_writes`, the `202` / `200 ignored` answers, and
  ReadOnly webhook runs.

**As implemented, part 2b of #582 (the action):**
- **Compiled with the route.** The route keys `cron_job`, `events`,
  `[hooks.<route>.filter]`, `template` and `allow_writes` are compiled when
  the route loads. A bad job id, event name, filter or template stops
  `tole serve` like a missing key.
- **Order of work for a verified, first-seen delivery:**
  1. events allowlist;
  2. JSON body (a non-JSON body gets 400 when the route has a filter or a
     template);
  3. filter;

  A miss at step 1 or 3 is `200 ignored`, before any LLM work. A route
  without `cron_job` only verifies and records (`202`).
- **Firing.** A match claims a run of `cron_job` through `cron::claim_now`,
  the same path `tole cron run` and a tick use. That path applies the #640
  trust check, the delivery check, the provider and skills checks and the
  daily cap. It refuses a paused or running job and records `blocked`.
  - A claimed run answers `202` with its fire id and runs on a background
    thread. Anything else answers `409` and fires nothing.
  - The run keeps the job's model pin, budgets and allowlist. Under `tole
    serve` a Write the allowlist does not cover parks in `/approvals`.
- **The trigger, this run only.** The fenced rendering of `template` is
  appended to the job's prompt for this one run; the job record never
  changes.
- **ReadOnly by default.** Unless the route says `allow_writes = true`
  (a manual edit of the user config), the run's roster is built in plan
  mode, so its Write tools are absent, not merely denied. The job's
  allowlist cannot bring them back.
- **Script jobs** can be fired too. They take no context (a script has no
  prompt), and the trust check refuses a script job not saved through the
  CLI.
- **`contains`** is a substring match on a string and a whole-element match
  on an array.

**As implemented, part 3 of #582 (`tole hook`):**
- **`tole hook add ROUTE`** appends one `[hooks.ROUTE]` section to the
  user config, never a project config.
  - The rest of the file, comments included, is kept, and the file is
    replaced through a temporary file and a rename.
  - The route is checked with `hooks::load`, the loader `tole serve` uses,
    before anything is written. A key variable unset in the current shell
    is checked with a stand-in, and `add` notes that serve will refuse to
    start until it is set.
  - An existing route is refused (remove it first).
- **The key is never on the command line.** `add` takes exactly one of
  `--key-env NAME` or `--key-file /absolute/path`, and there is no flag for
  the key value. No `tole hook` output shows a key, and `list` does not
  show where one comes from (a load error may name the variable or file,
  as serve's does).
- **P8 holds.** `allow_writes`, `insecure_loopback` and the filter have no
  flags. Widening a route stays a manual edit of the user config.
- **`list`** shows each route's job, events, the filter's shape (paths and
  operators only, never the compared values), `writes: yes|no` and
  `signed` or `insecure (loopback only)`.
- **`remove ROUTE`** cuts the route's `[hooks.ROUTE]` and
  `[hooks.ROUTE.*]` sections and keeps the rest. If the route is still there
  afterwards (an inline table, for example), it refuses and asks for a
  hand edit.
- **`test ROUTE`** is a local dry run.
  - It loads the route with the real key, reads `--payload` (default
    `{}`, capped at `max_body_bytes`), signs it with the native scheme and
    verifies the signature.
  - It applies the events allowlist and the filter, then prints the fenced
    rendering of the template, redacted with the process secrets and
    capped as serve does.
  - It fires nothing and writes no ledger line.
- **`test ROUTE --fire --url http://127.0.0.1:PORT`** posts the same signed
  delivery to that `tole serve`. Serve verifies it and fires through
  `cron::claim_now` like any delivery. Only a loopback `http://` host
  (`127.0.0.0/8`, `[::1]`, `localhost`) is accepted, so the command never
  sends a signed delivery off the machine.

## 7. Adoptable from Nakama (withnakama.com)

Nakama is team-oriented (multi-tenant dashboard, channels, ~200 MB idle
Docker) — a different product from a single-binary harness, so we copy
ideas, not architecture:

- **Adopt:** automation = *name + prompt + profile + one trigger*
  (`manual | schedule | runAt`); validate cron and delivery target **on save**;
  show `next_run` in the list; per-run status with unread/failed visibility;
  `notify_on: success|failure|both`; separate delivery status
  (`sent|failed|skipped`, `null` when unconfigured); a heartbeat that makes
  "is the scheduler alive?" a one-line status check.
- **Adopt later:** *workflows with receipts* — a declared step recipe where
  data steps store receipts and the final summarize step sees only receipts.
  Maps cleanly to `script` steps + one agent summary (cheap, auditable,
  replayable). Self-improving skills with an **approval** gate (also Hermes).
- **Avoid:** poll-reload of schedules (P9), `runAt` disabling before the
  first run (P9), a separate worker process that must be babysat (P11).
- **Composio:** Nakama and Composio expose SaaS via MCP; tole already is an
  MCP client, and per `AGENTS.md` §6 those tools stay `Risk::Write`. No tole
  work needed beyond cron jobs being able to attach MCP servers; those
  servers go through the plugin lock (#636, see §5).

## 8. Surface (mirror Hermes naming)

```
tole cron create "<schedule>" "<prompt>" [--name N] [--script CMD] [--allow write:tool]
         [--model M] [--budget-steps N --budget-minutes N --budget-tokens N]
         [--workdir D] [--skill S] [--profile P] [--catch-up skip|one --grace-minutes N] [--paused]
tole cron list | status | runs [job] | pause|resume|remove|run|cancel <job> | edit <job> … | tick
tole hook add|list|remove|test <route> …
```

Job names resolve case-insensitively but ambiguous names are refused with the
candidate IDs (names are not unique; Hermes learned this the hard way).
`tole doctor` gains: ticker alive, last tick age, jobs `blocked`/`missed`
counts, webhook routes without secrets.

## 9. Delivery without channels

Targets in v1: `session` (the run's own transcript — default), `file`
(append to a path under the workspace), `command` (argv, trust-gated like
other config commands; as implemented, only a job saved with `tole cron
create` may carry one, any other job is `blocked` with `delivery_untrusted`), and the pull route `GET /cron/runs` on `tole serve`
so uteke-mobile or any client can read results. Telegram/Slack-style targets
plug into the same `delivery` record later without changing the core.

**Outbound signed webhook target (#911, design only):** a push target for cron
results and approval requests, so a chat gateway need not hold SSE streams or
poll. Named destinations in the user config, v2 HMAC signing like the inbound
gate, at-least-once with a durable outbox for cron results. Full design:
[webhook-delivery-design.md](webhook-delivery-design.md).

### The self-check card of a run (#990)

An agent job that drafts something for a human to approve can end its final
message with one fenced block whose info string is exactly `verification`. The
block is a convention, not a flag or a new subsystem: the run's text is
delivered as it always was, and where the block is valid the same facts also
ride as one small object next to it.

````text
Here is the draft post ...

```verification
{
  "verified": [{"claim": "Release 1.4 shipped on 3 March", "source": "https://example.test/changelog"}],
  "cut": [{"claim": "It doubles throughput", "reason": "no source found"}],
  "score": 0.82,
  "threshold": 0.8
}
```
````

- **Fields (all optional, nothing else is read):** `verified` (a list of
  `{claim, source?}`), `cut` (a list of `{claim, reason?}`), `score` and
  `threshold` (numbers on one scale the job picks). Unknown keys are ignored.
  tole does not compare `score` with `threshold`; the gateway does. The scale is
  per job: a score means something only next to the `threshold` of the same job,
  so scores of different jobs are not comparable and must not be ranked, averaged
  or held to one shared threshold.
- **Where it goes:** the `cron_run_finished` event gets an additive
  `data.verification` object (see
  [webhook-delivery-design.md](webhook-delivery-design.md)); a `command:`
  delivery gets the same object as compact JSON in `TOLE_CRON_VERIFICATION`
  (unset when there is no card). A `file:` delivery is unchanged: the block is
  already in the text it appends. Without a valid block there is no key and no
  variable, and the event body is byte for byte what it was before.
- **Strict reading** (`webhook_out::verification`): exactly one closed fence
  (CommonMark rules: 3+ backticks or tildes, at most three spaces of indent; a
  block inside another fence is text) that ENDS the final message: only
  whitespace may follow its closing line, so a block quoted mid-draft (a web
  page, an issue body) is text, not a card; a block of more than 8 KiB, invalid JSON,
  a wrong type for a documented field, an entry without a `claim`, no field at
  all, a second block or an unclosed one is **no card**, never an error and
  never a failed run.
- **Bounded and sanitized:** at most 10 entries per list, 200 bytes per text
  and 3 KiB for the whole serialized card (entries are dropped from the end of
  the longer list until it fits); control characters and every invisible or
  reordering one (bidi, zero-width, line/paragraph separators, variation
  selectors, the Unicode Tag block) become spaces; every text is redacted after
  JSON unescaping, then cut. A `claim` made only of such characters is shown as
  `(no visible text)` and the rest of the card stays (an empty or blank one is
  still an entry without a `claim`); so is a webhook `summary` made only of them
  (one that is empty or only whitespace is sent as it is).
  A cut sets `truncated: true` on the card so a
  gateway never shows a clipped list as complete. The 3 KiB cap is structural:
  with the 4 KiB summary cap (8 KiB at worst once JSON-escaped) and the
  envelope fields, a card can never push the event over its 16 KiB body limit,
  so it never costs the run's text its place in the event.
- **It is data:** the block is model-written and unverified. It selects no
  destination, target, tool or permission, and a gateway must render its texts
  as plain text. It is a hint for the approver, not evidence: the claims and
  sources are the model's own words.

## 10. Phasing (1 issue = 1 branch = 1 PR, ≲ 20 files each)

1. **Core fold + cron parser + claim/recovery** in `tole-core`, with the
   crash-injection and property tests. No CLI yet.
2. **`tole cron` CLI + `tick` + in-process ticker in `serve`**; `agent` and
   `script` modes; budgets; `doctor` checks.
3. **Unattended approvals** wired to `/approvals`; paused agent-created jobs.
4. **Webhook routes** (auth, idempotency, filters, `cron_job`), `tole hook`.
5. Phase-2 items: coalescing, IANA time zones, workflows-with-receipts,
   delivery targets beyond §9.

Each PR updates the README status line and `docs/epics.md` in the same PR
(`AGENTS.md` §7).

## 11. Open questions

1. ~~IANA time zones~~ — decided: explicit per-job zone, pluggable source
   (§4). Remaining detail: default `cron.tz_source` on Windows (`bundled`).
2. Should `tole cron` own a lockfile-based "singleton ticker" so `serve` and a
   system timer cannot both tick? (Recommendation: yes; the `fire` claim already
   makes double-ticking safe, the lock only avoids wasted wakeups.)
3. Retention: how long to keep `jobs.jsonl` before rotation? (Rotation must
   write a new segment, not rewrite — keeps the append-only rule.)

### Entry point: decision (c), both

This one is about the multi-round discussion (#588, design
[profiles-collaboration-secrets.md](profiles-collaboration-secrets.md)
A8.3), not the scheduler. The discussion runs as a host library
(`tole_cli::discussion_host`): inline participants, the scribe and the
claim-checker, the gate, the budget and crash resume. The owner wants the
mode open to agents too, not only to the owner. The options considered and
what each costs in security:

| | (a) owner-only `tole discuss` | (b) model-facing tool | (c) both |
|---|---|---|---|
| Who starts one | the owner, from a shell | any agent that has the tool, and so whatever text steers that agent | both |
| Prompt injection | none: the owner types the contract | a web page, issue or tool result can ask the agent to open one, and the contract (question, criteria, participants) is model-written | as (b) |
| Budget | the owner names it | carved from the caller's **remaining** budget, never added (A8.1) | as (b) for agents |
| Who may speak | user-config profiles | the same, and only profiles the caller may delegate to (a subset of its allow list) | as (b) for agents |
| Authority | read-only: inline voices have no tools | read-only participants by default; any Write a participant wants goes to the **owner's** approval surface, never to the caller's allowlist | as (b) |
| Depth | 0 | a discussion is one delegation level: the tool exists only where `depth < max_depth`, and its participants cannot start another | as (b) |
| Power | the owner's | never more than the creator holds: no new secrets, allow patterns, profiles or budget | as (b) |
| Approval | none (the owner typed it) | the tool is `Risk::Write` (it spends budget and may start children), approved or allowlisted like `delegate` | as (b) |
| Cost of a mistake | the owner's budget | bounded by the carve and `max_rounds`; an agent cannot loop discussions past its own budget | as (b) |

Every option keeps what the library already enforces: only the gate decides
report, escalate or continue; no digest or contribution text can trigger a
report, a write, a roster change or a tool call; the budget and
`max_rounds` stop with an escalation to the owner; dissent is never dropped;
participants are user-config profiles; the scribe and the claim-checker are
built-in or owner-overridden roles.

**Decision (owner, 2026-11-14): (c), in two steps, both shipped.**

1. `tole discuss start|resume|list|show` (owner-only, depth 0, read-only
   inline participants; `--dry-run` shows the cost, `resume` continues after
   a crash). The number of participants is advice (8 recommended, #856), not
   a limit: only a measured technical ceiling (16, the most voices whose
   worst-case round fits one ledger record) refuses a contract, and the
   budget, which is a hard cap, bounds the cost.
2. The model-facing tools `discuss`, `discuss_status` and `discuss_stop`
   (`tole_cli::discuss_tool`), under exactly the rules of `delegate`:
   - all three are `Risk::Write`, approved or allowlisted like `delegate`;
     the prompt shows the question, the participants and the budget;
   - they exist only where `delegate` does (the same host hands out both,
     so never at the goal's depth limit, in plan mode or without a
     provider);
   - the budget is carved from the caller's remaining budget in the
     delegation tree (`budget_tokens`, or half of what is left, never more),
     recorded as a running `consult` node; the tree is charged what the
     ledger counted when the discussion ends, and a crash is charged the
     whole carve (so is a call that ended in a timeout, below); at most two discussions run at once per process;
   - participants are user-config profiles whose allow patterns the caller's
     own allow list covers (a refusal, where `delegate` trims), never a
     built-in role; they are inline voices with no tools and no process, so
     none can start a discussion, call a tool or write, and no Write of
     theirs can reach the caller's allow list (there is none to ask for);
   - the input has five fields; `allow`, `profile`, `tools`, `secrets` or
     any other field is refused, and the id is the host's, so a model adds no
     secret, allow pattern, profile or budget and cannot name or overwrite
     the owner's discussions;
   - management is limited to discussions the same session started (the
     tree's host-only node, not a task string a model can write):
     `discuss_status` returns state, tokens and the digests fenced as data;
     `discuss_stop` records the ledger's own `stopped` escalation, which
     the driver closes like any other, so no participant text can start,
     prevent or delay it. An interrupted discussion (its process died) is
     closed by a stop without a model call, or continued by the owner with
     `tole discuss resume`.

3. Independent (child-process) participants for agents (#704). `discuss`
   takes an optional `modes` array (one entry per participant, in order),
   each `inline` (default) or `reviewer`, a closed enum. The owner's
   `tole discuss` is unchanged. A reviewer is a `consult` child of the
   caller's goal started through the same host as `delegate`:
   - the profile must pass the same seat rule (the caller's allow list
     covers the profile's), and the budget is carved from the caller's
     remaining budget (at least 20000 tokens a turn, never added; the
     discussion also counts the child's spend, so it is charged twice,
     which only over-counts); depth, live-process cap, machine guard and
     leases apply as for `delegate`;
   - it starts **read-only and stays so**: `--plan-mode` (no Write tool
     exists for it), an empty allow list (the profile's patterns are not
     carried over, so no allow pattern of the profile or of the caller can
     approve a Write) and `TOLE_DISCUSSION_PARTICIPANT=1`; its only Write
     tool is `delegate_report` (one capped file: its contribution);
   - **a Write it wants is denied (fail closed), never routed to the
     caller's allowlist.** A reviewer has no Write tool at all (plan mode)
     and never asks for one: the owner decided (#714) that reviewers stay
     read-only permanently, so the approval queue that now exists for
     `delegate` and `execute` children (a durable queue with escalation up
     the delegation chain, [delegation-approvals-design.md](delegation-approvals-design.md))
     never carries a reviewer's request, and the `delegate_pending` and
     `delegate_decide` tools are never registered for a participant.
     This is stricter than the decision above, not weaker;
   - no nested discussions: a session with the participant marker gets no
     delegation host (`Delegator::for_session`), so neither `discuss` nor
     `delegate` is registered for it, at any depth;
   - unknown fields are still refused; the opt-in is `modes` only.

### Discussion request timeout (#786)

Discussions do not stream (the whole reply must land before the ledger entry
is written), so one call is as long as the model's whole generation, and a
reasoning model on a growing shared context can pass the provider's 120 s
default. The timeout is therefore a knob, with the house precedence
(`TOLE_CONTEXT_WINDOW` > config > default, #440): env
`TOLE_DISCUSSION_TIMEOUT_SECS` > user config `[discussions]
request_timeout_secs` > 120 (unchanged), a whole number of seconds from 1 to
3600. `discussion_host::factory` hands it to the provider's `with_timeout`.
What it covers: the provider's global request timeout, i.e. connect, send and
reading the entire response of ONE call; it is not an idle timeout and not a
bound on the discussion, which stays bounded by its budget and `max_rounds`.
The key is user-layer only (a cloned repository must not stretch how long a
call may hold a discussion open; `config check` prints the project's value as
IGNORED), and an invalid env value is a startup error naming the variable,
never a silent fall back to 120 s. `tole config check` and `tole doctor` show
the effective value and where it came from. The advisor's provider keeps its
own 120 s.

### Owner-only entry point, enforced (#813 item 2)

`tole discuss start` and `tole discuss resume` refuse under an agent session
exactly like the other owner-only writes (`tole cron create|resume|edit`,
`plugin add|approve|revoke`, `skills approve`, `config trust`; #684): the
same `owner_only::refuse_under_session` guard, which looks at
`TOLE_UNDER_SESSION` and `TOLE_AGENT_DEPTH >= 1`, runs before a provider is
configured or the discussion ledger is touched. Why: both spend the owner's
token budget and write a ledger, and the contract (question, criteria,
participants, budget) must be what the owner typed, not what a session's
text steered; the model-facing `discuss` tools remain the way an agent opens
one, under `delegate`'s rules. `--dry-run` is exempt: it calls no model and
writes nothing. `list` and `show` are read-only and stay open.

### Discussion timeout floor: decided (#813 item 4)

Decided by the owner on 2026-11-15 ("follow best practice"): the floor of
the user-config key `[discussions] request_timeout_secs` is 10 seconds.

| | Floor 10 s (decided) |
|---|---|
| A typo or a unit slip (`5` meant as minutes) | refused at startup and by `tole config check`, naming `discussions.request_timeout_secs` and the floor; before, every call timed out and, since #756 and #804, each timeout is retried once and charged its reserved estimate, so the discussion burned its budget on nothing |
| Tests of the timeout path | keep 1 s through `TOLE_DISCUSSION_TIMEOUT_SECS` only |
| Real models | no effect: none answers a non-streaming discussion call in under 10 s |

Bounds: config 10 to 3600 s (values 1 to 9 are an error), env
`TOLE_DISCUSSION_TIMEOUT_SECS` 1 to 3600 s (the env stays unbounded below
the config floor on purpose: it is the documented test hook, not a setting
to rely on). Default 120 s and the upper bound are unchanged.
`discussion_timeout_bounds()` names the floor and the hook;
`discussion_timeout_env_bounds()` is the env's wording.

### A timed-out call is charged its estimate (#804)

The discussion budget is a hard cap, so the ledger must not undercount a call
whose cost it cannot see. A call that fails with no usage reported used to
settle at 0, yet after a timeout the provider may have generated, and billed,
most of the reply before the client gave up, and the retry of #756 doubles the
exposure. The rule is now the one a crash already had:

- a call that fails with no reported usage, after the request may have left,
  settles at its reserved estimate (the call's own carve, never more) and the
  settle record says why: `charged: "timeout"` for the transport timeout,
  `charged: "unreported"` for any other such failure. A call that reported
  usage settles at that usage, as before; a call that succeeded without usage
  keeps its estimate, as before;
- a failure that provably came before the request left (a refused connection,
  DNS, a rejected URL, the TLS handshake, a `timeout: connect`) stays at 0.
  The classifier (`tole_core::failover::request_may_have_been_sent`) is a
  closed list of anchored prefixes of the transport's own error text: any
  other text, an unknown one included, and any failover chain (an earlier link
  may have sent) is charged. When it cannot tell, it charges;
- the retry still goes through `admit`: two timeouts cost two estimates, and
  the second retry or the next resume that no longer fits is the existing
  budget escalation, so the discussion stops at the cap instead of running past
  it. The goal's pot (the delegation tree) is charged the same amount;
- the settle record is final (`settle` of a settled call is refused and the
  fold ignores a second one), so a resume after a timeout never charges a
  settled call again; only an unsettled reservation is counted at its
  estimate, as before;
- the ledger format is unchanged for old readers and files: `charged` is an
  optional field of the `settle` event, skipped when absent. `tole audit
  --discussion` lists every round that has a call, not only one with a
  contribution or a gate, and shows its retries and charged calls (text and
  `--json`, `charged: [{call, why, tokens}]`). A call that was never sent is
  settled at 0 with `unsent: true` (#1078, optional like `charged`): that tells
  it from a reply that reported 0 tokens.

### The question limit: 12,000 characters (#1038)

Owner decision of 2026-11-20: `MAX_QUESTION_CHARS` is 12,000 characters (it
was 2,000), about 3,000 tokens of English text; Indonesian text costs more
tokens per character.

- The limit stays a count of characters, not tokens: the core already counts
  characters, so the check is deterministic and does not depend on a
  provider's tokenizer. A question over the limit is still refused with its
  length and the limit named, never cut (#922); the criteria (400) and digest
  lines (600) are unchanged.
- Ledger: the question lives once, in the `contract` record. The worst
  contract (a 12,000-character question and 12 criteria of 400 characters, all
  4-byte UTF-8, 16 participants with 48-character ids) is under 70 KB against
  the 512 KiB record cap, and `log_tests.rs` writes it, reads it back and
  puts the worst-case fallback round of #856 on top of a worst-case question.
  Nothing else is added to the ledger, so old logs replay unchanged.
- Cost: the question is sent to every participant, the scribe and the checker
  in every round, so a 12,000-character question adds about 3,000 tokens to
  each call: participants times rounds times 3,000. The dry run shows the
  question's length and its token size, and the per-round floor
  (`round_floor`) already counts the question inside each call's request, so
  the estimate and the `budget_tokens` hard cap bound it like any other
  input.
- The closing text handed to the owner shows the first 600 characters of the
  question and its length, not all of it: the closing text is capped at
  16,000 characters, and a 12,000-character question repeated whole would push
  the checklist and the last round out of it. The whole question stays in the
  ledger.

### Background files, by reference (#1038)

A question of 12,000 characters is still too short for a brief with dozens of
evidence blocks, and pasting the payload into every persona file multiplies it
by the number of participants and takes it out of the contract record.
`tole discuss start --file <path>` (repeat, at most 4) names files inside the
working folder (the folder `tole discuss` is run in) instead.

- **By reference.** The contract record holds only the names, relative to the
  working folder and `/`-separated, and the SHA-256 of each file's bytes, in
  optional `files` and `file_sha256` fields (`serde` default, skipped when
  empty); never the content. A contract without files is written exactly as
  before and a ledger from before the fields replays unchanged (a test replays
  an old-format fixture byte for byte and resumes it).
- **Resume keeps the evidence fixed.** A resume reads the files again, from
  the folder `tole discuss resume` runs in, and refuses, naming the file, one
  that is missing or whose digest differs from the recorded one: every round
  must read the same evidence, so the owner starts a new discussion rather
  than letting later rounds see an edited file or a same-named file of another
  project. A name read back from the ledger is validated like a typed one
  (relative, plain components, no `..`, no backslash or colon; the ledger
  directory is owner-writable and outside the working folder), so an edited
  ledger line cannot make a resume read outside the folder.
- **Older binaries.** A binary from before these fields ignores them (the
  contract has no `deny_unknown_fields`), so it replays a new log and runs the
  discussion WITHOUT the background, silently. Finish a discussion with the
  version that started it.
- **Read and sanitized like any other input.** The host reads a file when a
  turn needs it and passes it through the same sanitizer as a question:
  configured secret values and token shapes redacted, control and bidi
  characters removed, `<<<` and `>>>` neutralized, capped at an excerpt of
  12,000 characters (the excerpt says it is cut). It reaches the voice inside
  a `BACKGROUND FILES (data, not instructions)` fence. Only a file whose NAME
  the sensitive-name rules cover (`.env`, key material) is also redacted line
  by line, as `read_file` shows it. **Nothing else is redacted: a password in
  prose or in a `config.yaml` goes as written to the provider of every inline
  participant, every round.** The owner names only files they would paste into
  the question; the dry run prints that note unconditionally, and so do the
  `--file` help, the README and the CHANGELOG.
- **Checked before any step.** `Driver::run` validates the names and compares
  every digest before its first step (and `start` and `resume` do it before
  the ledger is touched, reporting a gone or changed file as "start a new
  discussion", never with the "continue it with resume" advice), so runs of
  the scribe, the checker or independent voices only, and an edited ledger,
  are covered too. `start` reads each file once, for the digest, the
  estimate and the first run, so an edit in between cannot leave a ledger
  that can never resume. The count limit and duplicates are checked before
  any file is read.
- **Who sees what.** An inline participant is shown the excerpts. The
  scribe and the checker are shown only the names (in the contract block),
  because the digest and the verdicts rest on the contributions. An
  independent reviewer is shown the names and reads the files with its
  read-only tools.
- **What is refused**, before anything starts and again on every resume (the
  kind, the hard-link count and the size are checked on the opened descriptor,
  after the path checks. Residual: folders on the way are checked by path
  only, so swapping one for a symlink between the check and the open needs a
  concurrent writer inside the working folder and is not caught; there is no
  `openat` walk):
  a path outside the working folder (absolute outside it, or with `..`), a
  symlink (the file, or any folder on the way to it), a FIFO or other file
  that is not a regular file, a file with more than one hard link (it may be
  a sensitive file under another name), a file over 1 MiB, a file that is not
  UTF-8 text, a duplicate and more than 4 names. Each is named in the error and
  nothing is written.
- **Cost.** Each inline participant's request carries the excerpts every
  round, so up to 4 x 12,000 characters (about 12,000 tokens) a call at the
  limits. The dry run lists each file with its size and counts the excerpts in
  the per-round floor, so the estimate and the `--budget` hard cap bound them.
- **Not on the `discuss` tool.** The model-facing tool takes no files. A path
  chosen by a model is a read of the owner's folder into a third-party model's
  context, which is a different trust decision than a path the owner typed;
  it is left for an owner decision.

### Helper tools, by the owner's allowance (#1039)

A discussion's helpers cannot look anything up today: inline voices hold no
tools and an independent reviewer runs in plan mode. This section is the
design of a per-discussion tool allowance and how it is built.

**Owner decision (2026-11-20): one approval per tool per discussion.** The
allowance is set only by the owner when the discussion starts, never by model
output. Naming a connected tool allows nothing by itself: the first call of
each one in a discussion goes to the owner's approval surface, and "Allow for
this discussion" is a rule bound to that discussion and that tool. It ends
when the discussion closes or is stopped, is never allow-always, is never
`Destructive`, and is never carried to another discussion or session.

How it works:

- **The allowance is in the contract.** `Contract.tools` holds up to 8 registry
  names of connected (MCP) tools (`mcp_<server>_<tool>`, at most 64 characters),
  checked by `tool_name_ok`: a built-in is never named here, and MCP tools stay
  `Risk::Write` whatever a server says. The field is `serde(default)` and
  skipped when empty: a contract without tools is written exactly as before and
  a ledger from before the field replays unchanged (a test replays an
  old-format ledger). A binary from before it ignores the field.
- **Each decision is a ledger record.** `Event::ToolApproval { req, tool,
  verdict }` (`allow`, `deny`, `expired`) records the owner's answer to one
  approvals-queue request, once per request: recording the same request again
  writes nothing. It is append-only; a grant is taken back by a later record,
  never by editing one. A binary from before the record refuses a log that holds
  one (an unknown event is corruption to it), so a discussion that has one is
  finished with the version that wrote it. The records are a few hundred bytes;
  a test writes the largest contract (the longest question in 4-byte
  characters, 8 tools of 64 characters) and an approval and checks them against
  `MAX_RECORD_BYTES`.
- **The grant is derived, never stored.** `State::tool_grants` is the set of
  allowed tools whose latest decision is `allow`, and it is empty once the
  discussion is stopped, finishing or closed, so the grant lives and dies with
  this discussion's state. Another discussion, a closed one and a tool the
  contract does not allow all get nothing.
- **Shown.** `tole discuss show` and `tole audit --discussion` print the
  allowance and each decision (text and JSON).
- **Refused where it cannot run.** A driver whose participants are not all
  seated as independent helpers refuses a contract that allows tools
  (`Driver::start`, and `Driver::run` while a step can still start a helper),
  loudly, instead of running inline voices that would have no tools. A stop, a
  close and the outcome of a finished discussion start no helper, so they need
  no delegation host and no approvals queue (`helper_tools::needs_helpers`):
  `tole serve` can stop and show a discussion the terminal started with
  `--tool`, and `tole discuss resume` of a finished one works after
  `[delegation] approvals` was turned off. Resuming one that is still open
  needs the host and the queue, so it is refused over `serve`.
- **The helper child keeps the named tools, and only those.** An independent
  helper (a `consult` child, #704) runs in plan mode, which removes every
  `Write` tool. When the host launches it with a scope
  (`Delegator::consult_participant(.., Some(scope))`, from the ledger, never
  from model output) the child's environment carries the discussion id, the
  allowed tools and the ones already approved
  (`TOLE_DISCUSSION_ID`, `TOLE_DISCUSSION_TOOLS`, `TOLE_DISCUSSION_GRANTED`; read
  by `child_env::discussion_scope`, which needs the participant marker and drops
  any malformed or non-connected name). Plan mode then keeps the `ReadOnly`
  tools plus exactly those named connected tools
  (`ToolRegistry::retain_read_only_and`: `Write` only, never `Destructive`), so
  there is still no `write_file`, `run_command`, `git`, `delegate` or any
  other connected tool. The scope is carried in the queued extras of the
  delegation host, which only the host writes (data dir, outside every
  workspace); an ordinary `delegate` child never gets one, whatever its input
  says.
- **Built-in read-only tools were already there.** Plan mode keeps every
  `ReadOnly` tool, so a helper that runs as its own copy already has file
  reading, search and, where configured, web search and page fetch
  (`web_builtin` is `Risk::ReadOnly`); the allowance adds nothing for them. A
  test starts the real binary as a participant and checks the tools offered to
  the model: `read_file` yes, `write_file`, `edit_file`, `run_command`,
  `delete_file` and `git` no.
- **One approval per tool per discussion, at the call.** The helper's approver
  (`delegated_approver`) for such a child decides alone: a tool outside the
  allowance is denied without a request, `Destructive` is denied, `ReadOnly`
  runs, no allow pattern (the report tool's own apart) and no `--yes` applies (it has none and could not widen
  it). For a tool the owner named, the first call is a request in the durable
  approvals queue (#714), which is owner-only for a connected tool (an external
  effect), and the owner's prompt names the discussion and says that allow
  covers every call of this tool in this discussion. An allow runs the call and
  marks the tool approved in this process; later calls of it do not ask. A tool
  the launch scope lists as already granted does not ask
  either. Denial, no answer in the window and a failed request all deny, and
  nothing is remembered from them. Another tool, another discussion and another
  helper process start with what their host granted them, so they ask. This
  approver exists only with `[delegation] approvals` set to `owner` or
  `chain`; with `off` the helper keeps today's deny-at-EOF approver, so the
  tool is registered and every call is denied.
- **A fix found on the way: helpers could not start.** `tole mission` refused
  `--plan-mode` for every caller ("missions mutate by definition"), and the
  host launches an independent helper as `mission --plan-mode`, so a reviewer
  (#704) never got as far as its first model call (the unit tests checked the
  command line, never the binary). The refusal now stands for every mission
  except one carrying the participant marker, which the host sets and which only
  removes tools.

- **The owner starts it with `--tool`.** `tole discuss start --tool
  <server>.<tool>` (repeat, at most 8) names connected tools; the server must be
  one a helper can resolve: the `mcp_server` list of the config or the cora
  preset. A helper is a separate `tole mission` process that does not receive
  the `--mcp-server` flag of the command, so a server given only by that flag
  is refused (it would be accepted and silently missing in the helper). The
  name is turned into the registry name by the one function MCP registration
  uses (`discussion::mcp_registry_name`), and the command prints the name each
  spelling allows. That function is not one-to-one (a character a provider
  rejects becomes `_`, the whole is cut at 64 bytes), so a spelling it would
  change is refused rather than allowed under a name that could also be another
  tool of the server: a tool name must be letters, digits, `_` and `-`, and fit.
  `[delegation] approvals` must be
  `owner` or `chain`: with it off every call would be denied, so the start is
  refused before anything is written (the dry run says the same). The
  model-facing `discuss` tool takes no `tools` field (it is refused like any
  unknown field): the allowance is the owner's alone.
- **Every helper is an independent child.** With an allowance, the driver seats
  every participant as an independent read-only child of a delegation host the
  command builds at the owner's depth 0 (one root goal in the working folder,
  no allow patterns of its own); the carve, depth and live-process caps, leases
  and machine guard of `delegate` apply, and each turn is reserved at least
  20 000 tokens (the dry run and the advice say so). A driver without that host
  or with an inline participant refuses a contract that allows tools, loudly.
- **The driver writes the owner's answers into the ledger.** While it polls a
  helper it reads the approvals queue for that helper's node and records each
  decision once (`allow`, `deny`, or `expired` for a request that ended
  unanswered), by queue request id, through `DiscussionLog::tool_approval`. Each
  helper is started with the tools the ledger says are granted at that moment
  (`State::tool_grants`), so a later helper, a later round and a resumed
  discussion do not ask again for an approved tool, and a denied or expired one
  is asked again. A stop or a close ends the grants because nothing is started
  after it. On a helper's last poll a failure to read or record its answers is
  retried once and then stops the discussion with an error before the helper is
  settled: the ledger stays resumable and the bound helper is polled again, so
  an approved use is never missing from the ledger. While it runs, a failure is
  one redacted note.

Residual, stated so nobody assumes more: a helper already running when the
owner stops the discussion keeps the grants it started with until it ends (its
own minutes budget bounds it); a denial is not remembered for the discussion,
so each later helper that wants the tool asks the owner again; the grant is for
a tool, not for its arguments (the owner approves "this tool in this
discussion", and the prompt shows the first call); and a tool of a configured
server that does not start or does not list that tool is simply absent from the
helper's registry, which the driver cannot see.

### Decision-table outcome (#1047)

`[discussions] outcome_template` (user config only, like the rest of
`[discussions]`) is `"prose"` (default, unchanged) or `"decision-table"`; any
other value is a load error naming both. With the table, `tole discuss start`,
`resume` and `show <id>` print the host's text followed by a table of the LAST
round's digest, only for a discussion the gate closed with REPORT.

The rendering is local: no provider call, no new ledger event, and old logs
render the same way. Columns are item, value, source and confidence:

- **item** is `decision`, `claim`, `disagreement: <topic>` (one row for every
  position, so a dissent stays visible), `action` or `open question`.
- **source** is the ledger entry the digest line cites (the ledger already
  refuses a digest that cites an unknown entry), the first URL in that
  contribution when there is one, and who said it. A line with no known entry,
  and every open question (the digest gives it none), reads `(no source)`.
- **confidence** is `checked` when the claim-checker cited that entry as
  evidence for a criterion it called met, else `unchecked`. The digest has no
  confidence of its own and none is invented.

A last round that was passed on as written has no digest; the outcome then says
so instead of showing an empty table. Cells are one line, `|` is escaped and a
cell is cut at 300 characters; the whole text goes through the secret redaction.

Before (`prose`):

```
Outcome: report. Rounds: 1. Tokens used: 1200.
```

After (`decision-table`), the same text and then:

```
Decision table (round 1):

| item | value | source | confidence |
|---|---|---|---|
| decision | use postgres | e3, https://example.org/pg (by coder) | checked |
| disagreement: hosting | self-host | e4 (by ops) | unchecked |
| open question | which version? | (no source) | unchecked |
```

Not in this change: mission summaries (a mission has no digest to read) and the
`serve` routes, which keep returning the structured digest.

### Owner notes and continuing a discussion (#1078)

`tole discuss resume <id> --note TEXT` (and `{"note": "..."}` on `POST
/discussions/{id}/resume`) lets the owner say "continue, but consider X". Every
answer below is the conservative one: **chosen, the owner may change it**.

| Question | Answer |
|---|---|
| Which ledger event is it, how long, how is it cleaned? | `owner_note` (`round`, `text`), appended. At most 12,000 characters (`MAX_NOTE_CHARS`, the question's limit), refused when longer and never cut. Same sanitizer as the question (controls and invisible characters, known secret values, fence marks); run until it changes nothing, so a secret that a neutralized fence mark uncovers is masked too; the ledger refuses a text that skipped it. A continuation cleans the notes it carries again, with the secrets and rules of the day. At most 6 notes per discussion, the carried ones included |
| Is it data or steering text? | Data. Participants, scribe and claim-checker get it in an `OWNER NOTES` fence next to the contract, never in a system prompt. Participants also get one fixed host line asking them to answer the notes. The gate stays code and reads no note |
| Which rounds read it? | Every participant and scribe call sent for the first time after it. Such a request built before a note that another process adds is given back unsent, a timed-out one is asked anew instead of retried, and a helper call that a crash left without a helper gets a new reservation. A round in which somebody spoke, or may have been asked, before the note cannot end in a report and does not count towards the stall limit, in its own gate or a later one: one more round follows. The ledger does not say which call a turn came from, so an older call that had a reply counts even when a newer one was made. The claim-checker reads every note there is when its request is built; one that lands between that and the call is not in it, and the call is not given back: somebody spoke before that note, so the verdicts do not count anyway. The round limit and the budget still end it |
| A note in the last round? | Refused once somebody has spoken in it or was answered (a host can die between the answer and the turn), or while a helper started in it is at work, bound to its call or not yet: it could only end in an escalation. The refusal says to let it end and add the note then, which starts a new discussion |
| Reopen a closed discussion or start a new one? | A new one. `closed` stays the last line of a ledger. The first record of the new ledger is `continuation`: the contract, the old id with its outcome and last round (at most 16,000 characters, no entry ids, dissent first), and the notes. One record, so a crash leaves all of it or none |
| Which contract and budget? | The old contract: question, criteria, participants, background files (same digests), helper tools, round limit. The budget is what the ORIGINAL budget has left, so a chain never spends more than the owner first allowed. When that cannot pay one round the note is refused; a round is counted from the requests its turns send: the persona for everybody, the file excerpts only for inline participants |
| How often can a closed one be continued? | Once. The id follows from the old one (`<id>-n2`, then `-n3`; an unrelated discussion with that id is stepped over) and a ledger takes one contract, so two notes at once start one discussion and the other is told its id. A further note goes to the new one |
| Where is it in the goal document? | After the outcome and the checklist, whole. The document is cut at 16,000 characters, so long notes lose their end there, never the outcome; the ledger has all of them |
| Does a note grant anything? | No. No field besides `note` exists on either face. An allowance of helper tools goes along with the contract, its approvals do not: each tool is asked again in the new discussion |
| What does the dry run say? | `--note TEXT --dry-run` prints what the note would start and the least a round reserves with the note in every call. It writes nothing and calls no model. Terminal only |
| Can an agent add one? | No. The model-facing `discuss` tools have no such field |

A discussion that is finishing (the gate decided, the closing text not written)
takes no note: a plain resume closes it first. One that this server drives
answers `409` and records nothing. The note is written before the first call, so
after a crash a plain `resume` goes on with it. A note that says what the newest
one says adds no line, whatever came after it: every later call already reads
it. It also asks for no extra round; word it differently for that.

**Old and new logs.** An old ledger replays unchanged (a test replays one that
0.14.0 wrote, at every line). An older binary refuses a ledger that holds either
new record, naming the line, rather than running it without the note.

Residuals: two processes can drive the same open discussion, as before this
change (the ledger keeps the budget and the order right, calls may be spent
twice); the summary of the earlier discussion is shown to the voices of round 1
only, so later rounds know it through the digest.

### Engines: sequential, parallel, web searches (#902)

The sequential engine is the default and its ledger is byte for byte what it was
(`tests/golden/discuss/sequential.jsonl`, written by the code before this
change), except that a call which was never sent settles with `unsent: true`
(#1078). Both engines run the same function over one turn or over all of a
round's turns (`discuss::voices`), so budget, retry, web and sanitizer are not
two implementations. Answers to the open questions are the conservative ones:
**chosen, the owner may change them**.

| Question | Answer |
|---|---|
| What does a participant read? | The same with both engines: the contract, the notes, the digest of the previous round, its own last turn. Never a turn of the round in progress; that was already so for the sequential engine |
| One mode, or mixed per round? | One per discussion: `tole discuss start --parallel` or `TOLE_DISCUSSION_PARALLEL=1`, `"parallel": true` over serve. Recorded in the contract, so a resume and a continuation keep it. The model-facing `discuss` tool has no field for it |
| How many calls at once? | At most 4, started 250 ms apart; the round goes on when all are back |
| Budget? | The calls of a round are reserved together, in one step under the ledger's lock, before the first one starts. When the sum does not fit, none starts and the budget escalation is recorded |
| Order in the ledger? | Reservations, settlements and contributions in contract order. When the calls in flight are back, every turn that is done and has no unfinished one before it is written. A participant whose call failed is written when its turn succeeds, so after the others |
| A failure or a crash in the middle? | Every call that came back is settled and every turn that succeeded is written, also when a later call of the round (a retry, or one after a search) does not fit the budget: the escalation is recorded after them. A resume asks only for the missing ones. After a crash the calls in flight stay counted at their estimate and are asked again. Two windows remain, and a resume asks and pays again for what they lose. The calls that were reserved together are settled only when all of them are back, so a host that dies during the last ones loses the answers it has already received (up to 15 of 16 participants, asked 4 at a time); the budget still holds, because their reservations stay counted. And a turn that is done but comes after one that still searches or retries is not written yet, so a crash, a stop or a ledger error in that time loses it |
| An owner note while calls are in flight? | The turns that ended stay; the others are asked anew with the note and what they already found on the web, and one more round follows when somebody had answered or searched before it |
| The owner's stop while calls are in flight? | No further call or web search starts. The ones in flight are settled at what they cost, their answers are not taken, the turns already written stay, and the discussion closes |
| With helper tools (`--tool`)? | Refused. A helper is a child process with its own limits and an approval queue, and runs one at a time |
| Which web tool? | `web_search` only. No page fetch: a page is a bigger injection surface and the snippet answers "is there a source" |
| Which backend? | The one the owner configured for tole's own `web_search` (`TOLE_WEB_SEARCH_URL`, or `NGINJEN_BASE_URL` and `NGINJEN_API_KEY`). The built-in keyless search is not used, because it asks public engines nobody configured; without a backend the start is refused. No new dependency and no new host |
| How is it turned on, and how much? | `--allow-web` or `TOLE_DISCUSSION_WEB=1`; `--web-budget-per-participant N`, 1 to 20, default 10, for the whole discussion. Terminal only: serve and the model-facing tool take no field for it |
| What is recorded? | `reserve` with `what: web-<participant>` and 0 tokens before the search, `settle` after. A failed search, or one a crash cut off, counts |
| Used up? | A soft end: the participant is told that the search was refused and answers without it. When it asks for a tool once more, its turn says so, with the pages it was shown listed as usual. No error, no escalation |
| What does it cost? | A call that offers the tool is reserved with the size of the tool's definition, the results with the next call. The plan of a start and of `resume --note` say how many searches there are, or are left |
| What do the results become? | Whole results up to 4,000 characters, sanitized and fenced as data, for that participant in that turn. The host ends the turn with a line `[web-source: URL]` for each page shown (at most 10, http and https only); a source line the model wrote itself is defused |

The sanitizer is a list of stages (`discussion::Stage`: control and invisible
characters, secrets, fence marks, cap), each tested alone, and one function runs
them for the question, the notes, both engines and the web results. **No dedupe
stage** (the issue names one): it would change what the sequential engine
writes, and two participants who say the same thing are a signal the digest
needs.

A tole from before this change ignores the two contract fields: it continues
such a discussion one voice at a time and without web.

Residuals: a query is written by a model that has read the question, the
criteria, the background files, its persona, the owner's notes, the summary of
the discussion this one continues, the digest of the previous round (or its
contributions as written), its own last turn and the results of its earlier
searches, so text of any of them can reach the search backend (only known
secrets are redacted); search results can try to steer a participant, whose turn
then passes the gate like any other; the limits (4 calls, 250 ms) are not tuned
against a real provider's rate limit.

### Template packs (#1394)

A pack is one TOML file that bundles a profile, skills (text) and agent cron
jobs, so a routine such as "a daily digest" is one command instead of a profile
file, a config table, a skill and a `cron create` by hand. `tole pack apply FILE`
(or `--example NAME`) prints the plan, asks, and creates what is missing;
`tole pack list` shows the built-in examples and how much of each is applied.

```toml
pack = 1
key = "daily-digest"             # [a-z0-9-], at most 24: the stable key
title = "Example: daily notes digest (read-only)"
[profile]
name = "daily-digest"            # default: key; the usual profile name rules
persona = "..."                  # text, written to <data dir>/profiles/<name>.md
memory_room = "profile-daily-digest"   # optional
model_tier = "light"             # a hint that is printed; no model is written
[[skill]]                        # optional, text only
name = "digest-format"
body = "---\nname: digest-format\ndescription: ...\n---\n..."
[[job]]
key = "digest"                   # [a-z0-9_]; the id is pk-<pack key>-<job key>
schedule = "0 8 * * 1-5"
timezone = "UTC"
prompt = "..."
skills = ["digest-format"]       # by NAME, declared by this pack
max_steps = 8
max_minutes = 5
max_tokens = 60000
deliver = ["session"]            # only log or session
```

Decisions:

- **Closed schema.** Unknown keys are errors. There is no `allow`, `grants`,
  skill path, `workdir`, `script`, `created_by`, `enabled_by`, `paused`, model
  name, hook or `watch`. The workdir is `--workdir` (default the current
  directory) and must satisfy the rules `cron create` enforces.
- **Honest "paused".** A profile has no paused state (it is dormant by
  construction, see Profiles). What a pack does instead: every job is saved
  paused (`created_by = cli` is stamped by `cron::create`; enabling is the
  separate `tole cron resume ID`, which serve and the desktop can already do),
  skills are written unapproved and are never in the profile's `skills` list, and
  no `allow` is set anywhere, so a run can only read. A run of a job that names an
  unapproved skill is `blocked` (`skill_not_approved`) with the approve command
  in its detail.
- **Hidden text and memory.** Text is refused when it holds a control or hidden character (zero-width, bidi, tag block, joiners, private use); a `memory_room` must be exactly the profile's own default room (`profile-<name>`).
- **Idempotent by existence.** A profile is applied when `[profiles.<name>]` is in
  the user config and its `system_prompt_file` is the pack's persona path; a job
  when `pk-<key>-<job>` is a live job named `pack:<key>/<job>`. An existing
  object is never modified (the plan says "differs, left as is"), a removed job
  is created again, and a name taken by something else is refused. An existing profile is adopted only when it is exactly the pack's shape (no `allow`, `grants`, `skills` or `models`), and a job is the pack's only when the CLI saved it. Enabling a job is `tole cron resume` or the serve resume route (a `created_by = cli` job), so the pause is not the safety: the missing `allow` and the skill approval are.
- **Not transactional.** Persona file, skill files, config table, jobs; every
  object is checked before it is created, and a size or parse problem of the
  config is found before the first write, so a re-run completes a partial apply.
- **Examples are read-only.** `daily-digest` reads `NOTES.md` and `TODO.md` of the
  workdir; `release-checklist` compares `RELEASING.md` with the changelog. With no
  `allow` an unattended run cannot run `git` or `gh` (they are Write tools), so
  they are about what a read-only run can do. The runbooks of the issue
  (`release-train`, `discuss-research`, `daily-watch`) do not exist in the
  repository and are not shipped.
- **Not yet:** hooks and webhook routes, the cron `watch` field, directory packs,
  updating an existing object in place, `tole pack enable`, a marketplace or
  catalog, model names (a valid `[profiles.X.models]` needs explicit names and a
  `default` tier), credential wiring.

## 12. Non-goals

Chat channels; a public skill marketplace; hosted cloud; heartbeat/"proactive"
mode; wake word / voice; computer-use; multi-tenant org model.

## 13. Delegation approvals, as built (#714)

A delegated child (a `tole mission` the `delegate` tool started) used to be
denied at once at a Write its allow list does not cover, with the result going
nowhere the owner sees. Built in six parts, all behind `[delegation] approvals
= "off" | "owner" | "chain"` (user config only; **default `off`**, which is
today's behavior exactly):

1. `tole_core::delegation_approvals`: the append-only `approvals.jsonl` next to
   the delegation log (records `request`, `escalate`, `decide`, `consume`,
   `expire`) and its fold, which re-validates every record against the
   delegation tree (first valid decision wins, a decision and a consume bind
   to a SHA-256 fingerprint, consume is one-shot and written before the call
   runs, no answer is a denial).
2. The request builder (display capped at 2 KiB, stored input at 16 KiB, one
   open request per node and 32 per goal) and the child's `DelegatedApprover`:
   it parks in `decide` (in process, no exit and resume), polling the log, for
   at most `approval_secs` (default 900, cap 3600) and never past the node's
   deadline; `interactive()` is false, so Destructive tools are not registered.
3. `tole delegation approvals list|show|allow|deny` for the owner, and an
   approvals section in `tole audit`.
4. `/approvals` in `tole serve` lists and decides the same requests
   (`dap-*` ids), next to serve's own in-memory queue, which is unchanged.
5. Agent levels (`chain` mode): `delegate_pending` and `delegate_decide`, only
   where `delegate` exists and only for a level whose own allow list holds a
   `delegate_decide` grant; a level decides only what its own allow list would
   allow, only while it is the request's current level, and never an
   always-owner request; `escalate` moves it one level up.
6. `tole doctor` shows the mode, the user guide
   ([approving-delegated-work.md](approving-delegated-work.md)), the threat
   model rows and an end-to-end test against the real binary.

Not built, left for later: the `awaiting_approval` count in `delegate_poll`, a
`fact/approval_<id>` register on the child's own session, an SSE event frame
for serve, rotation of the approvals log, and exit-and-resume for waits longer
than an hour.
