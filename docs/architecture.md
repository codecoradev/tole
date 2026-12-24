# tole — Architecture Document

> Status: Ground truth Phase 1–2. Written in English, technical terms kept as-is.
> Crate layout: `crates/tole-core` (pure lib) + `crates/tole-cli` (thin host bin). Future: `tole-ffi`.

## 1. Design Principles

1. **Durability first** — all state that determines agent behavior must survive a crash. The session file (JSONL, default) is the single source of truth.
2. **Write-once** — the conversation tree is append-only & immutable. No entry update/delete; corrections = new entries.
3. **Pure core** — `tole-core` performs no interactive I/O (stdin/stdout/CLI). Embeddable via CLI, Corin (Tauri), or `flutter_rust_bridge` FFI.
4. **Portable Phase 1–2** — no *nix-only dependencies. Cross-build CI (aarch64-apple-ios / aarch64-linux-android compile checks) landed 2026-09-18 (#82).

## 2. Crate Layout & Dependencies

```mermaid
graph TD
    subgraph Hosts (tole-cli bin)
        CLI["run / chat / resume<br/>(y/N prompt, config)"]
        MCP["tole mcp<br/>(MCP server over stdio)"]
        ACP["tole acp<br/>(ACP agent over stdio)"]
        SERVE["tole serve<br/>(REST + MCP-over-HTTP daemon)"]
    end
    HOSTLIB["tole-cli lib<br/>(approver, session_host,<br/>session_tools, tools)"]
    CORE["tole-core<br/>(pure platform-agnostic lib)"]
    DB[("JSONL<br/>session file (append-only)")]
    CLI --> HOSTLIB
    MCP --> HOSTLIB
    ACP --> HOSTLIB
    SERVE --> HOSTLIB
    HOSTLIB -->|depends on| CORE
    CORE -->|append / replay| DB
```

- **tole-core** — platform-agnostic library. No stdin/stdout/CLI assumptions. All host interactions (approval prompt, output streaming) go through trait boundaries (`Approver`, etc.).
- **tole-cli** — one binary, five user-facing faces: four of them share the `session_host` machinery (durable JSONL session open/turn, busy-serialization, id validation): the CLI (`run`/`chat`/`resume`, interactive y/N approver), `tole mcp` (tool server; allowlist approver, Destructive structurally absent), `tole acp` (editor agent, guide in `docs/acp.md`; approvals become `session/request_permission` with an `allow_always` per-session grant, approval + `TOLE_MODELS` model pickers via ACP config options #176), and `tole serve` (token-authenticated REST daemon; `--transport mcp` serves multi-session MCP over Streamable HTTP — one connection, N sessions routed by `session_id`; `mcp-http` is a default feature since #168). Both server faces expose cooperative cancellation (#178): REST `POST /sessions/{id}/cancel`, the multi-session MCP `tole_session_cancel` tool, and ACP `session/cancel` — the in-flight turn observes the token at checkpoints and settles `stopReason: "cancelled"`; un-cancellable work may be ignored per the ACP/MCP specs. The fifth face, the terminal UI (bare `tole` on a TTY), is hosted by tole-cli behind the default `tui` feature but lives in the crate below.
- **tole-tui** — the pi-style inline terminal UI (ratatui + crossterm; scrollback kept, no alternate screen). Presentation + event loop only, depends on tole-core (never tole-cli, which would be a crate cycle); tole-cli supplies config/provider/storage/approver through the `TuiHost` interface. Skeleton today (launch/quit/restore, #459); the MVP transcript/editor/footer lands via #460. See `docs/tui.md` (its ACP sibling: `docs/acp.md`).
- **tole-client** — typed blocking client of the `tole serve` protocol (#1040): request/response types, a `Transport` trait (plain HTTP over TCP; HTTPS over TCP with rustls (`ring`), the certificate always verified, for a `tole serve` behind a TLS reverse proxy, #1071; and on macOS and Linux HTTP over the Unix socket of `tole serve --socket`, #1067), and an incremental SSE reader that reconnects with `after=<seq>`. A JSON Schema of its wire and event types is committed (`crates/tole-client/schema/`, regenerated and checked by `scripts/client-schema.sh`, #1068). Depends on tole-core for `Entry` only (never tole-cli or tole-tui), holds no agent logic; the graphical clients are its consumers.
- **tole-ffi** (future) — FFI binding for embedding in Corin / Flutter.

### Crate kinds (#1250)

Every crate declares a kind in `[package.metadata.tole]` and `scripts/arch-check.sh` checks the crate graph against the dependency matrix of the CodeCora modular + thin-UI standard (rules L1 to L3). It runs in CI as a step of the `Check` job. The module layering inside `tole-core` and `tole-cli` is a separate test (#752, above); this is the crate level over it, and it adds no crate (the published crates stay three, by the #752 decision).

| Crate | Kind | May depend on (normal dependencies, workspace crates) |
|-------|------|------------------------------------------------------|
| `tole-core` | core | core (nothing else in the workspace) |
| `tole-client` | integration | core, engine |
| `tole-tui` | ui | core, app, ui |
| `tole-desktop-model` | app | core, engine, integration, os, feature |
| `tole-desktop` | bin | everything (until the headless core and the renderer are separate crates, #1241) |
| `tole-cli` | bin | everything |

A UI toolkit package (`crossterm`, `ratatui`, `gpui*`, `zed*`) is a normal dependency of `ui`, `feature-ui` and `bin` crates only. Build and dev dependencies are not checked (test and build wiring). `tole-core` is the kernel crate: its engine-level modules (delegation, discussion, MCP, web, skills) are one crate by decision (#752) and are kept apart by the layering test, not by the matrix. The desktop crates keep their stricter script, `scripts/desktop-check.sh`. A new crate declares its kind in its first commit; the full vocabulary is core, engine, integration, os, feature, app, ffi, ui, feature-ui, bin and tool (`scripts/arch-lint.py`).

### File and crate size (#1251)

`scripts/arch-check.sh size` applies rule D1 of the same standard to every workspace crate: a `.rs` file (under `src/`, `tests/`, `examples/`, `benches/`, and `build.rs`) has at most 500 lines, and the `src/` of a crate at most 50,000 (the cap the desktop crates already have). The violations of the first run (138 files, and the `src/` of `tole-core` and `tole-cli`) are in `scripts/arch-size-allow.txt`, which has shrunk since as files were split, and that list **can only go down** (the one-time raises the owner approved are recorded in the header of the list): a file or crate over its cap and not listed fails the check; an entry smaller or larger than the measured size fails (stale, or grown past its entry); an entry within its cap fails (remove it); `--init` writes the first list once and refuses to run when it exists. There is no mode that adds an entry: split the file (one subsystem per pull request, pure moves, the #752 rules) and lower or remove its entry in the same PR. A file that cannot be measured (unreadable, not UTF-8, a link to nothing) or a crate with no source is exit 2, never a pass. The desktop crates keep `scripts/desktop-check.sh`, which this check does not weaken.

### Portable crates and targets (#1254)

Rules M3 and L5 of the same standard, proved in CI (measured 2026-11-26 at the commit of this change unless a row says otherwise):

| Crate | Compiles for | Not for | Proved by |
|-------|--------------|---------|-----------|
| `tole-core` (`--no-default-features`) | Linux, macOS, Windows, `aarch64-apple-ios`, `aarch64-linux-android` | `wasm32-unknown-unknown`: `ureq` pulls `getrandom` 0.2 without its `js` feature and `ring` | `Cross-Compile` and `OS Check` jobs of `ci.yml` |
| `tole-cli` | Linux, macOS, Windows (a host binary) | not planned: mobile, wasm | `OS Check` |
| `tole-tui` | Linux, macOS, Windows | not planned: mobile, wasm (a terminal UI) | `OS Check` |
| `tole-client` | Linux, macOS, Windows | `wasm32-unknown-unknown`: its `tole-core` dependency (and its own `rustls`) pulls `getrandom` and `ring`; fixing it needs the wire types split from `tole-core` (#1071) | `OS Check` |
| `tole-desktop-model` | everything above and `wasm32-unknown-unknown` (no dependencies) | | `Desktop` workflow: `cargo check -p tole-desktop-model --target wasm32-unknown-unknown` |
| `tole-desktop` | Linux, macOS, Windows with the `gpui` feature | not planned: wasm | `Desktop` workflow window builds |

Each Cargo feature also builds alone. The `Features alone` jobs of `ci.yml` run `cargo check --no-default-features` for `tole-core` (`shell-tools`, `mcp`, `mcp-http`) and `tole-cli` (`shell-tools`, `mcp`, `mcp-http`, `tui`, `web-builtin`, `replay`) with each feature alone and with none, with warnings as errors, in parallel with the longest path. A new feature goes into the matrix of that job in the same PR. A crate that must stay portable to a new target gets a check step for it in the workflow that owns it; a crate that becomes portable is moved in this table in the same PR.

### Licence gate (#1253)

Rule D2 of the same standard: everything tole ships passes `cargo deny check licenses bans sources`, configured in `deny.toml` and run by the `Licences, bans and sources` job of `.github/workflows/security.yml` with a pinned cargo-deny release binary (version and sha256 in the workflow; no third-party action). The policy covers every feature of every workspace member (the desktop's optional GPUI stack included) and every target. `licenses` holds the owner-approved allowlist; a licence outside it is a named per-crate `exceptions` entry with a comment (MPL-2.0 is weak copyleft and only for dependencies), so a new dependency under such a licence fails until the owner extends the list. `bans` rejects OpenSSL and aws-lc (tole's TLS is rustls with `ring`), `sources` allows only the crates.io index and no git dependency. Advisories and yanked crates stay with `cargo audit`. The npm dependencies of the future React views have their own allowlist (#1243); tole ships no model weights.

### `unsafe` (#1252)

`unsafe_code = "deny"` is set once for the whole workspace (`[workspace.lints.rust]` in the root `Cargo.toml`, inherited by every crate with `[lints] workspace = true`), so an `unsafe` block, fn, impl or attribute (`#[no_mangle]`) is a compile error wherever a module has not opted in (rule D4 of the same standard). An opt-in is one `#[allow(unsafe_code)]` on a named module or function that wraps the FFI (libc: `getpwuid_r`, `prctl`, `flock`, `kill`, `openat`, sysctl probes, the desktop supervisor), with a `// SAFETY:` comment; test helpers (`mkfifo`, `pre_exec`, `setuid` in a fixture) opt in on the test function or module. The files that hold an opt-in are listed in `AGENTS.md` section 6, and `scripts/arch-check.sh unsafe` (part of `all`, run in CI) keeps the list equal to the code: a file with an opt-in that is not listed, a listed file without one, a site without a `SAFETY:` comment on it or within 3 lines, and a crate without `[lints] workspace = true` all exit 1. `tole-tui` and `tole-desktop-model` have no opt-in, and `tole-core` built with `--no-default-features` keeps the same rule for embedders. A change in the opt-in list is a review signal: it is the whole `unsafe` surface of the repository.

### Cora scope (#1249)

`scripts/arch-check.sh cora` keeps the files of the scoped `index-breaking-change` entry of `.cora.yaml` binary-only: the parsed document (PyYAML) is held to whitelists (only the known top-level keys, `ignore.files` and `review.exclude` only lock-file, target, docs, `crates/*/tests` and generated client schema globs (`ignore.files` alone also `crates/*/src/**/*_tests.rs`), plain `ignore.rules` strings that are no pattern, no part of the rule id or finding text and none of their words), may name the rule only in that entry, and rustc's own dep-info after `cargo check --workspace --lib --bins --offline` must list each file for a bin target and for no workspace lib target. It runs as part of `all` in the `Check` job; it is a tripwire, not a proof, and the residuals (feature- and platform-gated modules, build-script output, cora's own matching) are in CONTRIBUTING, "Cora Workflow".

## 3. Module Responsibility

| Module | File | Responsibility |
|---|---|---|
| Durable storage | (session file) | JSONL single file per session (default, industry pattern — Claude Code/Codex/pi); append-only commits; optional SQLite backend behind same `Storage` trait (feature-gated) |
| Conversation tree | `entry.rs` | Append-only, immutable entries (user/assistant/tool/final). Write-once; safe to replay |
| Registers | `register.rs` | Namespaced mutable cells: `lane`, `op`, `pending`, `fact`. The namespace determines lifecycle & cleanup semantics |
| State machine | `state.rs` | Program counter + seq CAS for atomic transitions; guarantees no double-advance / lost transitions |
| Tools | `tool.rs` | `Tool` trait with `Risk` tiers: `ReadOnly` / `Write` / `Destructive`; registry & dispatch |
| Approval | `approval.rs` | `Approver` trait; impls `AllowlistApprover` (config-driven, lives in core) + `InteractiveApprover` (y/N prompt — in the **host**, not core) |
| Provider | `provider.rs` | Thin `Provider` trait (LLM call abstraction). Phase 1: hand-rolled impl. Phase 2: evaluate `rig` (MIT) — if adopted, wrapped inside this single module boundary only |
| Session/orchestrator | `turn.rs` | Single-threaded turn loop; coordinates the state machine, effect sandwich, tool dispatch; loop/budget guards, stop gates |
| Hooks | `hooks.rs` | Opt-in process hooks (`--on-pretool`/`--on-posttool` deny-only; `--on-turnend` stop gates, 3-denial cap) |
| Memory loop | `memory.rs` | Host-initiated uteke recall injection + settle-summary store (`--memory uteke` / `TOLE_MEMORY`), decision typing |
| Skills | `skills.rs` | SKILL.md parsing/loading (`--skill`, discovery, the `load_skill` tool) |
| Registry MCP view | `mcp_server.rs` | `RegistryServer`: serves the registry over MCP incl. multi-session `session_id` routing + the 2+ session ambiguity refusal |
| Session host | `tole-cli: session_host.rs` | Shared open/turn machinery for acp/serve/mcp sessions: per-session jail + approver, busy-flag serialization, `--sessions-dir` override |
| Ecosystem tools | `cora_search.rs`, `uteke.rs`, `verify_package.rs`, `git.rs`, `gh.rs`, `jobs.rs`, `run_command.rs` | Probe-gated integrations (missing binary ⇒ warning, no phantom tool), argv-validated git/gh, detached jobs, registry pre-install checks |

**uteke room ids.** `uteke_recall` and `uteke_document` accept the legacy room charset (`[a-zA-Z0-9-_]`, no leading hyphen) and uteke 0.24's `category:title` convention (lowercase, exactly one colon, at most 64 characters, e.g. `project:qa-check`), through one shared validator in `uteke.rs`. The built-in `repo-*`, `profile-*` and `agent-*` rooms keep their current names; migrating them is a follow-up, and uteke room aliases keep the old ids working after a rename.

### Layering (#752)

The modules of `tole-core` are grouped into three levels, and an import may only point down or sideways, never up:

| Level | Holds |
|-------|-------|
| kernel | session model (`entry`, `register`, `state`, `machine`), `storage`, `paths`, `secrets`, `sensitive`, provider seam and wire types, `ledger`, `approval`, `tool`, `turn` |
| engines | delegation, discussion, `router`, `advisor`, skills and curator, `web`, MCP client, `agents`, shell and vcs tools |
| faces | serve-side modules that only a host's serve surface uses (`mcp_server`, `update_check`) |

`crates/tole-core/tests/layering.rs` scans `src/**/*.rs` for `crate::<module>` paths and fails when a lower level imports a higher one, printing the offending edges. Known violations sit in its `BASELINE` list, each with a reason; the baseline may only shrink (a test fails when an entry stops being a violation). **New violations are not allowed**: fix the dependency instead of extending the baseline. A new top-level module must be added to one of the level lists. Paths generated by macros are not visible to the scan. Run it with `cargo test -p tole-core --test layering`.

`tole-cli` has the same test (`crates/tole-cli/tests/layering.rs`, `cargo test -p tole-cli --test layering`): its levels are kernel (`config` and trust, profiles, routing, hooks and small leaf helpers), engines (delegation, discussion, skills, cron, tool roster, turn runner, session host, plugin gate) and faces (diagnostics, hook commands). It scans the library modules declared in `lib.rs`; the binary-only modules (`acp`, `mcp_http`, `mission`, `serve`, `setup`, `upgrade`) are faces and are not scanned. Its baseline is empty.

## 4. Data Model — Storage Backends

**Default: one JSONL file per session (`<session-id>.jsonl`)** — following the pattern proven by Claude Code, Codex (rollout files), and pi (JSONL backend). Optional SQLite backend lives behind the same `Storage` trait for query-heavy consumers.

**Why JSONL as default (industry pattern):**
- Append-only, O(1) per commit — no WAL, no lock management, no `BEGIN IMMEDIATE` discipline
- Crash safety: a torn final line is discarded whole; process-crash durability per resolved commit
- Sync contract (#483): every commit is flushed and `fdatasync`ed before it returns, except commits built with `Commit::defer_sync()`, which are written and flushed but ride the next durable commit's `fdatasync` (it persists every earlier appended byte). The turn loop defers only the usage row, the `Planning → ToolCall` hop, `wrote_this_turn` and the tool settlement; each is always followed by a durable commit (intent `begin`, `finish`, final answer, or error) before any effect runs, the next provider call starts, or the turn returns. Result: 2 syncs per tool step (intent, finish) and 1 for a final answer, down from ~4.8 (`crates/tole-core/tests/fsync_budget.rs` counts them). What a power cut can now lose: the deferred lines of the one in-flight step, i.e. the same states a crash inside the effect window already produces (pending intent → `resume` replays by its recorded safety). A process crash (SIGKILL) loses nothing: every line is in the page cache after `flush`.
- One file per session → corruption isolated, deletion = unlink, trivially debuggable (`cat`/`grep`/`jq`)
- The file is a **replay recipe**, not the state: open replays lines into in-memory maps; all queries run in RAM
- Write history is audit-friendly; compaction (rewrite via temp file + atomic rename) is optional and only when dead-bytes ratio crosses a threshold

**Line format (one physical line per commit; array line groups one transaction):**

```jsonl
{"v":1,"kind":"header","id":"<session-id>","storageVersion":1,"createdAt":...,"cwd":"..."}
[{"kind":"entry","seq":101,"timestamp":...,"id":"e_50","parentId":"e_41","type":"message","payload":{...}},
 {"kind":"register","op":"set","seq":102,"namespace":"op.state","key":"op_9","value":{...}},
 {"kind":"register","op":"set","seq":103,"namespace":"lane.leaf","key":"main","value":"e_50"}]
{"kind":"usage","seq":110,"id":"u_7","entryId":"e_51","usage":{...}}
{"kind":"register","op":"delete","seq":131,"namespace":"op.state","key":"op_9"}
```

**Logical model (identical across backends):**

| Form | Nature |
|---|---|
| `entries` | **Append-only, immutable** conversation tree: `id`, `parentId`, `seq`, `kind`, `payload`, `timestamp` |
| `registers` | Namespaced mutable cells (`lane` / `op` / `pending` / `fact`), overwritten per key on `set`, removed on `delete` |
| `usage` ledger | Append-only cost rows per provider attempt; the provider-reported `usage` object plus, when the provider reports it, a namespaced `tole_wire` = `{system_chars, tools_chars, history_chars, messages}` request-size split (#211), and `tole_model` = `{model, provider}`, what answered the call (#1521, below) |
| `state` | Singleton register: `pc` (program counter), `seq` — transition via CAS on `seq` |

Invariants (all backends):
- On open, lines replay in order; persisted `seq` must be strictly increasing (gaps legal — compaction drops dead lines and gaps are permitted).
- `entries` are never modified or deleted — corrections = append a new entry. Registers are the only mutable state.
- `state.seq` is monotonic; a transition is valid only if `seq == expected`.

**Which model answered (#1521).** The usage row of every answered provider call names it: `"usage":{...,"tole_model":{"model":"<name>","provider":"<host[:port]>"}}`. `model` is the name the answering provider was asked for: after a failover (#209) the reserve's, in a compaction the summary call's, in an advisor row (`"role":"advisor"`) the advisor's; a gateway that maps an alias to another model behind its own API is recorded under the alias. `provider` is the bare host of the base URL (tole has no other name for a provider), never the URL, its userinfo, path or query. Both are redacted with the session's secret set, escaped to one visible line and capped at 120 characters. A name that is not known is left out, never guessed; a call that failed leaves no usage row, and a fork starts without its source's rows. The row stands before the entries the answer produced, so a tool call belongs to the last row before it that is neither a compaction's nor an advisor's. That holds for a ledger as it was written: `Storage::compact()`, which no tole command calls, moves every usage row to the end of the file, and only `entryId` ties a row to its place then. An advisor call that reports no usage leaves no row, so its model is not recorded. The key sits inside the free-form `usage` object like the other `tole_*` keys, so the storage version is unchanged: an older ledger replays without it, and an older build replays, counts and compacts a ledger that has it. An embedder's provider reports it through `Provider::last_model` (default: nothing).

**Session forks (#210).** A fork is a NEW session file: the header carries `forkedFrom: {session, entry}` and the body is the source's lineage up to a settled entry (a final assistant answer), with entry ids and parents kept; the machine rests at `Final`. The source is only read. Because the copied prefix is an ordinary linear transcript, every reader (replay, compaction, todo hydration) is correct per branch with no lineage-aware folding. Usage rows and registers are not copied (the fork starts with a clean ledger). `tole branch <id> [--at <entry>]` creates one; `tole sessions --tree` nests forks under their source. In-file branching (several leaves in one file, lineage-following readers, resume by branch head) is deferred.

**Claude Code import (#381).** `tole import-claude <transcript.jsonl>` (core: `ccimport::import_file`) turns a Claude Code transcript (`~/.claude/projects/*/<id>.jsonl` or `claude -p --output-format stream-json`) into a NEW session `cc-<claude-session-id>`; existing sessions are never touched and a second import of the same session is refused. User prompts and assistant text become `message` entries, `tool_use` blocks `intent` entries (id `cc_<tool_use_id>`, Claude Code's tool name kept as history only, `replay: never`, several calls of one response marked `batch`), `tool_result` blocks `tool_result`/`error` entries under their intent. Thinking blocks, sidechain (subagent) lines and unknown line types are skipped, malformed lines are skipped with a warning. Model, version, branch and first/last timestamps go to the `fact/cc_import` register; the header takes the transcript's `cwd`. The import is cut at the last settled assistant answer (a dangling prompt or open tool call is dropped and reported) so the session rests at `Final` and `tole resume <id> "<prompt>"` continues it. Attaching to a *running* `claude` process is deferred.

**Retention (#1020, decided in part).** Nothing removes or rotates session files today, and `Storage::compact()` drops no entry and has no host caller. What retention can mean under the append-only rule is analysed in [session-retention-design.md](session-retention-design.md), and section 12 there records the decisions: a whole settled session file may be moved intact by an owner command (never a tool, never a deletion by tole); built: a read-only size report (`tole sessions`, `tole doctor`) and the owner command `tole sessions archive` (dry run by default; copy, verify, fsync, then remove, under the writer lock; section 13 there says how it works and what it does not do). No index pointer, compression or image handling.

**Optional SQLite backend** (`feature = "sqlite"`): one `.db` file per session, WAL mode, all writes via `BEGIN IMMEDIATE`; same 3-store schema (entries WITHOUT ROWID + registers + usage_ledger). Chosen only when consumers need indexed queries (e.g. branch index scans); not used by the CLI in v0.

## 5. State Machine

The program counter (`pc`) determines the next step. Transitions are guarded by **seq CAS**: read `(pc, seq)` → compute next → `UPDATE ... WHERE seq = :expected` → if 0 rows affected, retry/abort (race detected).

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Planning: user input (pc advance via CAS)
    Planning --> ToolCall: intent detected
    Planning --> Final: final answer
    ToolCall --> AwaitingApproval: Risk != ReadOnly & not allowlisted
    ToolCall --> Executing: Risk == ReadOnly / approved
    AwaitingApproval --> Executing: approved (y)
    AwaitingApproval --> Planning: denied (N) → append entry, replan
    Executing --> Settling: effect finished
    Executing --> Planning: effect failed → append error entry
    Settling --> Planning: settlement written, pc advance
    Final --> [*]
```

## 6. Effect Sandwich

Every tool execution follows a three-layer pattern — a crash at any point can be recovered deterministically:

1. **Intent commit** — append `pending` entry (intent) + set `pending` register → one atomic commit line. Crash-safe: on resume, a pending entry without settlement → tool is **replay-safe** or considered failed.
2. **Effect execute** — run the tool outside the DB transaction (real-world side effect).
3. **Settlement write** — append result entry (success/error) + clear `pending` register + advance `pc` via CAS.

Per-tool **replay safety** must be declared on the `Tool` trait (idempotent / non-idempotent-with-guard / never-replay).

```mermaid
sequenceDiagram
    participant SM as State machine (state.rs)
    participant DB as Storage (JSONL)
    participant T as Tool (tool.rs)
    participant AP as Approver (approval.rs)

    SM->>DB: 1. Intent commit (one array line)<br/>append pending entry + register pending
    SM->>AP: check Risk tier (ReadOnly/Write/Destructive)
    alt approval required
        AP-->>SM: y (approved) / N (denied)
    end
    SM->>T: 2. Effect execute
    T-->>SM: result / error
    SM->>DB: 3. Settlement write (one array line)<br/>append result entry, clear pending, pc++ (CAS)
```

## 7. Tool & Approval

- `Tool` trait: `name()`, `spec()`, `risk() -> Risk`, `execute(input) -> Output`. `Risk`:
  - `ReadOnly` — may run without approval.
  - `Write` — requires approval unless it matches the allowlist.
  - `Destructive` — always requires interactive approval and is **never allowlisted** (structural invariant: the registry refuses registration without an interactive approver, `AllowlistApprover` denies on sight, and the host prompt ignores `--allow`/`--yes`).
- `Approver` trait: `approve(request) -> Decision`. Impls:
  - `AllowlistApprover` — from config (runs in core, deterministic, testable).
  - `InteractiveApprover` — y/N prompt. **Lives in the host (CLI)**, not in core — core only receives the trait impl via injection.

### Tool-call gate

All three tool-authorization paths — a fresh provider call (`drive`), a crash-replayed intent (`resume_turn`) and the MCP server (`RegistryServer::execute_checked`, `Mode::Fresh`) — share one authorization module, `crates/tole-core/src/gate.rs` (crate-internal; see [GLOSSARY.md](../GLOSSARY.md)). `gate::authorize(registry, name, input, Mode)` is the policy decision point: it reads the tool's risk once, then consults the approver and the opt-in pre-hooks in that order, returning an `Authorized` call or a typed `Denied` (`Approver`, `PreHook`, `UnknownTool`). `Mode::Fresh` gates when risk is not `ReadOnly`; `Mode::Replay { recorded }` gates when the recorded safety is `Guarded` **or** the current risk is not `ReadOnly` (#249).

Soft interrupts (#377) steer a running turn without cancelling it. The session's `CancelToken` also carries a bounded `InterruptQueue` (16 pending, 8 KiB each; blank or oversized text is refused, never truncated). The loop drains it at its one safe point — the tool has settled, the next provider call has not started — and commits each message as a user-role entry marked `interrupt: true` (so it never opens a turn, like the stop-gate feedback) with the attribution in the text, since that is all the provider sees. An interrupt that lands while a provider call is in flight supersedes that output before it takes effect: a final answer yields to any pending interrupt, a not-yet-started tool call only to an `urgent` one. The withdrawn output was never committed (no intent is written), so no `tool_use` can be left without its `tool_result`; a durable `superseded by owner interrupt` error entry records the drop. An interrupt that arrives after a turn's last safe point waits for the next turn's first.

Detach (#217) is the non-aborting sibling of cancel. `CancelToken::detach()` sets a flag separate from the cancel flag; at the loop-top checkpoint (the previous tool has settled and its result is committed) the turn writes a durable `detached` entry and settles `pc=Final` as `TurnOutcome::Detached`, so the session stays prompt-resumable and nothing in flight was aborted. A cancel always outranks a detach. Tools are synchronous, so a running tool finishes first; work that must outlive the turn is a `job_start` job, which (when the host passes a notice queue) pushes a `[tole] background job … finished` notice onto the session's `InterruptQueue` when its process exits. The notice is delivered at the next safe point, i.e. the next turn's first when the session is idle.

Sibling change notices (#380) reuse that queue. Child agents are separate processes, so each tracked child appends its file reads and writes to one shared, owner-only, append-only log (`sibling_watch`, bounded to 4096 tracked paths per watcher) and a watcher folds it: when a sibling WRITES a path this child read or wrote, the host queues one notice (`source: notice`) per stale path, delivered at the next safe point; the path stays quiet until the child reads or writes it again. A notice never withdraws output or supersedes a final answer. Depth-1 siblings only; the parent is not tracked; there is no registry, locking or ownership. The log is a same-user channel between processes that already share the parent's authority, but everything read from it is untrusted text: agent ids must match the agent-id charset, and the path is escaped, bounded and quoted in the model-facing notice, which states it is not an instruction.

The turn loop remains the enforcement point: it maps each `Denied` to the existing durable records and `TurnOutcome`s, and owns the effect sandwich, cancel checkpoints, observer, post-hooks and the `wrote_this_turn` fact. A non-`ReadOnly` `Authorized` carries a `Permit` (private constructor) and `Authorized::execute` is the only way the loop runs a tool, so executing a Write/Destructive tool without passing the gate does not compile inside the crate. The MCP server keeps its own server-mode policy outside the gate (Destructive is refused before the gate is called, approver never consulted); pre-hooks configured on a registry passed to `RegistryServer::new` are enforced by the gate there, though no in-repo server face attaches any. The public `Tool` trait and `ToolRegistry::decide` are unchanged.

## 8. Provider

- Phase 1: thin `Provider` trait (send completion, streaming optional). Minimal hand-rolled implementation.
- Phase 2: evaluate **rig** (MIT). If adopted, all rig usage is wrapped inside a single module boundary (`provider.rs`) so the core's public traits remain unchanged and swapping stays cheap.

## 9. Concurrency Model

- **Single-threaded turn loop.** One session = one execution thread; no concurrent tool execution. A response's read-only tool calls run as a sequential batch ([tool-batches.md](tool-batches.md), #480), and so does a plan update (`todo_write`) sent with them and at most one Write call (#1473).
- SQLite as the serialization point (optional backend): WAL allows concurrent readers (UI/host preview) without blocking the writer. The default JSONL backend serializes naturally (one append at a time; readers tail the file).
- CAS on `state.seq` protects against double-drive **inside one process** only (it compares against the in-memory seq). Across processes the JSONL backend takes an exclusive advisory lock (`File::try_lock`) on a sidecar `<id>.jsonl.lock` for the lifetime of every writable handle: a second writer (CLI `resume` vs a `serve`/ACP/MCP daemon or another terminal) is refused with `session is open for writing by pid N` (the pid is written into the lock file, best effort). The lock lives on a sidecar that is never renamed, so it survives `compact()` (which renames a new file over the live path); it is taken before the torn-tail repair on open, and the OS releases it on crash/SIGKILL. `open_read_only` stays lock-free. Belt and braces: before each append the file length is compared with the last known good length and a mismatch fails with a stale-handle error instead of appending. Advisory only: a process that ignores the lock is caught by the length check, not prevented.

## 10. Error Handling Strategy

- All fallible operations return `Result<T, CoreError>`; error enums centralized per-module with `thiserror`-style (no panics in core).
- **Storage error** → abort the turn, session stays consistent (atomic transactions). No partial writes.
- **Effect error** → append an error entry (settlement), state machine returns to Planning; never panics out of the turn loop.
- **Approval denied** → not an error; append entry + replan.
- **Corrupt/mismatched `STORAGE_VERSION`** → refuse to open with a clear error (no auto-downgrade); migrations are forward-only, run at open.
- The host (CLI) is responsible for displaying errors & exit codes; core never prints.

## 11. Testing Strategy

| Tier | Scope | Examples |
|---|---|---|
| **A — Unit** | State machine & storage | CAS transition (seq race → mismatch), format version check on open, register upsert per namespace, entry append immutability, torn-last-line discard on replay |
| **B — Integration** | Crash-resume | Kill at the three points of the effect sandwich (after intent / during effect / before settlement) → resume produces the settlement exactly once (per tool replay-safety contract). The real-binary SIGKILL loops and what they pin: [crash-resume.md](crash-resume.md) |
| **C — Adversarial** | Malicious input & abuse | Giant tool output, malformed tool args, approval spam, double-drive turn loop, state.seq collision, storage version mismatch, allowlist bypass patterns |

## 12. Phase Rules

- Phase 1–2: **no *nix-only deps** — all crates must build on portable targets (Windows/macOS/Linux). Cross-build CI (iOS/Android compile checks) landed 2026-09-18 (#82); the embedder profile stays green via the CI `cross-compile` job.
- The future `tole-ffi` may only depend on core, and must not contain domain logic.
