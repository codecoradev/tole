# tole — Epics & Roadmap (v1.1, chat-first replan)

> Ground truth: Phase 1a/1b/2 complete (E1–E8, E10–E12, E4.5, gh read ops,
> TOLE_* env). Replan 2026-08-27: chat-first direction per PRD v1.1 §0
> Identity.
> Status sync 2026-09-18 (v0.3.0): Track A (A1–A2) and Track B (B1–B4)
> **complete**; MCP client shipped ahead of schedule (#74).
> Status sync 2026-10-05 (v0.5.0 on crates.io): Tracks C and D
> **complete** (E9 closed 2026-09-28; D1–D3 all shipped — D1 in v0.4.0,
> D2 2026-09-18, D3 2026-09-28). Post-D3 work is shipped too (see the
> Post-D3 section). 298/298 workspace tests, CI green. Code is
> authoritative over this doc.
> Status sync 2026-10-06 (pre-0.6.0): the 0.6.0 train (#168–#185) is
> fully merged to develop — see the Post-D3 section.
> Status sync 2026-11-20 (0.12.0 release prep): 0.12.0 is the release
> cut from develop on 2026-11-20 (see "0.12.0"); 0.11.0 was released on
> 2026-11-14 (#808 sync of 2026-11-15). Every open item
> points at an open issue; an idea without an issue is not planned (file
> the issue first). Shipped detail lives in `CHANGELOG.md`; the code is
> authoritative over this page.

## Identity recap (PRD v1.1)

**tole = a durable conversational harness** — a personal-assistant chatbot
that can call tools, with persistent resumable sessions. Light coding via
tools (files + git + gh). Optional first-class integrations: uteke (memory,
documents), cora-code (code intel). Dynamic tools via a generic
approval-gated `run_command` — no config DSL.

## Completed (historical, do not re-plan)

E1 storage · E2 state machine · E3 mock provider · E4 cora search + real
provider · E4.5 native tool calling · E5 crash-resume · E6 approval gates ·
E7 tool suite · E8 MVP gate (real issue fixed, retro in `docs/e8-retro.md`)
· E10 loop guard · E11 secret redaction · E12 file CRUD (hash-anchored
edit) · gh read ops · TOLE_* env canonical.

---

## Track A — Coding-lite completion (small, closes old promises) — ✅ DONE

### A1 — Scoped pre-authorization — ✅ DONE (v0.3.0)
- **What:** `--allow <risk>:<tool>` (repeatable), e.g. `--allow write:edit_file`.
  Pre-authorizes specific Write tools for headless/CI runs.
- **Hard rule:** Destructive is **never** allowlistable — structural
  enforcement stays (registry + AllowlistApprover deny on sight).
- **Acceptance:** headless run completes with edit_file pre-authorized
  while other Write tools still deny; Destructive attempt with allow flags
  still denied. Unit tests for the flag parser + approver wiring.
- **Est:** S

### A2 — Git tool (light) — ✅ DONE (v0.3.0, `git.rs` registered in the CLI host)
- **What:** `git` builtin: `status`, `diff`, `add`, `commit` ops, argv
  whitelist discipline identical to gh.rs (validated per-op args, no
  free-form flags). Push stays manual.
- **Why:** closes the last maintainer intervention in the coding-lite loop
  (branch/commit). Also the natural companion for the markdown→uteke
  document workflow (write_file → git commit → uteke_document).
- **Acceptance:** agent commits a change end-to-end in a sandbox repo;
  injection attempts (`--upload-pack`, leading-dash messages) rejected;
  fake-git e2e test (same pattern as fake-gh).
- **Est:** M

---

## Track B — Chat-first (the product direction) — ✅ DONE

### B1 — Chat mode (`tole chat`) — keystone — ✅ DONE (v0.3.0)
- **What:** multi-turn REPL: prompt → agentic turn (durable, exactly like
  `run`) → answer → next prompt. `--resume <id>` / `--last` to continue.
  Explicit resume (no implicit auto-continue) — deliberate state
  transitions. Clean EOF/`/exit`, Ctrl-C safe (resume-able mid-turn).
- **Acceptance:** multi-turn conversation in one session; SIGKILL mid-chat
  → `tole chat --resume <id>` continues with full context; `/exit` leaves a
  cleanly closed session.
- **Est:** M

### B2 — System prompt & agent identity — ✅ DONE (v0.3.0)
- **What:** resolution `--system` flag > `TOLE_SYSTEM_PROMPT` env >
  default. Persisted in the session header (once, not per-turn — token
  efficient, replay-accurate). Analysis note: persona must stay stable
  across resume; sessions recorded pre-B2 (no system prompt) must remain
  replayable (backward-compat test).
- **Acceptance:** persona consistent across turns and resume; old session
  replay still green.
- **Est:** S–M

### B3 — Session UX — ✅ DONE (v0.3.0, as `tole sessions` + `tole status <id>`)
- **What:** `tole sessions list` (id, age, turn count, last-message
  preview, usage) and `tole sessions show <id>` (timeline view). Branching
  shipped later as forks (#210).
- **Acceptance:** list + inspect without opening JSONL by hand.
- **Est:** S

### B4 — Dynamic tools: generic `run_command` + startup probing + uteke first-class — ✅ DONE (v0.3.0)
- **What:**
  1. **`run_command` builtin**: input `{ "command": "..." }` → shlex-parsed
     to argv (no shell), cwd-jail, subprocess timeout + output cap. Risk
     ceiling = Write (Destructive unreachable). Approval prompt shows the
     exact argv; headless via A1 pre-auth.
  2. **Startup probing**: builtins whose binary is missing (gh/uteke/cora)
     are skipped with one warning line — no phantom tools burning turns.
  3. **uteke first-class**: `uteke_document` (save markdown into a room),
     plus existing recall. Renames `uteke_search` → `uteke_recall`
     (name/behavior consistency).
- **Why:** no TOML DSL (rejected — poor UX); any host CLI becomes usable
  with zero recompilation; uteke is the primary assistant integration.
- **Acceptance:** agent uses run_command to invoke a non-builtin binary
  (e.g. `figlet`) approval-gated; missing-binary builtin skipped with
  warning; uteke_document saves a markdown doc into a room (validated
  against the uteke CLI); rename with spec + tests updated.
- **Est:** M–L

---

## Track C — ✅ DONE (E9, closed 2026-09-28)

E9 hardening/OSS-prep (issue #9) complete: cross-build CI (#82),
timeout/truncation fuzz-lite + panic-free corpus (perf PR), perf
thresholds + docs/perf.md, LICENSE/README/SECURITY public-ready (#79,
#91). MCP client shipped early (#74). Session branching stays deferred.

---

## Track D — Integration surfaces (approved 2026-09-18)

tole-core gains three hosts beyond the CLI, in build order (each reuses the
previous layer):

### D1 — `tole mcp`: MCP server over stdio (issue #94) — ✅ DONE (v0.4.0)
Expose the registry's hardened tools via rmcp's server side. ReadOnly tools
always callable; Write needs `--allow`; Destructive structurally absent.
Est: S–M.

### D2 — `tole acp`: Agent Client Protocol host (issue #95) — ✅ DONE (2026-09-18)
Editor integration (Zed et al.): ACP sessions ↔ JSONL sessions, ACP
permission requests ↔ the approval gate, streaming turn events. Est: M.

### D3 — `tole-serve`: server mode (issues #96, #137) — ✅ DONE (2026-09-28)
Long-running daemon (uteke-serve pattern): thin REST (v1, #96) +
**multi-session MCP over Streamable HTTP** (`--transport mcp`, #137) —
one authenticated connection, N durable sessions, per-session jail
routing via `session_id`. Est: M–L.

---

## Post-D3 — shipped on develop (synced 2026-11-15)

Everything below is merged; CHANGELOG entries carry the detail.

- **v0.4.0:** harness memory loop (`--memory uteke` / `TOLE_MEMORY`),
  cora MCP auto-preset (`--no-auto-mcp` opt-out), write_file wire-schema
  fix, 2026-09-18 CodeCora scan triage fixes, serve hardening Wave 2
  (#136: connection cap, auth rate-limit, IO timeouts).
- **v0.5.0 (2026-10-02):** `verify_package` (#144, the slopsquatting
  defense), turn-end stop gates `--on-turnend` (#145), memory-loop
  decision typing (#143), multi-session MCP-over-HTTP (#137/#138),
  ACP scan minors (#156).
- **Post-0.5.0:** `--trust` presets (#160), SKILL.md support
  (`--skill` + discovery + `load_skill`, #161/#162).
- **2026-10-05 sweep fixes (#163/#164):** loud refusals for
  client-session-only flags on the server faces; `--sessions-dir`
  honored by serve/acp; `--workspace` honored by `serve --transport
  mcp`; `--on-turnend` wired into serve/acp; the #138 ambiguity
  refusal implemented; skills discovery defaults to cwd.
- **2026-10-05 activation fix (#165/#166):** `TOLE_TRUST` env actually
  read (was documented but unimplemented).
- **0.6.0 train (merged to develop 2026-10-05/06):**
  `mcp-http` becomes a default `tole-cli` feature (#168 — every
  documented face works on a plain install); the `gitea` tool (#169);
  the v0.5.0 Tier-2 baseline + HOME-scrubbing eval archiver (#170);
  `systemone_decide` typed decisions (#172/#173); depth-1 child
  agents `agent_start`/`agent_poll` (#171/#174); the no-mcp build
  gate fix (#175/#180); ACP native model picker + per-session
  approval controls (#176/#177/#179); ACP `session/cancel` (#178/#184);
  project-sync board-sync fixes (#181/#182, #183); REST
  `POST /sessions/{id}/cancel` + the `tole_session_cancel` MCP tool
  (#178/#185) — cooperative cancellation now exists on all three
  server faces (ACP, REST, MCP), spec-conformant (the receiver may
  ignore un-cancellable work; single-tool calls are not interrupted).
- **0.7.0 Mission MVP (merged to develop 2026-10-06; identity
  extended owner-approved — chat-first personal assistant WITH a
  mission mode for autonomous work):** durable task-list tools
  `todo_write`/`todo_read` (#198/#205); `tole mission` budgeted
  turn-chaining with `--max-steps/--max-minutes/--max-tokens/--verify`
  and durable mission summaries (#199/#206); a goal that is optional
  with `--resume`, `--goal-file` and the unattended recipe in
  `tole mission --help` (#1334/#1337, from #1223); budget tiers + cost
  report (#201/#207); ACP intra-turn visibility + true text streaming
  (#196/#203/#204); ACP model picker auto-advertised from the
  provider `/models` endpoint (#195/#197); remote approvals via the
  serve face — queue, decisions, expiry, CLI consumer (#200/#214);
  run ergonomics `--prompt-file/--name/--timeout` (#216/#219);
  read-only `web_fetch`/`web_search` SSRF-guarded (#215/#221,
  three CodeCora review rounds); startup update notification +
  `tole upgrade` (#220/#222, fleet-parity with uteke/cora); the
  mobile-control guide (#202/#218) defines the 0.9.0 surface.
- **0.7.1 Hardening patch (released 2026-10-08):**
  pre-tag rescan MAJORs #226–#235 and rescan-2 #276–#287 fixed (env
  scrubbing, MCP approval-prompt sanitizing, redirect/NUL/argv hardening,
  mailbox consume-once, perf-gate and tmpdir test fixes); follow-ups
  #293 (no hardcoded `gh` repo), #294 (plan mode in the MCP server
  registry), #295 (one session-id rule), #299 (ACP session cap), #300
  (`agent_poll` is Write); one crate-internal tool-call authorization
  gate used by `drive`, `resume_turn` and the MCP server path (#303,
  PRs #304/#309/#312). Behavior changes: `AllowlistApprover::new(_, Deny|Ask)`
  ignores patterns (#283), `agent_poll` is Write (#300), embedder
  registries with pre-hooks are enforced on the MCP path (#303).
- **0.7.2 Maintenance patch (released 2026-10-08):**
  scan backlog closed — systemone error bodies surfaced (#328), `write_file`
  and `git status/diff` limitations documented accurately (#329), the bare
  `--no-default-features` tole-cli profile compiles and is CI-checked (#330);
  Dependabot PRs no longer blocked by naming/description/CLA checks (#322 plus
  a ruleset context change); dependency bumps (rmcp 3.5.0, tokio 1.53.2,
  libc 0.2.190, uuid 1.27.0). No behavior changes.
- **0.8.0 Project config `.tole/config.toml` (#208) (released 2026-10-09):** merged to develop 2026-10-09 (parts #342/#343/#345/#346). Strict TOML schema,
  content-bound trust store outside the repo, fail-closed gate on the protocol
  faces, `tole config check|trust|untrust`, precedence flag > env > config >
  default for every key (lists replaced wholesale, booleans only turned on by
  flags), and refusal of config-sourced hooks/skills/MCP servers on the faces
  that refuse the flags.
- **0.8.1 Token-efficiency patch (#211) (released 2026-10-09):** usage and per-step request-size report in
  `tole status`/serve status (#356), `read_file` 20,000-char cap with `offset`/`limit` continuation (#357),
  wire-size reference missions with a CI bound (#358), two scan-found fixes (#360); scan backlog in #361.
  Deferred: lazy tool registration, history trimming, non-cached budget accounting.
- **0.8.2 Hardening patch (never tagged; shipped in 0.9.0):** `tole serve` HTTP framing,
  slow-client limits and a constant-time token check (#361/#364), cancel during replay
  approval settles `cancelled` (#365), scan follow-ups (#366/#369), rustls advisories
  (#376), MCP transport parity with REST — failed-auth limiter, body ceiling, resilient
  accept (#400).
- **0.9.0 (2026-10-28)** — everything below, plus the 0.8.2 patch above.
  Feature set (each issue stays open until its live E2E against a real provider has run):
  - `tole doctor` — offline/catalog/full tiers and a coverage ledger (#378: #388/#390/#392,
    follow-ups #401).
  - Per-user-turn token stats in `tole status` and the status JSON (#379: #389).
  - Soft interrupts — steer a running turn at its safe point, serve/MCP entry points
    (#377: #391/#393).
  - Memory injection hygiene — bounded, deduped, all-or-nothing recall (#384: #387).
  - Sibling change notices between child agents (#380: #394/#395, #401).
  - Typed child-agent handoff, roles and the verify gate (#383: #396/#397/#398;
    design in `docs/child-agents-handoff.md`).
  - Architecture audit refactors (#418, #420, #428, #441, #443), uteke/cora alignment
    (#422), provider failover chain (#209), `TOLE_SKILL` (#434), quiet startup (#435).
  - User config layer `$CODECORA_HOME/tole/config.toml` below the project config (#433);
    `web_search` method, auth headers and field mapping (#436); `--trust workspace`
    (#437); command-level allow/deny patterns for `run_command` (#438); global session
    index and `sessions --all`, `resume` names the owning project's command (#439);
    context compaction for `chat`, `resume` and `mission` (#440), its overflow recovery
    and the `doctor` missing-window warning (#481); session forks, `tole branch` and
    `sessions --tree` (#210); image input via `--image` (#212); Claude Code transcript
    import, `tole import-claude` (#381, import only).
- **0.10.0 (released 2026-11-04; 0.10.1 the same day):** `tole-tui`, a pi-style terminal UI — bare `tole` opens it; model,
  reasoning effort, context size and tokens in the footer (epic #464, issues #457–#463). Shipped: skeleton (#459) and the MVP (#460: streaming transcript, editor, footer, inline approvals, Esc cancel), the model picker, thinking level and slash-command menu (#461), and steering, the follow-up queue, collapsible output, `@file` and markdown/diff styling (#462), and #463's `/export` `/copy`, `/fork` `/tree` and the color themes (`default` / `light` / `mono`, `NO_COLOR`, user-config color overrides). The keybinding config (`[tui.keys]`, user config only) is the last #463 part, so #463 is done.
- **0.11.0 (released 2026-11-14):** the security and automation release; every BREAKING entry has a migration step (`docs/migrating-0.11.md`).
  - Secrets: `SecretSet` redaction at every sink, widened to more encodings (#595, #681, #682), live tool events redacted (#677), the redacted session log (#596), the shared secret-shape detector (#597), scoped release with no secrets for `run_command`, `job_start` and cron scripts by default (#598), more files count as sensitive (#683), non-dumpable processes (#675) and owner-only records refused under a session (#684).
  - Plugins: the plugin lock and rug-pull guard for MCP servers, bound to source, binary and secrets, with refused servers never started (#599, #679, #680), and `tole plugin list|diff|approve|revoke`.
  - Automation (epic #577): `tole cron` with time zones, parked and agent-created jobs, signed webhooks with `tole hook`, and outbound signed webhooks (#911, `[webhook_out]`, `tole webhook test`).
  - Collaboration (epics #583, #589): profiles, delegation with budget carve and `tole audit`, the advisor, model routing, skills (approved-hash loading, `skill_propose`, the curator) and multi-round discussion with `tole discuss` and the `discuss` tools. `agent_start` and `agent_poll` are deprecated aliases of `delegate` and `delegate_poll`.
  - Also: built-in `web_search` and `web_fetch` with the nginjen backend (#625), the Streamable HTTP MCP client (#530), the review gate before `git commit` (#534), `tole setup cora` (#535), the serve face for graphical clients (#524, #558), images on every turn (#559, #560) and the TUI polish of #463.
- **0.12.0 (released 2026-11-20; everything since 0.11.0):**
  - Epic #941 (one assembly for every face; closed 2026-12-02 with every step done): steps 1 to 6 done (#942 to #948): server sessions get the default prompt, approved skills and routing (#945) and the owner's MCP client servers behind the plugin lock (#946), and the face-parity table and test are in (`docs/faces.md`); #994 done (owner decision of 2026-11-29): server sessions get `delegate` and `discuss` through the shared assembly, so no parity row points at a closed issue.
  - Gateway (epic #910): the `turn_finished` outbound webhook event (#962, opt-in) joins the signed delivery of #911; the first decision of an approval is the only one that acts (BREAKING, `POST /approvals/{id}/decision`).
  - BREAKING: `verify` and `turnend` are sandboxed by default (#748), and the uteke home moves under `CODECORA_HOME`; each has an opt-out in `CHANGELOG.md` under `0.12.0`.
  - Plugins, #600 slice 1 (parts 1 to 6, merged): `plugin list` and `diff` show source, tier, secrets and sandbox state and start nothing the lock would refuse; `revoke` is owner-only and a hand-edited lock cannot revive a revoke; the description scanner; the one-shot probe for unapproved servers; `tole plugin add` with trust tiers (`first-party`, `third-party-verified`, `third-party-unverified`); `tole doctor` warnings for unpinned launchers, unsandboxed third-party servers and broad grants.
  - Plugins, #600 slice 2 (#811): bundle manifests (`tole-plugin.toml`, `tole plugin add --bundle`) and per-plugin secret grants approved one by one, withdrawn one by one (`tole plugin revoke --secret`), pinned to the manifest hash and recorded in the ledger.
  - Sandbox (#601, #748): opt-in bubblewrap sandbox for third-party stdio MCP servers (`[sandbox]`), and for `run_command` and `job_start` (`[sandbox.consumers]`, #748 parts 1 and 2: the built-in `command` profile and rlimits; the mission `--verify` command and the `on_turnend` stop gates as `verify` and `turnend`), with named profiles and per-server bindings (#810: `[sandbox.profiles]`, `[sandbox.servers]`, `tole sandbox list|show|set`, user layer only). Linux only; `tole doctor` says so elsewhere. A CI job runs the real-bubblewrap tests on every pull request (#751). Design: `docs/sandbox-design.md`.
  - Delegation approvals (#714, closed, six parts): the durable `approvals.jsonl` queue, a delegated child that parks at an approval and is denied on timeout, `tole delegation approvals`, `/approvals` decisions on `tole serve`, `delegate_pending` and `delegate_decide` for agent levels, and the guide `docs/approving-delegated-work.md`. Off by default (`[delegation] approvals = "off"`; `owner` and `chain` opt in).
  - Discussion: configurable provider timeout (#786), one retry after a timeout (#756), a timed-out call is charged its reserved estimate (#804).
  - Module restructuring (#752, closed, parts 0 to 20): see "Layering and published crates" below.
  - Tests and CI: `TestDir` and `CARGO_TARGET_TMPDIR` stop the suites leaking temp directories (#781, parts 1 to 9 merged, the issue closed 2026-11), tests wait for conditions with the shared `wait_until` helper instead of fixed sleeps (#812, closed 2026-11 with the shared wait helper in the suites that still flaked), the `verify_package` mock server binds port 0 (#801), CI builds and tests develop after every merge (#762) and compiles Windows and macOS on every pull request (#729).
- **UI epic #523 (started 2026-11-10):** core seams first, then clients. #524 (serve face for graphical clients) ships in three PRs: the paginated transcript read `GET /sessions/{id}/entries` (done), `POST /sessions {"resume": "<id>"}` (done), and the SSE event stream `GET /sessions/{id}/events` with its own stream cap of 8 (done; #524 is complete). Then #525 (one session-host module, done as a module inside `tole-cli` rather than a new crate until a second consumer exists, sync API; part 1 moves tool registration out of `session_host.rs` (done), part 2 consolidates `TuiSession` with the server host as shared primitives, not a literal merge: session create + index registration (done), one turn runner (done), the register settings (done)), #526 (`tole-tui` split: UI-neutral input seam done, `TuiHost` collapsed to `footer`/`run_turn`/`apply` done, approval-as-state done; rendering split into a `render` module done), #527 GPUI desktop, #528 Flutter client, #529 web client. Images (#559, done): any chat/TUI-host turn can carry images (`/image` in `chat`, pending images on `TuiSession`), ACP accepts `image` content blocks and advertises `promptCapabilities.image`; no model-callable image tool by decision. Image input for graphical clients on the serve face (#558: upload, `images` on a prompt, recorded-image read, quotas) is done. The TUI's own paste and `/image` (#560, done): bracketed paste inserts a block as one edit, `/image` and a pasted image path/data URL attach to the next message; no OS clipboard images by decision. #463 (later TUI polish, in four parts; done): part 1 `/export [path]` (HTML/JSONL) and `/copy` (OSC 52, no native clipboard) is done; part 2 `/fork` and `/tree` (a UI over the #210 session forks; in-file branching stays open) is done; part 3 themes (`default` / `light` / `mono`, `NO_COLOR`, color overrides) is done; part 4 the keybinding config (`[tui.keys]` in the user config: ten rebindable convenience actions, the approval keys, Esc, Ctrl+C, Enter and typing are not rebindable, an invalid keymap falls back to the default with one note) is done. #463 is complete (#567 fork/tree, #568 export/copy, #569 themes, keybindings). Status 2026-11-15: #524, #525 and #526 are closed. The epic #523 stays open for #527 (GPUI desktop), #528 (Flutter), #529 (web, low priority, framework undecided), #561 (the shared UI/UX plan) and the serve items a graphical client needs: #572 (list past sessions), #573 (model, effort and context in the status), #574 (list and set models) and #575 (rename and compact). Local transport for the desktop (#1043, 2026-11-20): `tole serve --socket <path>` (Unix socket in a `0700` directory, macOS and Linux; the Windows named pipe is a follow-up), `--token-fd`, and `protocol`/`version` in `GET /health` are in; attaching to a running serve from a second client is the client side. Graceful shutdown (#1014): `tole serve` (REST and MCP) handles SIGTERM and SIGINT, detaches running turns, stops the cron ticker and webhook senders, releases the socket and its lock and exits 0 within `--shutdown-grace` (default 20 s); the drain under SIGTERM is exercised by the compose upgrade rehearsal of 2026-11-28 (a compose stop sends SIGTERM; the nightly smoke stops with a SIGKILL, which does not drain). The desktop was un-parked on 2026-11-20 (issues #1028 to #1044, milestone 0.10.0); mobile and web stay parked behind it, see "Parked and owner decisions". Of that plan, #1041 (the plain-language action summary in the shared approval row, needed by #1032 and #528) is built: `tole_core::action_summary`, in `GET /approvals`, the `approval_required` stop and the TUI prompt, see [docs/mobile-control.md](mobile-control.md) (Approval summary); the plain-terminal stdio prompt (`does:` line) and the ACP title show it too; the delegated-children queue and the webhook events still wait, see [docs/faces.md](faces.md).
- **Open backlog:** nothing from the 0.10 era is left: #210 (forks), #213 (MCP prompts and resources), #217 (detach) and #381 (Claude Code import) are closed. Ideas that never got an issue (in-file session branching, attaching to a *running* Claude Code process, the multi-client daemon of `docs/daemon-design.md`, #382 closed as a note) are not planned; each needs an issue with a user story first. The open work is in Track E and in "Parked and owner decisions".

## Track E — Agentic automation (approved 2026-11-11)

Owner discussion 2026-11-11 (competitor audit of OpenClaw, Hermes, Grok
Bot and Nakama; BMAD for collaboration). Design notes:
`docs/automation-design.md`, `docs/profiles-collaboration-secrets.md`,
`docs/skills-registry-design.md`, `docs/secrets-integrations-design.md`,
`docs/third-party-plugins-design.md`. 1 issue = 1 branch = 1 PR.

- **E1 — Automation, epic #577 (closed; #578 to #582 all done):** ledger core (#578), `tole cron` (#579),
  time zones (#580), unattended approvals (#581), webhooks on `tole serve`
  (#582). The scheduler lives inside tole. Status: the ledger core is in
  `tole-core` (`cron`, `ledger`: cron/`@every` parser, append-only
  claim/fold/recovery, catch-up with `missed` records, crash-injection and
  property tests; per-job time zones since #580). #579 is done: the file adapter and
  `tole cron create|list|pause|resume|remove|runs|tick` with script mode
  landed, then agent mode (session per run, model pin, step/minute
  budgets), the `tole serve --cron` ticker and approvals parking, then
  delivery targets (`log`, `session`, `file:`, trust-gated `command:`,
  `GET /cron/runs`), `run`/`cancel`/`edit`/`status`, the token budget and
  `cron.daily_token_cap`, and the `doctor` ticker check; the closing PR adds
  `--skill` and `--profile` on `create`/`edit` and `cron.max_concurrent`.
  #581: part 1 (an `/approvals` allow resumes the parked run, #638) is
  done; part 2 adds agent-created jobs. An agent creates a job only
  through the `cron_create` tool: the job is saved paused with
  `created_by` and `creator_allow`, within the creator's allow list.
  `tole cron resume` is the human enable. A job not saved through the CLI
  runs only enabled, within its creator's grant and never as a script, and
  an agent run whose workdir holds the cron dir is blocked.
  #580 is done in two parts: the `tz` zone layer (#641), then per-job time
  zones. `tole cron create|edit --timezone`, `cron.timezone`, and
  `cron.tz_source` (`system` zoneinfo at run time, or `offset-only`). DST
  gaps and overlaps fire once, `list` shows local time and UTC, and jobs
  without a zone are unchanged. The `bundled` source is not built.
  #582 is done in three parts: the signature and replay gate for
  `POST /hooks/<route>` on `tole serve` (v2 signatures since #678), filters
  and templates that run before any model call, then a delivery that fires
  its route's cron job, and `tole hook add|list|remove|test`.
- **E2 — Profiles, delegation, discussion, routing, epic #583:**
  - profiles (#584; config, `--profile`, tiers, room and persona done in
    the PR for #584; `tole cron create --profile` in the #579 closing PR);
  - delegation with budget carve, depth 2 (max 3), write lease and a
    mandatory report (#585; the `tole_core::delegation` tree with all the
    caps is in, the `[delegation]` limits, the delegated-child launch
    contract and the `delegate` tool with profiles, carved mission budgets,
    leases, grants and measured usage, and the completion report
    (`delegate_report`), and `tole audit`; done);
  - model routing with RuleRouter plus LayaRouter, on/off by the
    `SYSTEMONE_*` env (#586; the `Router` seam and the RuleRouter
    baseline, `[router]` in the user config, `tole route` and the doctor
    lines are in, and new runs, missions, delegated children and cron runs
    are routed once when `[router] enabled = true`. LayaRouter waits for
    the eval gate);
  - advisor (#587; the core seam, `advisor_max_uses`, the doctor line and
    `consult_advisor` in missions, delegated children and cron runs are in;
    done);
  - multi-round discussion with a sanitizer (#588; part 1a is the pure core
    in `tole-core`: contract, sanitizer, digest validator, checker verdicts,
    gate and the fixed prompts; part 1b is the append-only resumable
    ledger; part 2 adds budget hard stops and caps to the ledger, the
    built-in scribe and claim-checker roles and the host driver as a
    library, with independent read-only participants through `delegate`,
    uteke round documents (wired on every entry point by #717: the goal
    and one digest per round are written when uteke is available, and one
    note says they are off when it is not) and `tole audit --discussions`;
    part 3a is the
    owner-only `tole discuss` command; part 3b is the model-facing
    `discuss`, `discuss_status` and `discuss_stop` under the rules of
    `delegate` (the owner chose both entry points, see `automation-design.md`
    "Entry point"); independent child participants for agents (#704) are in
    as read-only reviewers that stay read-only (#1039 lets the owner give them named connected tools, one approval per tool per discussion, with `tole discuss start --tool`); the owner's approval surface
    for delegated children is #714, built in six parts behind
    `[delegation] approvals` (default `off`), see
    `delegation-approvals-design.md` and `approving-delegated-work.md`);
    #714 is done and closed, so every phase of the epic is done; the epic
    issue #583 is closed;
  - `uteke_document` parent (#576; done).
- **E3 — Skills, epic #589 (closed; #590 to #593 all done):** `SkillIndex` + uteke doc adapter, K = 5 with
  pinned core (#590), approved-hash loading (#591), propose-only growth with
  meaning dedup (#592), curator on by default (#593). Status: #590's seam,
  adapters, selection, `skill_search` and `tole skills` are in, opt-in by
  `TOLE_SKILL_INDEX=uteke`; config and profile keys follow #584. #592 in
  progress: part 1 is the `skill_draft` gate and draft store in `tole-core`
  (lint, secret and injection scan, taint, provenance, dedup bands); part 2
  is the `skill_propose` tool (host-stamped taint, session, model and dedup)
  and `tole skills drafts list|show|reject|verdict`; part 3 is `promote`
  (exact bytes, the owner's confirmation, tainted and near-duplicate
  drafts gated) and `revoke` (what grew from a poisoned source). #592 is
  done. #593 is done: part 1 is the `skill_curator` core in `tole-core`
  (usage ledger, derived lifecycle, underperformers, package-aware archive
  and restore with a mutation ledger); part 2 is `tole curator`
  (run/status/pause/restore/pin/lock/adopt) and the recall and load
  recording; part 3a is the `[curator]` config table, `tole curator
  schedule` (a weekly script job) and a doctor line; part 3b records run
  outcomes (success or failure of `run` and `mission`, per loaded skill and
  as the skill-less baseline). LLM-judged merge proposals and chat, serve
  and cron outcomes are not planned (no open issue).
- **E4 — Secrets and third-party plugins, epic #594:**
  - `SecretSet` at every sink (#595; module, provider body, child minimum
    env, MCP arguments, web, `systemone`, memory loop and `uteke_document`
    done, widened in #681 and #682; live tool events in #677; export,
    handoff, digests and skill drafts reuse it as they land);
  - redacted session log (#596; done);
  - shared ruleset with uteke (#597; done: `uteke-privacy` 0.24.1 wired into `SecretSet::redact` after the known-value pass, same sinks, `[REDACTED:<kind>]`, `redaction_allowlist` for false positives; the uteke-side issue codecoradev/uteke#1732 is closed);
  - scoped release, with no secrets for `run_command` (#598, breaking; done,
    with sensitive files and `read_file_raw`, #676 for verify and stop gates,
    #683 for the wider file list);
  - plugin lock and rug-pull guard (#599; done, with `tole plugin
    list|diff|approve|revoke`, the source and binary binding of #679 and the
    unstarted refused servers of #680);
  - owner-only records and the tole binary refused under a session (#684;
    done) and the non-dumpable process guard (#675; done);
  - `tole plugin` commands, scanner, trust tiers and grants (#600, closed 2026-11; every slice done). Slice 1
    is done (list and diff, owner-only revoke, the description scanner, the
    one-shot probe, `tole plugin add`, trust tiers, doctor warnings). Slice 2
    (#811, bundle manifests and per-plugin secret grants) is done. Slice 3a
    is done: the skills pin (stated source, append-only skill ledger, refusal of
    a drifted or ledger-revoked skill) and, in #879, the ledger checkpoint in the approvals
    file with `tole skills adopt|recheckpoint`; `tole plugin audit` (slice 3b) is done too. MCP
    Registry namespace verification is skipped (owner decision); a registry fetch of
    skill bodies is not built by decision (#878 was closed 2026-11-19 by #985 with the
    narrower scope: approving a third-party skill by registry id against a pinned hash),
  - external sandbox wrapper and lazy start (#601, closed 2026-11; design and owner
    decisions in `docs/sandbox-design.md`; first slice done: opt-in
    bubblewrap sandbox for third-party stdio MCP servers on Linux, with a
    doctor line; opt-in `[sandbox.consumers]` for `run_command` and
    `job_start` with rlimits, #748 first slice done; `verify` and `turnend`,
    second slice done; cron scripts and `command:` deliveries, third slice
    done; the default flip of `verify` and `turnend` to `optional`, owner
    decision 2026-11-16, shipped in 0.12.0, `docs/sandbox-design.md`
    §9.4). The `git` tool hardening is done (#873, merged 2026-11); the #748 cgroup limits are evaluated and deferred (`docs/sandbox-design.md`
    §12.1), and #750 for the operability
    pieces: the doctor listing of sensitive grants and startup logging (#809),
    per-server and named profiles with the CLI (#810, done), the profile
    name and hash in the plugin lock entry with re-approval on change (#750,
    done), the profile hash in the startup line, the `sandbox_fallback`
    ledger line of an `optional` fallback, `TOLE_VERBOSE=1` launch logging and
    the wider credential list of the doctor listing (#750, done), and lazy start
    with tool retrieval by meaning (#875: phase 1 built, opt-in, #1553 and #1554);

Order that was followed: E4 #595 first (other epics reuse it), then E1,
E2 and E3. The remaining pieces are parked or deferred: phases 2 and 3 of tool
retrieval by meaning (#875) and the #748 cgroup limits (evaluated and deferred).
Cross-repo in uteke OSS: document similarity (codecoradev/uteke#1730), personal
skill library (codecoradev/uteke#1731), shared secret-detector crate
(codecoradev/uteke#1732, closed).

## Open work by area (2026-12-02)

Verified against the issue tracker on this date: closed items moved out,
states re-checked one by one.

| Area | Open issues |
|------|-------------|
| Secrets and plugins (epic #594, closed 2026-12-02) | every phase is built and closed: #595, #596, #598, #599, #600, #601, and #597 (the shared uteke-privacy shape detector, closed 2026-11-17 once uteke published the crate); #875 (retrieval by meaning): phase 1 is built and opt-in (#1553, #1554), the later phases stay parked |
| Security follow-ups | none open (#813 decided 2026-11-15 and closed) |
| Collaboration (epic #583) | epic closed (2026-11) |
| Serve for graphical clients | none open (#571 to #575 closed) |
| Gateway (epic #910, separate repository) | G0a #571, G0b #911 and `turn_finished` #962 done; G1 to G5 in the epic remain |
| UI stack (epic #523) | Renderer decision (owner, 2026-11-27): full native Rune (docs/desktop-design.md section 0.2); the Rust GPUI renderer is frozen (fixes only) until the Rune parity gate and the owner's go; new pages are written model first. Track F epic #1378: F0 records done (#1372, #1373, the deny.toml git-source exception #1379); the model-first sidebar slices are done (#1374 task rows, #1376 view preferences, #1375 tabs, search and filters, #1400 group header actions, folder chips and a replies counter, #1401 the task side panel state — Files, Changes, History, Usage with per-tab states, search and sort; the external reference is the OpenBot demo mapped in docs/design/desktop/rune-shell-reference.md section 10). F1.1 of #1380 is in: docs/design/desktop/rune-spike.md defines the gates R1 to R9, the environment each run records and the stop rule; F1.2 (the gate harness, #1421 and #1422) and F2 (the `desktop/` workspace and its CI, #1425) are in — the Rune crates live in a second, separate workspace and R8's first OS is macOS (docs/desktop-design.md section 0.3); F1.3 is recorded with a **proposed go with conditions** (the gates, the numbers and the seven conditions are in docs/design/desktop/rune-spike.md "Results (F1.3)"; pending the owner's confirmation; the R3 and R2 checks on the owner's Mac and the GPUI baseline are still open, and the stop rule stays); the owner directed F3 to start on 2026-12-03 (docs/desktop-design.md section 0.4); the plan for the parity views in Rune is the shell first, then the six boards; the threat-model rows (#1427) are in, and the Rune shell (rail, header, sidebar, status line, notice) is in `desktop/ui` (F3 step 1, #1377), with these boards drawn in it: the home page (S2, composer and starter cards), the task page (S3) with its approval card (S4), Approvals (S5), Automations (S6), Skills and Connected tools (S7, S8), the Settings pages (S9, S10, S16; read-only, opened by the rail's Settings tile) and Discussions with its report (S14, S15); the connection part of the first setup (S1) and of the recovery moments (S11, S12) is drawn too (a page for a serve that is starting, stopped, failed, unreachable, not signed in or without a folder, and a card above the open page for a reconnect or a stale list); not drawn: the key form of S1 and three of the four moments inside a task of S12 (question, problem, welcome back; "All done" is drawn). The desktop issues stay open with parts still to build: #1029 (supervisor part 1 in), #1030 (shell, counts and home in; in the Rune window the home page has its composer and the three starter cards and Start sends the first message, while attachments, the care level, "Pick up where you left off" and "Coming up" are missing; the sessions-grouped-by-folder part is #1400, merged), #1031 (task view in, with the approval card inside it (the same queue and the same one-answer path as the Approvals page, 2026-12-06) and the composer's Care statement and image tray (drawn as a statement; the serve now has a narrow-only per-task care route, `POST /sessions/{id}/care` (a task can be made stricter, never looser), and the model (`TaskCare` with its choices, read from the care the serve reports in the task status), the `Api::set_care` call and the driver's `change_care` are in, while the control that offers the choice is not drawn; the window's task calls carry text only, so images cannot be sent yet: Send stays text-only while the tray holds one, no file dialog is wired; of the S12 moments the "All done" card is drawn in the task, derived from the history with no serve route and saying "safe" only where it is known, and the other three are missing); the sidebar lists the serve's past and live sessions (the index driver, `GET /sessions/index`) and a press on one opens it in the Rune window and, when the index lists it as not live, makes it live first (`POST /sessions {"resume"}`, once per press, before its driver starts; a refusal leaves the history and says why; no retry, no resume on a reconnect or for a listed row alone), so it takes a prompt; the Files/Changes/History/Usage panel state part is #1401, merged, and the panel is drawn in the Rune task page: History and Changes from the transcript, Usage and the rail's gauge from `GET /sessions/{id}/status`, Files lists the files the history says Tole saved or edited (the serve has no files route; no folder browser) with an "Open the folder" button that the desktop, not the serve, carries out; the jump from a History row missing), #1032 (approvals page in; the card in the task view and the links both ways in, 2026-12-06; the live serve and the Mac hand-check still open), #1033 (automations page in, with the history of the selected automation read live from `GET /cron/runs` and its render scenes; the board's Run now, Edit, New automation and Notifications card are not drawn), #1034 (skills and tools pages in, read-only; a card that needs the owner has a "Copy the command" button for the terminal command that starts the review, and trust approval from the app stays an owner decision), #1035 (the Settings pages in `desktop/ui`, read-only: General, Safety, Helpers, Usage and Advanced from `GET /info`, `/models` and `/profiles`, read on open and on request; a credential-looking value is hidden by a heuristic whose accepted limits are in `desktop/README.md`; still missing: any write route (so every setting is a value with the words for where it changes), notifications, adding or removing a folder, a New helper control, and a Mac hand-check), #1036 (discussions page and the "Get opinions" report in the Rune window, boards S14 and S15, over the serve's `/discussions` routes read by polling; the owner picks the helpers and one press of Start sends once; missing: Tole proposing helpers, a helper's own words, "use option B" and "save to memory", money and time, the event stream and the tool fields of #1039), #1037 (the model of the first-setup and recovery moments, S1 with the connection-level part of S11 and S12, is in with its tests and the model cleans the words a serve gives in its state lines; the accessibility checklist docs/design/desktop/accessibility.md with its tests over every Rune scene and the threat-model rows for the Rune pages are in; the moments are drawn in the Rune window (`desktop/ui/src/moment`, wired in `desktop/app`): the model decides where each goes (`Moment::placement`: a full page, a card above the page, or nothing new), the page follows board S1 with its checklist and one next step, the button is the notice's owner action drawn once (one button, one Tab stop, one send), and the host reports how each list was read only when something changed; the AI service key of S1 step 1 has its model (OpenAI, OpenRouter, another service; `AiSetup`) and its host side (OS keychain on macOS, the serve started with the key in the child's environment only, save, check and remove, owner decision 2026-12-07; the check shows only that a serve just started with the key reports its model, and the setup stays "not known yet" until the serve reports a fact about a call to the service), with the threat-model row; the S1 form and the App commands, and a keychain for Linux and Windows, are not built; so the AI-key step stays Unknown and no key form is drawn; of the four task moments of board S12, done ("All done", with its files and "Open the folder") is drawn in the task; question, problem and welcome back wait on a question tool, #1023, and words for a resume after a crash), #1044 (recipe proven on one Docker host, 2026-11-28; committed image built for amd64 again 2026-11-29), #561 (shared UI/UX plan; the desktop draft is its first output), #527 (the desktop issue, open; its build-out is #1028 to #1044), #528/#529 (mobile and web, parked behind the desktop) |
| Container (#1015, #1044) | Built and published: the nightly workflow runs daily from develop and is green through publish (amd64 and arm64 native runners), ghcr.io/codecoradev/tole is public (anonymous pull verified 2026-12-02: 7 tags, nightly rolling plus nightly-YYYYMMDD and sha-prefixed commit tags), and the committed Dockerfile builds and passes scripts/container/smoke.sh on a local arm64 host (verified 2026-12-02, image 216 MB unpacked; sizes in docs/perf.md) Still open: image signing (cosign or equivalent), nightly tag retention, and the owner's choice of the sandbox setup the image documents (#1016, measured: docs/sandbox-design.md §13.1) |
| Tests and CI | none open: #781, #812, #806 (develop ruleset requires up-to-date branches, closed 2026-11-25), #669, #670, #705 and #566 are all closed |
| Docs and process | #807 closed; this page is current as of its stamp |
| Session store retention (#1020) | Decided (owner, 2026-11-28) and built: the size report (#1339) and `tole sessions archive` are on develop. Not built and not decided: an index pointer or a `resume` that finds an archived session (decision 4), compression, images, a size or id selection, a warning threshold |
| One assembly for every face (epic #941, closed 2026-12-02) | Steps 1 to 6 done (#942 to #948, #994, #945/#971, #946); step 7 #949 (desktop over the same serve API) closed 2026-11 — its remaining substance lives in the desktop track above |
| Perf budget gate (#921) | open: the release perf budget job exists (cold start is the median of three bursts since #1515); the install and first-run timing is recorded for x86_64 with a mock provider (2026-12-23, docs/perf.md "Install and first run"). Not run yet: aarch64 and a real provider |
| Sandbox (#748) | the command sandbox ships; cgroup limits stay evaluated-and-deferred (2026-11-19: not cheap) |
| Plans awaiting an owner decision | #1353 (RFC: concepts from the pi/omp ecosystem), #741 (import-hermes; open question: redact or verbatim), #742 (serve auth: OIDC and scopes beyond the shipped Basic) |

## Layering and published crates

Published crates (`publish.yml` publishes them in this order, all at the workspace version, 0.12.0 today): `tole-core`, then `tole-tui`, then `tole-cli`. `tole-core` is the platform-agnostic library (embedders build it with `--no-default-features`); `tole-tui` is the inline terminal UI over `tole-core`; `tole-cli` is the `tole` binary and depends on both (`tui` is a default feature). The owner decision of 2026-11-14 (#752) is that the set does not change: no new crates, and `publish.yml`, `release.yml` and the crates.io names stay as they are. Real crate splits stay a future option if compile time or embedder size asks for it. Amended 2026-11-20 by the owner decision on #1040 (every graphical client talks to `tole serve`): a fourth workspace crate, `tole-client`, is the typed blocking client of the serve protocol (HTTP + SSE, no async runtime, no TLS yet). It has a method for every serve route the desktop uses (#1069: the first set, then interrupt, detach, fork, tree, compact, name, model, effort, images and missions, next to the #1042 discussion, cron, profile, skill and tool routes), an incremental SSE reader that resumes with `after=<seq>`, a contract test against a real serve, and a test (`crates/tole-cli/tests/client_routes.rs`) that fails on a serve route with no client method, or a client method with no serve route, unless the route is on its allowlist; it is not in `publish.yml` yet (the publish order is still open). Its wire and event types have a committed, CI-checked JSON Schema (`crates/tole-client/schema/tole-client.schema.json`, #1068), generated by a unit test with `schemars` as a dev-dependency only. A second transport, `UnixTransport` (macOS and Linux, for `tole serve --socket`), is in (#1067); the Windows named pipe is #1051 (now built: the same `--socket` seam binds a named pipe on Windows).

Layering rules (#752, closed; details in `docs/architecture.md`):

- Each of `tole-core` and `tole-cli` groups its top-level modules into three levels: kernel (session model, storage, secrets, provider seam, ledger, approval, turn loop in the core; config and trust, profiles, routing and hooks in the CLI), engines (delegation, discussion, router, advisor, skills, web, MCP client, children and the shell and vcs tools in the core; delegation, discuss, skill, cron, plugin and the session host in the CLI) and faces (`mcp_server`, `update_check`; the diagnostics and hook commands, and the binary-only `acp`, `mcp_http`, `mission`, `serve`, `setup` and `upgrade`).
- An import may point down or sideways, never up. `crates/tole-core/tests/layering.rs` and `crates/tole-cli/tests/layering.rs` scan `crate::<module>` paths and fail on a lower level importing a higher one (`cargo test -p tole-core --test layering`, `cargo test -p tole-cli --test layering`).
- Known violations sit in a `BASELINE` list with a reason, and the list only shrinks: `tole-core` has four entries, `tole-cli` none. New violations are not allowed; fix the dependency instead of extending the baseline.
- A new top-level module must be added to one of the level lists. A moved module stays reachable at its old path through a `pub use` alias, so public paths do not change.
- Moves are pure (`git mv` plus `pub use`), one subsystem per pull request, and never touch a file an open PR is changing.

Architecture standard (epic #1249, CodeCora modular and thin-UI standard; the checks run in the `Check` job, the `Features alone` jobs of `ci.yml`, the `Desktop` workflow and the `Security` workflow):

- In: crate kinds and the crate dependency matrix (#1250), the size guard with an allow-list that only shrinks (#1251, rule D1), the `unsafe_code` deny with a named opt-in list (#1252, rule D4), the licence gate with `cargo-deny` (#1253, rule D2), and each Cargo feature built alone plus a `wasm32` check of the desktop model (#1254, rules M3 and L5). Details and the rules are in `docs/architecture.md`.
- Ratchets (files taken off the allow-list by pure moves): `crates/tole-cli/src/config/mod.rs` is done; `crates/tole-tui/src/lib.rs` is in review; `crates/tole-cli/src/main.rs` went from 4,999 to 2,196 lines in this change (13 modules, a third owner-approved one-time raise of +176 lines of glue in the `tole-cli` crate total); what remains is the 541-line `Command` enum and the 1,313-line `dispatch` fn, which need a non-pure follow-up (flatten the per-subcommand arg structs into `Command`, split the `dispatch` arms into functions), so the file stays on the allow-list; `crates/tole-cli/src/serve.rs` went from 3,367 to 1,112 lines in this change (16 new modules, a fourth owner-approved one-time raise of +132 lines of glue in the `tole-cli` crate total); what remains is the 685-line `route` match and the `client_routes` scan that reads it in that file, which need a non-pure follow-up, so the file stays on the allow-list; the large `tole-core` files are open and held on one owner decision (below).
- Owner decision open: a split adds module glue (docs, imports, `mod` and `pub use` lines) to a crate that is already over the 50,000 line cap, so it raises that crate's total in the allow-list (the first split added 84 lines for about 3,100 moved lines, about 3 percent). The owner approved two one-time raises on 2026-11-26, three crate-total changes in all: the `unsafe` opt-in lines (+16 in `tole-core`, +11 in `tole-cli`) and the `config/mod.rs` split (+84 in `tole-cli`), then a third one-time raise for the `main.rs` split (+176 in `tole-cli`); how later splits count is not decided.

## Parked and owner decisions

Parked means: an issue exists and is open, and nobody works on it until the owner decides.

| Item | Why it is parked |
|------|------------------|
| #741 `import-hermes` (session import and profile pack) | `[PLAN]`, same direction. Open question: does the import redact or keep text verbatim |
| #742 serve auth providers: OIDC (and scopes) | Basic is done (owner decisions of 2026-11-17: Basic first, single user with many devices, no session bound to an identity, TLS at a reverse proxy; `tole serve --auth basic`, `tole serve-hash`, `docs/mobile-control.md`). OIDC and the read-only / full scopes remain, parked until the owner picks the next slice |
| #528 Flutter, #529 web | Mobile and web wait behind the desktop (#527 was un-parked on 2026-11-20); the core seams #524 to #526 and #558 to #560 and the serve items #572 to #575 are done; #571 moved to the gateway track, epic #910). #529 is low priority; the desktop decision of 2026-11-27 (native Rune) does not choose the web framework; Rune's web target is a parked option |
| #382 multi-client daemon | Closed as a design note (`docs/daemon-design.md`); no build without a user story |

Owner decisions still open (as of 2026-12-02; decided items moved to their issues and the table above):

- #748, second open question: whether a later release moves the sandbox default from `optional` to `required` where a backend exists (the `optional` default itself landed and shipped in 0.12.0).
- #741 (import-hermes): the open question in the table above (redact or keep text verbatim).
- #742 (serve auth): Basic is built and shipped (decided 2026-11-17: Basic first, single user with many devices, sessions not bound to an identity, TLS stays at a reverse proxy); OIDC and the read-only / full scopes remain, parked until the owner picks the next slice.
- #1353 (concept-adoption RFC) waits for the owner's read. #902 (discussion engines) is built: parallel engine, staged sanitizer, web searches through a configured backend; off by default.
- F1 gates (#1380): the written go or no-go on Rune for the transcript and the composer needs the owner's numbers and signature.

Decided earlier, for the record: #813 (2026-11-15), #748 first question (2026-11-16/17), #806 (develop ruleset requires up-to-date branches, closed 2026-11-25), #705 (chunked Cora Review, closed 2026-11-17), #740 (2026-11-16, fully built).

---

## Execution order

```
A1 → A2 → B1 → B2 → B3 → B4 → Track C → D1 → D2 → D3 → Post-D3
                         ↑ all tracks done; see the Post-D3 section
```

A-track first: small, closes the coding-lite promises and unblocks headless
testing patterns reused by B4's run_command. B1 is the keystone; B2 touches
the session header (do it before B3/B4 so the format migrates once).
