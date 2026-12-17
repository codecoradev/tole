# Editor agent (`tole acp`)

Status: **shipped** (#95 host, #176 model and approval pickers, #178 cancel,
#195/#319 model list probe, #559 image blocks, #946 owner MCP servers, #1479
effort selector). `tole acp` speaks the Agent Client Protocol (ACP) over stdio:
an editor such as Zed spawns it and drives durable tole sessions through it.
Sibling of the [TUI](tui.md); which capabilities each face has, and which
differences are policy, is in [faces.md](faces.md) ("ACP and the TUI are local
hosts").

- One process, many sessions: each `session/new` or `session/load` opens one
  session, and up to 256 can be open at once (an idle one is evicted from
  memory when the map is full; its file stays).
- Protocol messages are line-delimited JSON-RPC on stdout; every diagnostic goes
  to stderr. Nothing else may write to stdout, so never wrap `tole acp` in a
  script that prints to it.
- The human in the editor is the approver: a Write or Destructive tool call
  becomes a `session/request_permission` request. There is no token and no
  network listener (`authMethods` is empty); the editor trusts the process it
  spawned and the process trusts its parent. Remote use belongs to
  [`tole serve`](faces.md).

## Connect an editor

Any ACP client runs `tole acp` as a subprocess. Provider settings are the usual
ones (`TOLE_BASE_URL`, `TOLE_API_KEY`, `TOLE_MODEL`, see the README
"Configuration"); a session turn without them fails with `missing provider
config`. Check them first with `tole doctor`.

Zed (Agent Panel, a custom external agent; keys as in Zed's `agent_servers`
setting, check Zed's current docs for the exact shape):

```json
{
  "agent_servers": {
    "tole": {
      "type": "custom",
      "command": "tole",
      "args": ["acp"],
      "env": { "TOLE_MODELS": "model-a,model-b" }
    }
  }
}
```

The editor picks the working directory per session (`cwd` of `session/new`);
tole jails the file and shell tools to it. The `--workspace` flag is accepted
but each session's jail is that `cwd`. Flags of `tole acp`:

| Flag | Effect |
|---|---|
| `--allow <pattern>` (repeatable) | pre-authorize Write tools, as `run --allow` |
| `--yes` | start every session with `approval = auto`; Destructive still prompts |
| `--memory uteke` | the memory loop (`TOLE_MEMORY`) |
| `--plan-mode` | read-only tools for every session (not switchable per session) |
| `--on-turnend <cmd>` | stop gate on the final message (`on_turnend` in config) |
| `--skill`, `--no-skills`, `--mcp-server` | the owner's skills and MCP servers, read once at start-up (#945, #946) |
| `-s`, `--sessions-dir <dir>` | move session storage (default `<cwd>/.tole/sessions`) |

Refused loudly instead of ignored:

- `--no-config`, `--on-pretool` and `--on-posttool` always (the owner's user
  config always applies, and approvals happen in the editor).
- `--sandbox <profile>` always: it only selects a profile and is never accepted
  in an unattended run.
- `--no-sandbox` only when the configured `[sandbox]` mode is `optional` or
  `required`; with the sandbox `off` it is a no-op.

MCP servers named by a client's `mcpServers` parameter are never attached; only
the owner's list is (`--mcp-server` or `mcp_server` in the user config). A
project config's `mcp_server` or `skill` is refused.

## Methods

`tole acp` handles `initialize`, `session/new`, `session/load`,
`session/prompt`, `session/set_config_option` and the `session/cancel`
notification. A request for any other method gets an error
(`method not supported: <name>`). Fork, tree, compact, name and missions are
not ACP methods here by policy; an editor has its own history UI and
[`tole serve`](faces.md) has the routes.

`initialize` answers protocol version 1, `agentInfo.name = "tole"`, `loadSession:
true` and `promptCapabilities`: `image` true (ACP `image` blocks are saved and
referenced like a CLI `data:` URL; the declared MIME type is not trusted, the
`uri` is never read) when a spill directory exists, `audio` and
`embeddedContext` false. Other content block types are ignored.

During a prompt the editor receives these `session/update` notifications:
`agent_message_chunk` (answer text, streamed as it arrives, or one chunk at
the end of the turn when the provider does not stream), `agent_thought_chunk`
(reasoning), `tool_call` and `tool_call_update` (a card per tool with an ACP
`kind`, a bounded output preview and `completed` or `failed`), and `plan` (the
model's `update_plan` list, replaced whole each time). The `session/prompt` result carries
`stopReason`:
`end_turn`, `max_tokens` (budget), `cancelled`, `refusal` (provider failure,
stop gate, loop, unknown tool, or a permission request that was rejected or
denied) or `detached`. A stopped turn adds the typed
problem in `_meta.tole.problem` (`kind`, `subject`, `retryable`, `detail`,
`failure_kind` for provider faults, #1023); `stopReason` itself stays the
fixed ACP enum. Error replies are redacted and cut like the serve ones (#1314).

## Sessions and restarts

A session is an ordinary tole session: an append-only JSONL file
`<cwd>/.tole/sessions/acp-<time>-<n>-<pid>.jsonl`, the same format as `chat`.
`tole sessions` and `tole sessions --all` list it (the global index records
the face), and `tole resume <id>` continues it from its project directory.

Durability is what lets an editor restart:

1. The editor keeps the `sessionId` it got from `session/new`.
2. After a restart it starts a fresh `tole acp` and calls `session/load` with
   that `sessionId` and the same `cwd`. tole replays the file and the session
   continues where it stopped. The old process must be gone first (it holds
   the session's writer lock). tole does not re-send the history as `session/update`s; the editor
   shows its own copy.
3. A `sessionId` must be a valid session id (no path separators); a loaded id
   that has no file in that `cwd`'s session directory is an error
   (`loading session: ...`).

What survives a reload and what does not:

| State | Survives `session/load` in a new process |
|---|---|
| transcript, tool results, plan | yes (the log) |
| picked model (`fact/model`) | yes |
| picked effort (`fact/reasoning_effort`) | yes |
| `approval` selector (`ask` / `auto`) | no: back to the start-up flags |
| `allow_always` grants | no: session and process only |

A turn runs on its own thread, so the reader stays live for permission
answers, cancels and config changes. A second prompt, a `session/load` or a
model change on a session that is mid-turn is refused with `session is busy
running a turn`.

## Pickers (`configOptions`)

`session/new` and `session/load` answer with `configOptions`, and
`session/set_config_option` (`sessionId`, `configId`, `value`) answers with the
complete, current set. Three `select` options:

| `configId` | Category | Values | Persisted |
|---|---|---|---|
| `approval` | `mode` | `ask`, `auto` | no (process lifetime) |
| `model` | `model` | the advertised model list | yes, `fact/model` |
| `effort` | `thought_level` | `unset`, `minimal`, `low`, `medium`, `high` | yes, `fact/reasoning_effort` |

**Model list.** The `model` option exists only when there is a list. Its source,
in order (#176, #195, #319):

1. `TOLE_MODELS`, comma-separated ids (trimmed, de-duplicated, order kept). Used
   as is, no network. Read once at start-up.
2. Otherwise the provider's `GET /models`, probed lazily on the first
   `session/new`, `session/load` or `session/set_config_option` (any option,
   an `approval` flip included), so spawning the agent stays instant. The HTTP
   call times out after 3 seconds and the wait for it is bounded at 5; a
   success is cached for the life of the process, a failure (error, empty
   list, timeout) for 30 seconds, so a hanging gateway costs one short stall
   per 30 seconds and a recovered one is picked up without a restart. The
   probe never runs under the session-map lock.
3. With neither, no `model` picker is advertised. A failed or empty probe
   prints a stderr line that says to set `TOLE_MODELS`; with no provider
   configured there is nothing to probe and nothing is printed.

The current model is the session's `fact/model`, else `TOLE_MODEL` /
`OPENAI_MODEL`, else the config `model`, else the first listed entry. A current
model that is not in the list is prepended so the picker can show it. A value
outside the advertised list is refused (`unknown model value`).

**Approval.** `ask` asks before every Write call; `auto` is the per-session
`--yes`: Write calls run without a request, Destructive calls still ask. A
deny pattern (an `--allow` entry starting with `!`) still denies a Write call without a request and
wins over `auto`. A flip takes effect at the very next approval check, even
mid-turn.

**Effort.** The knob over the process-wide `--effort` / `TOLE_REASONING_EFFORT` /
config `reasoning_effort` (#457, #1479). It writes the same `fact/reasoning_effort`
register as `/thinking` in the [TUI](tui.md), so a choice made in either face
carries over. `unset` clears the override: the session returns to the process
default, and when there is none nothing is sent (provider default). The
selector is always advertised; its initial value is the register, else the
process default, else `unset`.

`model` and `effort` need the session's storage lock, which a running turn
holds, so they are refused mid-turn (`session is busy running a turn`) and take
effect on the next turn. `approval` is a flag flip and is honored at any time.

## Permission requests and `allow_always`

A Write call that no `--allow` pattern, `approval = auto` or earlier grant
covers is sent as `session/request_permission`; a Destructive call always is,
whatever the patterns, `auto` or grants say. A deny pattern denies a Write call
without any request and wins over `--yes` and `auto`. The `title` is the
one-line action summary (what the call does and its effect, #1041), built from
code facts, with model- and file-derived text sanitized; the call's full input
is in `rawInput`.

| Risk | Options offered |
|---|---|
| Write | Allow (`allow_once`), Always allow (`allow_always`), Reject (`reject_once`) |
| Destructive | Allow, Reject only |

`allow_always` adds that exact tool name to the session's allow list, so later
calls of it in this session run without a request. It is not written to disk
and not to the config. A Destructive call never gets the option and is never
remembered, even if a client echoes it: it is honored once. (Destructive is
structurally not allowlistable on every face.) Anything that is not a clear
allow is a deny: a reject, an error reply, a malformed reply, a dead pipe, or no
answer within 10 minutes.

## Cancellation

`session/cancel` is a notification with the `sessionId` (#178). It sets the
session's cancel token, which the turn observes at its checkpoints:

- A provider call in flight is interrupted (checked every 100 ms) and the turn
  settles `stopReason: "cancelled"`, a normal durable turn end. The same session
  takes the next prompt.
- A pending permission request unwinds within about a second and is denied
  (fail closed), and the turn still settles `cancelled`, not `refusal`.
- A tool call already running is not interrupted, as the spec allows; the turn
  stops after it settles.
- A cancel before any prompt, or for an unknown session, does nothing.

When the editor closes the pipe, tole exits and ends the delegated child agents
its sessions started.

## Troubleshooting

Run `tole acp` yourself in a terminal and type JSON-RPC lines, or watch the
editor's ACP log; stderr shows tole's own messages.

| Symptom | Cause and fix |
|---|---|
| no model picker | no `TOLE_MODELS` and either no provider is configured (silent) or the `/models` probe failed or returned nothing (stderr says which); set `TOLE_MODELS` |
| picker shows the models late or not at all | the probe times out after 3 s (wait bounded at 5 s) and a failure is remembered 30 s; set `TOLE_MODELS` to skip it |
| `missing provider config` | set `TOLE_BASE_URL`, `TOLE_API_KEY`, `TOLE_MODEL`; check with `tole doctor` |
| `session is busy running a turn` | a model or effort change, a load or a prompt hit a running turn; send `session/cancel` or wait |
| `session became busy while opening` | a prompt started while a load was opening; retry |
| `session map at capacity and all sessions busy` | 256 sessions all mid-turn (there is no close method); wait for a turn to end or send `session/cancel`. An idle session that was evicted needs a fresh `session/load` |
| `loading session: ...` | no such session file under this `cwd` (or `--sessions-dir`); load with the `cwd` the session was created with |
| load fails, lock held | the previous `tole acp` for that session is still running |
| `session: invalid sessionId` | the id has characters a session id may not have |
| every write is refused | permission requests are not answered (an editor without permission UI) or are rejected; use `--allow`, `--yes` or the `approval` selector |
| `unknown model value`, `unknown effort value` | the value is not in the advertised list |
| refused at start-up | `--no-config`, `--on-pretool`, `--on-posttool` and `--sandbox` always; `--no-sandbox` when the sandbox mode is not `off`; a project config's `skill` or `mcp_server` |
| editor shows garbage or hangs | something other than tole wrote to stdout; the wrapper must not print |

Tests: `crates/tole-cli/tests/acp_handshake.rs`, `acp_session_cancel.rs`,
`acp_problem.rs`, `acp_approval_title.rs`, `acp_approval/` and
`acp_config_options/` drive the real binary against a mock provider.
