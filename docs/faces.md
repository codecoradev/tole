# Faces: what every way of running tole has, and why they differ

tole runs a session through several **faces**: the CLI commands (`run`,
`chat`, `resume`, `mission`) and the TUI, `tole serve`, `tole acp`, `tole mcp`
(stdio) and the MCP-over-HTTP host, and cron. The desktop and mobile apps are
faces too, but thin ones: each is a client of `tole serve` and runs no session
of its own (see [The desktop and mobile faces](#the-desktop-and-mobile-faces)).
A capability must not exist on one face only by accident: a desktop client or a
chat gateway talking to `tole serve` should get the agent `tole chat` gives in
the same repository.
This page is the record of what differs on purpose. It exists because the
drift happened before (#536 closed after only `mission` got the review
guidance); epic #941 moves the assembly into one place and this page, with the
test that reads it, keeps it there.

## The only allowed differences

A face may differ from another in exactly these ways. Anything else is either
a documented row below or a bug.

| Difference | Why it is allowed |
|---|---|
| **Identity and authentication** | The CLI runs as the owner at a terminal. `serve` and `mcp-http` authenticate a bearer token; `serve` also takes per-device tokens with a `read-only` or `full` scope (#1320), `mcp-http` does not (its tools cannot be classified as reads or writes). `acp` and `mcp` trust the parent process that spawned them. Cron runs as the owner without anyone present. |
| **Input and output format** | A terminal line, a JSON route, an ACP message, an MCP tool call, a scheduled prompt and its delivered summary. The turn runner underneath is the same (#944). |
| **Approval delivery channel** | The interactive prompt (CLI, ACP editor), the approvals queue answered over a route (`serve`), a pre-authorized allowlist (`tole mcp`, cron), or a delegated approver for a child agent. The gate itself, `gate::authorize`, is one function on every face. |

## What the test enforces

`crates/tole-cli/tests/face_parity.rs` builds a session through each face with
the same inputs (the CLI, `tole mcp`, a real `serve`/ACP session from the
session host, and a cron run) and compares the sorted tool names and the text of the
default system prompt (modulo its one context line). **Every difference must be a row of the table
below**, with the face cells matching what was built, a status (`policy` or
`drift #N`) and a reason. A face that gains or loses a tool or a prompt without
a row fails the build; so does a row that no longer describes a difference. To
add a capability to one face only, add the row and say why.

`status` is `policy` when the difference is intended, and `drift #N` when it is
a known gap that issue N is closing or deciding. A `drift` row is removed when
the issue lands, and the test then fails until it is.

<!-- parity:begin -->
| tool | cli | mcp-server | server-session | cron | status | reason |
|---|---|---|---|---|---|---|
| `delegate` | yes | no | yes | no | policy | Delegation over the delegation tree (#585) is built by the shared assembly for the CLI faces and for server sessions (`FacePolicy::SERVER_SESSION` is `AgentsPolicy::Delegating`, owner decision of 2026-11-29 on #994). A server session reads the owner's profiles and `[delegation]` limits from the user config at start-up (`session::owner_delegation`, never from a request or the served repository). Every call is `Risk::Write`: on `tole serve` it parks in the approvals queue like any write (`apr-`), under `--allow delegate` it is pre-authorized, and a `--plan-mode` server or a plan-mode session registers none. The child is a `tole mission` of the server process; its depth, count, budget carve, write lease and machine resource guard are the CLI's, and its own approvals go to the durable delegation queue that `GET /approvals` lists (`dap-*`; such a row carries no #1041 action summary yet, the known drift of the "action summary" row below) and `POST /approvals/{id}/decision` answers with a full token (a read-only device token cannot). `tole mcp` and cron start no child agents on purpose (no session to own the children, no human to approve the start). |
| `delegate_poll` | yes | no | yes | no | policy | The poll half of `delegate`; same reason. |
| `discuss` | yes | no | yes | no | policy | The `discuss` tools (#588) are registered exactly where `delegate` is (same host, same limits), so server sessions have them from #994: starting one is an approval of the owner, the discussion runs on a thread of the server within its carved token budget, its participants are the owner's profiles, and it shows as running on `GET /discussions/{id}` and cannot be resumed a second time while it runs. The owner still lists, starts, resumes, stops and follows discussions over the `/discussions` routes (#1042, #1094); those routes stay owner actions, refused (409) on a `--plan-mode` server. The model-facing tool has no `tools` field (helper tools are the terminal's `--tool`, see the row below). Not offered to `tole mcp` or cron on purpose. |
| `discuss_status` | yes | no | yes | no | policy | Same as `discuss`. |
| `discuss_stop` | yes | no | yes | no | policy | Same as `discuss`. |
| `agent_start` | yes | no | yes | no | policy | The classic depth-1 child agent tools belong to a session. `tole mcp` is a stateless tool server with no session, and a scheduled run starts no children. |
| `agent_poll` | yes | no | yes | no | policy | The poll half of `agent_start`; same reason. |
| `cron_create` | yes | no | yes | no | policy | A session may schedule work for later. `tole mcp` has no session, and a scheduled run must not create schedules (no unattended recursion). |
| `skill_propose` | yes | no | yes | no | policy | A skill draft needs a session as its provenance (#592). `tole mcp` has none, and an unattended run does not draft skills for the owner to find later. |
| `todo_read` | yes | no | yes | yes | policy | The task list is a session record (#198). `tole mcp` serves files and commands, not a session. |
| `todo_write` | yes | no | yes | yes | policy | The write half of `todo_read`; same reason. |
| `search_history` | yes | no | yes | yes | policy | A read-only search over the current session's own entries, the ones before the last compaction included (#1354), needs a session to search. `tole mcp` serves files and commands, not a session. |
<!-- parity:end -->

## ACP and the TUI are local hosts

Per-face guides: [acp.md](acp.md) and [tui.md](tui.md).

Owner decision (2026-11-27): each difference of `tole acp` from `tole serve` in
the table below is **policy**, not a gap to implement. `tole acp` is a local
stdio host: an editor spawns it, it trusts that parent process (see "Identity
and authentication" above), and the editor owns the plan, fork, history and
compact controls of its own UI. By policy, remote authentication, remote
clients and the capabilities a remote client needs (per-session plan mode,
fork, tree, compact, name, missions, outbound webhooks) belong to `tole serve`,
the desktop and the gateway, not to `tole acp`. An editor may be configured to
start `tole acp` over `ssh`; that is the editor's setup, and it is neither
tested nor documented here as a supported way to run it. The TUI is likewise a
local, direct host: it runs the session in its own process and has no `serve`
client inside it. Where ACP does reach a capability it is through
`session/set_config_option` (the model picker, the per-session `approval`
selector and the reasoning-effort selector, #1479, `acp.rs`), through the `plan` `session/update` that carries the
model's execution plan (the `update_plan` tool, `tool_roster.rs`) to the editor, or through the process flags of `tole acp`.
By policy the capability itself lives in the shared assembly
(`session::assemble`, `tool_roster`, `turn_runner`) and the session host, so a
face added later is meant to reuse it instead of getting a second
implementation.

## Capabilities the test cannot see in a tool list

These are part of the same epic. They are not tools, so a person keeps them
true; the status column says where the work is.

| Capability | CLI | `serve` / ACP session | `tole mcp` | cron | Status |
|---|---|---|---|---|---|
| Default system prompt (tool discipline, one context line naming the session's workspace; pinned in the header) | yes | yes (#945) | n/a | cron's own | one path |
| Skill sections and `load_skill` (approved skills only, #591; discovered in the session workspace; the owner's `--skill`/`--no-skills` for the process; appended to the pinned prompt at creation, so `resume` keeps it) | yes | yes (#945) | no | no | one path |
| Review guidance (named only when both review tools are present) | yes | yes (#945), and active when the owner has configured the cora review tools as an approved MCP server (#946); otherwise absent | n/a | no | one path in code |
| Model routing for a new session (#586) | yes | yes (#945: routed once, at the session's first prompt, from the owner's `[router]` config; a session that already has a model, a resumed one included, is left alone; ACP and the MCP session tools share the path) | n/a | its own (cron routes by job) | one path |
| MCP client servers (`--mcp-server`, the cora preset) | yes (flag, user or project config, and the cora preset when `cora` is on the PATH) | only the OWNER's list (`tole serve` / `tole acp` `--mcp-server` or the user config, read at start-up; a project-config `mcp_server` is refused at start-up; no PATH preset; never a request field), through the same plugin lock and sandbox rules, on `serve` (unattended) an `optional` sandbox counts as `required`, on `acp` (attended, like the CLI) it starts the server unsandboxed with a warning and a ledger fallback line; every tool `Write` through the approval gate; a refused server leaves one notice in the session log (#946) | no | no | policy (a trust boundary: the owner names the servers, a client never does; a profile's `mcp_servers` keeps some of them on every face that takes a profile, #1555; `tole mcp`, `POST /missions` and cron attach none) |
| Plan mode | per process flag | per process flag, or per session with `POST /sessions {"plan_mode": true}` (`serve` only, #947). On ACP the `--plan-mode` flag of `tole acp` applies to every session it opens, and `session/set_config_option` accepts only `model` and `approval`, so an editor cannot switch it per session | per process flag | per job (`read_only`) | one path for `serve` (a request can only turn it on); policy for ACP (an editor that drives ACP has its own plan UI, and the execution plan the model writes with `update_plan` (a read-only tool, so it works under plan mode) reaches it as the standard `plan` `session/update`; the registry filter is the same shared code) |
| Make an open session stricter (`POST /sessions/{id}/care`, `configured` < `ask_first` < `look_only`; the allow list stops applying at `ask_first`, so every call that changes something asks, and the helpers the session starts follow the level; narrow-only, a looser level is a `409`; one `fact/care` register in the log, floor on resume; never the user config) | no (a CLI session's allow list is its flags and config) | yes (`serve` only: the level is a `CareHandle` that `serve/live_sessions.rs` creates with the session (`CareHandle::new`) and passes through `SessionOverrides.care` to the shared `session::host` assembly, which gives it to the session's `QueueApprover`, to the `delegate` and cron helpers (`tool_roster`) and to `SessionState.care`; missions and cron runs build their own approver and keep the default) | no | no | policy for `serve`: the clients of `serve` are the only ones with an owner who is not at the session's terminal. Widening has no route, see "Write the user config or a profile" and "Change the allow list" below |
| Automatic review of an unanswered approval (#995: `[approvals.auto]` of the user config plus a profile's opt-in, off by default, no class released; `POST /approvals/auto {"enabled": false}` turns it off, `"approval_auto": false` keeps one session out) | no (a person is the approver, there is no queue) | yes, sessions of `serve` (REST) only; missions started over REST are never eligible | no (no approval queue) | no (`unattended_scope`: the least watched caller is never eligible) | policy (a trust boundary: a second decider exists only where an approval waits in a queue for a person who may be away; [approval-auto-mode.md](approval-auto-mode.md)) |
| Fork, tree, compact, name a session | yes | yes (`serve` only, #947: `POST /sessions/{id}/fork`, the tree, compact and name routes). `tole acp` has no method for them: it handles `initialize`, `session/new`, `session/load`, `session/prompt`, `session/set_config_option` and the `session/cancel` notification, and answers a request (a message with an id) for any other method with an error | n/a | n/a | one path for `serve`; policy for ACP (an editor that drives ACP has its own fork, history and compact UI; fork is `JsonlStorage::fork` in `tole-core`, called by the TUI (`session/tui.rs`) and by `serve` (`serve/session_routes.rs`); compact and name are `session_settings::request_compaction` and `set_name`, called by both too, so by policy nothing is derived twice; an editor can still reopen a session with `session/load`) |
| Mission chaining with a budget | yes | yes (`serve` only, `POST /missions`, #947; a mission is its own session, one at a time, refused under `--plan-mode`; `tole acp` has no mission method) | n/a | n/a | one path for `serve`; policy for ACP (an editor drives its own turns, and a mission is a budgeted, headless chain that `serve` and the CLI host). On `serve` the verify command, the budget ceilings and the workspace are owner configuration; a request may only lower a budget. The start warnings (no `--verify` gate or one that looks like it always succeeds, #1335; a budget past 80%, #1336) are printed by `run_mission_outcome`, so both faces say the same lines, on stderr of the process that hosts the mission (the server's own stderr on `serve`, which has no event for them) |
| Mission budget status and `+N` extension (#1494: `tole mission status <id>` prints steps, tokens and minutes used, left and the stop reason, read-only; `--max-steps +N` / `--max-tokens +N` on `--resume`) | yes (read from the session file with `open_read_only`; no writer lock) | partly (`serve` has no resume, so no `+N`; `GET /missions/{id}` returns the settled summary with `steps`, `tokens`, `wallSeconds` and `summary.budget`, from which a client computes what is left) | n/a | n/a | policy (the resume and the terminal read-out are the CLI's; a `serve` client has the same figures in the summary route) |
| Extending `--max-minutes` with `+N` (#1518) | no (the minutes are the clock of one run, so every `--resume` already gets the full N; `+N` reads as N) | no (`POST /missions` starts a fresh mission and cannot resume one, so there is no earlier time to extend) | n/a | n/a | policy (nothing to extend on any face; steps and tokens differ because they count the whole session) |
| The `turn_finished` outbound webhook event (#962; ids and a status word, opt-in per destination) | no | yes (`serve` only: the serve prompt route and the approval-resume thread; ACP, the TUI and `tole mcp` have no outbound webhook sink) | no | no (a cron run has `cron_run_finished`) | policy (a webhook is how a gateway learns that a turn of a remote `serve` session ended. `tole acp` is a local stdio host that an editor spawns and talks to directly: the editor already receives the turn's end as the `session/prompt` reply and does not need a callback. The event is built from the session host's typed turn end, so a sink on another face would only be a new destination, not new derivation) |
| Every turn through `turn_runner` | yes (#944) | yes | n/a | yes | one path |
| Tool roster built by `roster_for` and a `FacePolicy` (#943) | yes | yes | yes | yes | one path |
| The approval gate (`gate::authorize`) | yes | yes | yes | yes | one path |
| The prompt's "always" answer (#1490: `a` saves the tool's allow pattern into the USER config, the selected profile's `allow` or the top-level `allow`, and runs the call; never offered for `Destructive`; offered only from a positive list: `todo_write`, `git`, `write_file@workspace` / `edit_file@workspace`, and a `run_command` as EXACTLY the argv shown, no wildcard, for a short list of bare dev programs; every other tool, `gh`, `job_start`, `delegate`, `cron_create` and MCP tools included, gets no offer) | yes (the stdio prompt of `run`, `chat`, `resume` only when stdin and stdout are terminals, and the TUI prompt, through the shared `InteractiveApprover` and `GrantSink`; refused under an agent session, #684) | ACP keeps its own session-only `allow_always` option (never written to a file, resets with the process); `serve` has none | no | no | policy (an approval answers one call; the standing allow list is the owner's configuration. `serve`, `mcp` and cron have no human at a terminal to write the owner's file, and an ACP editor's "always" stays a per-session consent on purpose) |
| The action summary of an approval (#1041; built by `ToolRegistry::decide`, so every face's request carries it) | TUI prompt shows it; the stdio prompt (the plain-terminal CLI paths) prints the summary sentence on a `does:` line, then the tool's `describe` text on `what:` (a request without a summary shows `what:` only) | `serve` shows it (`GET /approvals`, the `approval_required` stop, the approval events); the ACP permission `title` renders it as one bounded, sanitized line (`tole_cli::acp_title`; a request with no summary keeps the tool's `describe` text); a delegated child's `dap-` approval and the webhook events carry none | n/a (pre-authorized allowlist, no prompt) | n/a (a parked run is answered through the `serve` queue) | drift #1041 follow-up: the delegated `dap-` row and the webhook events do not render the summary yet, because each is a different presentation (the delegation queue's own row, a fixed webhook payload). The summary is already on the request, so closing it is a rendering change, not new derivation |
| Sandbox profile for process tools | yes | yes | yes | yes | one path |
| Helper tools for a discussion (#1039: `tole discuss start --tool <server>.<tool>`; the helpers are independent read-only children that may use the owner's named connected tools, each asked once per discussion in the owner's approvals queue) | yes | no (the start has no field and the `/discussions` routes of `serve` start no helper children (a server session's `delegate` host, #994, is the model's and seats no tool helpers), so a start is never offered the allowance; a discussion the terminal started with tools can be listed, shown and stopped over serve, but resuming it while open is refused and the terminal's `tole discuss resume` continues it; a stop and a finished discussion need no host) | no (the model-facing `discuss` tool refuses a `tools` field) | no | policy (the allowance and the owner's approvals queue are owner-at-terminal actions, and only the CLI builds the host that seats helper children; a request, a model or a schedule never names a tool for a discussion) |
| Owner note on a discussion (#1078: `tole discuss resume --note`, `discuss::note`) | yes | `serve`: yes (`{"note"}` on `POST /discussions/{id}/resume`), without the dry run; ACP: no, as for every `/discussions` action | no | no | policy (an owner's action; the model-facing `discuss` tools take no note) |
| Parallel engine of a discussion (#902: `discuss::voices`) | yes (`tole discuss start --parallel`) | `serve`: yes (`"parallel": true`, feature `discussions.parallel`); ACP: no, as for every `/discussions` action | no | no | policy (the owner picks the mode at the start; the model-facing `discuss` tool has no field) |
| Web searches of a discussion's inline participants (#902: `tole discuss start --allow-web`, `discuss::web`) | yes | no (a field is refused; a discussion the terminal started with searches can be listed, shown and stopped, not resumed while open) | no | no | policy (sending model-written queries out is decided at the terminal, as `--tool` is) |
| Decision-table outcome of a discussion (#1047: `[discussions] outcome_template = "decision-table"`, rendered by `discuss::table` from the ledger, no model call) | yes (`discuss start`, `discuss resume` and `discuss show <id>` in the text view) | no (`GET /discussions/{id}` and `--json` carry the same structured digest, decisions, claims, disagreements and actions with their entry ids, so a client builds its own table; the server does not read the owner's template) | no | no | policy (a rendering choice of the owner's terminal output; the data is the same on every face) |
| Graceful shutdown on SIGTERM and SIGINT (#1014: running turns detached through `detach_running_turns`, a bounded grace, exit 0 when drained) | no (a terminal turn ends with Ctrl+C as before) | yes, `serve` (REST) and the MCP-over-HTTP host share one drain (`serve_support::shutdown`); `tole acp` and `tole mcp` (stdio) end when their parent closes the pipe | n/a | no | policy (only the long-running daemons are stopped by a process manager with a signal; a mission is hosted by `serve` only, so only `serve` cancels one at shutdown; the delegated children of a session are ended by `tole serve` (both transports: SIGTERM, then SIGKILL, within the grace) and by `tole acp` (one SIGTERM at exit) and by no other face, so a CLI session leaves its children running, as before) |
| Settle a cut-off turn without a model call (#1230: `tole_core::turn::settle_interrupted`, run by `POST /sessions {"resume"}`; the answer says `"interrupted": true`) | no (`tole resume <id>` continues the turn by calling the model and may re-run a guarded tool through the approver; its settle on the next prompt is the #476 rule) | yes (`serve` only: a reconnecting client must not spend tokens or run a tool, and cannot answer an interactive prompt; an ACP editor and the MCP session tool report `interrupted turn: <state>` and the user runs `tole resume`) | no | no (a cron run is continued by its ledger) | policy |
| A request id on a prompt (#1355: the optional `request_id` of `POST /sessions/{id}/prompt`, recorded on the turn's user entry by `tole_core::turn::run_user_turn`; a repeat is answered from the log by `tole_cli::session::request_id`, so no second turn and no model call) | no (a terminal has one caller in the same process, and nothing to retry over a connection) | yes (`serve` only: the one face whose prompt is a request over a network that can drop before the answer arrives; ACP carries `session/prompt` on a stdio pipe to the editor that spawned it) | no (`tole_session_prompt` has no id field; nothing asked for one) | no | policy (the field is a client's guard against its own retry. The recording and the lookup are the shared `run_user_turn` and `transcript::submitted`, so a face that gains such a client reuses them rather than deriving a second rule) |
| The typed problem of a stopped turn (#1023: `tole_core::problem`; `kind`, `subject`, `retryable` and a redacted, cut `detail`, no wording; a provider failure also has `failure_kind`, decided from the HTTP status and the transport error class only and recorded in the `provider failed` error entry by the shared turn, so a wrapped provider (cron agent, advisor) hands it on through `forward_provider_reads!`) | the host's stderr lines and the TUI's sentences are worded from it (`describe_problem`), nothing is sent | yes, the `problem` of the `POST /sessions/{id}/prompt` answer; ACP carries it in `result._meta.tole.problem`, as `stopReason` is a fixed enum | no (`tole_session_prompt` answers `stop_reason` and `text` only) | no (a cron run has its own outcome words) | policy (a graphical client or a gateway needs the machine-readable cause; the MCP session tool and cron are not such clients) |
| Readiness probe, `GET /ready` (#1017: state directories writable, the cron ticker's beat under `--cron`, the webhook sender threads; a status word, one boolean per check with the token) | no | yes (`serve` only: it answers for the REST process and its helper threads) | no (the MCP-over-HTTP host has no ticker, sender or session store of its own) | no | policy (a probe for the process manager of the long-running daemon; it reads the same heartbeat `tole cron status` shows, so no capability exists on `serve` alone because of it) |
| Server probe, `GET /info` (#1024: binary version, wire contract version, feature names) | no | yes (`serve` only: it describes the REST wire of `tole serve`) | no (the MCP and ACP handshakes carry their own version and capabilities) | no | policy (a probe of one transport's contract; the names it lists are the route groups of `docs/mobile-control.md`, so no capability exists on `serve` alone because of it) |
| Size of the session store (#1020, step 2 of `docs/session-retention-design.md`: one read-only line of file count, total bytes, the largest and the oldest session) | yes, `tole sessions` (stderr, plain listing only) and `tole doctor` (stdout) | no (a server client lists sessions with `GET /sessions/index`; it has no size totals) | no | no | policy (a read-only owner report from directory metadata, for the person who runs a long-lived volume; a client that needs sizes would be a separate, owner-decided route) |
| Archive of old session files (#1020, step 3 of `docs/session-retention-design.md`: `tole sessions archive --to DIR --older-than DAYS [--execute]` moves whole, settled session files to a directory the owner names; a dry run unless `--execute`) | yes, `tole sessions archive` (refused under an agent session, #684, the dry run included) | no (`tole serve` has no route that moves a session file, and none is planned: a client that is not on the host cannot be handed the host's files) | no | no | policy (an owner command on the host that moves files under the writer lock and is never run by a model, a timer or a threshold; the TUI, ACP and MCP faces drive sessions and do not manage the store) |

## The desktop and mobile faces

Neither app hosts a session. `tole-desktop` (a thin client built on the typed
`tole-client`, #1040) and the mobile app (uteke-mobile, a separate repository)
talk to `tole serve`, so the session they drive is a server session: its tools
and default prompt are the `server-session` column of the table above, and
neither app can add or remove a tool. That is why the parity table has no
column for them; a tool that a desktop or mobile session gained or lost would
show as a `server-session` difference and need a row there. What can differ is
how the app reaches serve and what the app itself does on the owner's machine.
Each difference is on purpose:

| Difference | Desktop | Mobile | Why |
|---|---|---|---|
| Transport and credential | A Unix socket in a `0700` directory (macOS, Linux; the Windows named pipe is #1051) with a per-launch credential for a local serve, or `https://` to a remote one (decision D6; the client's HTTPS transport is in, #1071, and the desktop does not use it yet) | TCP to a serve the owner exposes, with a bearer token or HTTP Basic (`--auth basic`) | Identity and authentication is an allowed difference (table at the top). The routes are the same on every transport; the desktop adds no route only it uses. |
| Starting and stopping the server | Attaches to a matching local serve or starts one as a child; "Quit completely" stops it (owner decisions D3, #1029) | Never; the server is already running on the owner's machine | A phone cannot host the owner's workspace. Serve itself is the same process either way. |
| Choosing a folder with the operating system's dialog | Yes, in the desktop process | No dialog; a folder is one the server already allows | The dialog is a window on the client's own machine. The server only checks that a folder lies inside its workspace (`jail_session_cwd`), so a client can never name one outside it. |
| A file panel that reads the workspace folder directly (`@file`, a file tree) | Only if the desktop is on the same machine as the server, and then read-only display | No | Serve has no file listing, search or read route on purpose (the agent's file tools are jailed to the workspace, and every write goes through the approval gate). A client that reads the folder itself is the owner's own process on the owner's own files and does not go through the jail or the gate, so it must never write there; every write stays an approved tool call. A remote desktop and a phone have no such access. Exposing the workspace tree as a route would be an owner decision (#1042), not part of this row. |
| Push notification of a pending approval | None from tole; the desktop shows the approvals queue while it is open | The app owns its push channel (ntfy, UnifiedPush or FCM) | There is no push endpoint in tole by design (threat model); webhook delivery (#911) is how a gateway is told. |
| Owner actions that are not serve routes | Local only; the desktop shows them but a token holder cannot do them | Not available | See the next section; the rows there hold for both apps. |

## Owner actions that are not serve routes

`tole serve` is also the interface of the desktop and of mobile clients (#1042), so every read a person needs and
every action that only spends the owner's own budget is a route. What changes who is trusted or what is allowed
stays with the owner at a terminal, and has no route on purpose. Each row is a decision of the owner (desktop
design, section 0) or a design rule, not a gap:

| Action | Where it lives | Why it has no serve route |
|---|---|---|
| Write the user config or a profile | the owner's editor, `tole config` | A profile carries the allow list and the secret grants. A token holder must not widen them (design rule: authority is the owner's file). |
| Approve, revoke or re-approve a skill or a connected tool (`tole skills approve`, `tole plugin approve`) | `tole skills`, `tole plugin` at a terminal | Trust approval is never a serve route; whether the desktop may approve at all is the owner's pending decision (#1034). Serve only reads the trust state. |
| Change the allow list | the owner's config and `--allow` | An approval answers one call; the standing allow list is configuration. |
| Create or edit a cron job | `tole cron create`, `tole cron edit` | A job carries a prompt, an allow list and, for a script job, a command run with the owner's authority. Stays local-only unless the owner decides otherwise (#1042). |
| Apply a template pack (#1394) | `tole pack apply FILE` at a terminal (`tole pack list` reads only and stays open; `apply --dry-run` is owner-only too) | It writes a profile into the user config, skill files and cron jobs: authority is the owner's file. `apply` refuses under an agent session (#684), saves every job paused, writes every skill unapproved and sets no `allow`. Approving a skill (`tole skills approve`) is the owner's separate decision and not a serve route. Enabling is NOT terminal-only: a pack job is saved by the CLI, so `POST /cron/jobs/{id}/resume` (and the desktop Automations page) unpauses it for a serve token holder, like any `created_by = cli` job (`docs/mobile-control.md`); the pack's safety rests on the missing `allow` and the skill approval, not on the pause. |
| Choose a folder with the operating system's dialog | the desktop process | It is a window on the client's machine; the server only checks that a folder is inside its workspace. |
| Sidebar width, collapsed folder groups and the last section (#1376) | the desktop process, in a small file of the app's own config directory (the model holds the value, the clamp and the reducer; the file is not written yet) | View preferences of one window on one machine. They are not a serve route, are not in the session or the user config, and change nothing a session can do; mobile has its own. |
| Create, list or revoke a device token (#1320) | `tole serve token add\|list\|revoke` at a terminal | Minting or revoking a credential is the owner's decision; a token holder, a model or a desktop must not widen its own scope or mint another. `add` and `revoke` refuse under an agent session (#684). The token store is `tole serve`'s own state, so no other face has a copy of it. |
| Set or remove the AI service key (#1037) | the desktop process: the OS keychain, and the environment of the `tole serve` it starts (`TOLE_API_KEY`, `TOLE_BASE_URL`, `TOLE_MODEL`) | The provider key is how the serve spends the owner's money, and a token holder must not read, replace or remove it: it is configuration, the owner's, not a route (design rule: authority is the owner's file). The desktop is the owner's own process and the parent of the serve it supervises, so it supplies the environment when it starts that serve; a client that did not start the serve (mobile, a remote desktop) cannot, and a key exported in the shell that started the desktop is inherited as before. `GET /models` reads the model the serve was started with and nothing of the key. |
| Read the workspace folder from the client (a file panel) | the desktop process, on the same machine as the server | Serve has no file route on purpose. A client that reads the folder itself does not go through the file tools' jail or the approval gate for writes, so it is display only and never writes; mobile and a remote desktop cannot do it. |

## Adding or changing a face capability

1. Put the capability in the shared assembly (`session::assemble`, `tool_roster`,
   `turn_runner`), not in one face's code.
2. If it must differ per face, make it a named `FacePolicy` field with the
   reason, and a row here.
3. Run `cargo test -p tole-cli --test face_parity`: it tells you which row is
   missing or stale.

See also: [docs/epics.md](epics.md) (epic #941), [docs/mobile-control.md](mobile-control.md)
(the `serve` surface), [docs/threat-model.md](threat-model.md).
