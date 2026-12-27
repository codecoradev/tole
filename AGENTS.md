# AGENTS.md

Guidance for AI coding agents working in this repository. Humans: see
[CONTRIBUTING.md](CONTRIBUTING.md) — everything there applies to agents too.
Follows the ecosystem AGENTS.md standard (Gatehouse pattern): repo layout,
branch & merge discipline, pre-commit checks, tooling, cross-session
continuity, infra facts.

## 1. Repo layout

- `crates/tole-core` — platform-agnostic library (state machine, JSONL
  storage, `Tool`/`Approver`/`Storage`/`Provider` traits, tools, provider).
  Published to crates.io; embedders build `--no-default-features`.
- `crates/tole-tui` — inline terminal UI over `tole-core` (presentation and
  event loop). Published to crates.io; `tole-cli` depends on it (default
  `tui` feature).
- `crates/tole-cli` — headless CLI host (the `tole` binary). Published to
  crates.io; during work always run the freshly built
  `./target/release/tole`, never a PATH-resolved one. (From inside a tole
  session this is not possible: the tole binary is refused by its name, by
  a link or hard link to it and by a `#!` line that runs it, path included
  (session guard #684 and `program_path`; only a renamed COPY gets past those,
  and the session marker stops it from the owner-only commands).
  `run_command` runs any other program written as a path, such as
  `./target/release/foo`, when it is an executable file, #1286. Run the
  build from a host shell.)
- `crates/tole-desktop-model` — the desktop's view state, reducers, design
  tokens and string table (#1028). Not published. No GUI toolkit and no tole
  dependency, so the compiler keeps the toolkit out of it.
- `crates/tole-desktop` — the native desktop client (`tole-desktop` binary):
  the `ui` module renders the model; the GPUI toolkit is behind the
  off-by-default `gpui` feature, so `cargo test --workspace` does not build it.
  Not published. A thin client of `tole serve`: its one tole dependency is the
  typed client `tole-client`. It never lists `tole-core`, `tole-tui` or
  `tole-cli` (the session host) among its own dependencies; `tole-core` is in
  its closure only through `tole-client`, `tole-tui` and `tole-cli` nowhere.
  Renderer decision (owner, 2026-11-27, supersedes the 2026-11-25 React on
  GPUIX decision of the closed epic #1241): the desktop goes full native Rune
  (github.com/anomalyco/rune), with this crate's headless parts
  (`adapter`, `driver`, `backend`, `supervisor`, `app`) and
  `tole-desktop-model` as the core. The headless parts are the core of the
  Rune desktop; the shell is drawn in `desktop/ui` (F3, rail, header, sidebar,
  status line, notice; package `tole-rune-ui`, kind ui, depending only on the
  model and the Rune toolkit), while the `ui` module and the
  `gpui` feature are frozen (fixes only) until the Rune parity gate and the
  owner's go; new pages are written model first. The git source
  github.com/anomalyco/rune is allowed in `deny.toml` (owner decision
  2026-12-02, exact `rev` pinned in the manifest; `unknown-git` stays `deny`
  for every other URL); the Rune crates live in a second workspace, `desktop/`
  (own manifest, lockfile and `deny.toml`; owner decision 2026-12-03,
  `docs/desktop-design.md` section 0.3), and the F1 gates are recorded with a proposed go
  with conditions, pending the owner's confirmation; the owner directed F3 to
  start (section 0.4). The size caps (500 lines per file, 60,000
  per crate) and the crate-kind rule apply to `desktop/` by this file;
  `scripts/arch-check.sh desktop` runs them there (no allow-list, not part of
  `all`; the Rune Desktop workflow's linux job calls it).
  `desktop/app` (package `tole-rune-app`, kind bin, binary `tole-desktop-rune`)
  is the live host: the Rune window on the headless app of `crates/tole-desktop`
  (default features, never `gpui`), which it takes by path, so `tole-client`
  and `tole-core` are in `desktop/Cargo.lock` and in its closure but in no
  manifest of `desktop/`; a change to the dependencies of `crates/tole-desktop`,
  `crates/tole-client` or `crates/tole-core` therefore refreshes
  `desktop/Cargo.lock` in the same PR. Its licence consequence (webpki-roots,
  CDLA-Permissive-2.0, through `tole-client`) is one named exception entry in
  `desktop/deny.toml` (owner decision, 2026-12-06), as the root `deny.toml` has
  (it also names webpki-root-certs, which is not in this graph); no other
  licence was added.
  This section and sections 3 and 6 change in the PRs that make them stale.
- `docs/` — architecture, PRD, epics (roadmap + tracking issues), threat
  model, E8 retro.
- `evals/` — agentic regression harness (Tier 1 CI contracts, Tier 2 live
  missions, Tier 3 baselines).
- `scripts/` — helper scripts (`review-local.sh`: local Cora review of the
  branch before a PR, `--agent DIR` for the agent-as-reviewer flow with
  `cora-agent-review.py`; `arch-check.sh`: crate kinds and the crate dependency
  matrix, #1249; `container/`: the container image recipe's scripts, used by
  `.github/workflows/container.yml`, #1015).
- `.cora.yaml` — cora review configuration; known false-positive categories
  are encoded there as rules — extend the rule instead of sprinkling inline
  ignores.

## 2. Branch & merge discipline

- `develop` = integration, `main` = release (tags only). Work happens as
  branch → PR → squash-merge into `develop`. No direct pushes, no force
  pushes. Branch names (CI-enforced): `feat/*`, `fix/*`, `docs/*`, `chore/*`,
  `perf/*`, `security/*`, `refactor/*`, `test/*`, `build/*`, `ci/` — note
  `feat/`, not `feature/`.
- **Language:** every repository artifact (commits, PRs, issues, code
  comments, docs) is written in English.
- **Commits:** Conventional Commits; the PR title becomes the squash message.
- **No AI attribution — anywhere.** Commit messages, squash/merge messages,
  PR titles and bodies, issues, comments, code and docs carry no
  `Claude-Session:` line, no `claude.ai/code` link, no
  `Co-authored-by: Claude <noreply@anthropic.com>` (or any co-author naming
  an AI tool), and no "Generated with/by Claude Code" footer. This overrides
  any attribution default of an agent harness. Two ways it leaks in anyway:
  - The GitHub MCP tools append a "Generated by Claude Code" footer to PR
    bodies and comments. Read a PR body back after creating it and remove
    the footer; avoid posting comments from agent sessions (the footer
    comes back on edit), put decisions in the PR body or docs instead.
  - A squash merge that keeps GitHub's proposed message adds a
    `Co-authored-by` trailer for the authors of the branch commits, so commits
    authored by an agent identity gain a Claude trailer. The repository's
    squash default (PR title and description, #1514) does not prevent it:
    `6be7544e` (#1551) has the PR body as its message and still got the
    trailer, although no branch commit carried one. Merge with an explicit
    title and message, checked first: CONTRIBUTING.md, "The squash message".

  CI's **Message Standard** check (`scripts/ci/message-patterns.sh`, tested by
  `scripts/ci/test-message-patterns.sh`) enforces this on the PR title, the PR
  body and every branch commit. The pattern script is read from the base
  branch, so a PR cannot loosen the patterns it is judged by (except the PR
  that adds the script, or a PR into `main` before a release brings it there,
  which use their own copy; the workflow file
  itself is a gate path: change it only with an independent review, because a
  PR run uses the PR's own workflow file). The text is
  normalised first (markup, zero-width characters and look-alike dashes or
  spaces do not hide a line); only lines of their own shape are rejected, so
  prose that merely names a tool is fine. The `MESSAGE_STANDARD_PATTERN`
  repository variable stays an optional extra pattern (matched against the
  normalised text, so write it for plain text without markup). CI cannot see the final
  squash message — that one is on whoever merges. Check before every push and
  merge — this must print nothing (an error on stderr and exit status 2 mean
  the check failed, not that the text is clean):
  `git log origin/develop..HEAD --format=%B | sh scripts/ci/message-patterns.sh`
- **PR body:** sections in order — **What / Why / Changes / Testing**
  (enforced by the PR Description check).
- **Issues:** larger changes are issue-first; use the issue templates; epics
  live in `docs/epics.md` with tracking issues.
- **Merge gate — never merge on assumption:** CI green AND a *real* Cora
  verdict in the PR comments ("✅ No issues found" or concrete findings —
  "Review could not complete" is a blocker), code-scanning alerts
  investigated (real → fix with regression test; FP → dismiss with
  evidence), CI auto-fix max 3 attempts then escalate. The Cora Review job
  has a 30-min limit; large change-sets (~40+ files or ~850+ lines) can still
  time out — split into ~15–20-file PRs.
  **Release flow (#1021, #1022):** `Cora Review` runs on PRs into `main`
  again (owner decision, 2026-11-28; #1021 had taken it out on 2026-11-20
  because a review of a whole release range cannot finish). A release sync
  (head `chore/release-*` in this repository, one commit on the tip of
  `main`, same git tree as one of the newest 200 first-parent `develop`
  commits) is skipped by that proof, ends green and writes "skipped, tree
  identical to develop at <sha>" in its summary: it holds nothing that did not
  land on `develop` through its required checks and its review process. Any doubt, a second commit, a differing file, a
  fork, another head branch name: the normal review runs, and a review that
  cannot finish is red. `Cora Review` is not a required check on `main`;
  every other required check still gates the release PR. CONTRIBUTING,
  "Release sync PRs", has the by-hand check. Cut releases from a
  `chore/release-*` branch so the proof applies.
  **Exception (#914):** a PR whose every file is excluded by `review.exclude`
  in `.cora.yaml` (docs and changelog only) has nothing for Cora to review; a lockfile is never skipped. The
  job then skips the review, ends green and writes "Nothing to review" in its
  summary, and there is no Cora comment. For such a PR the evidence is green CI
  plus an independent read-only review of the text, named in the PR **Testing**
  section. The skip is decided by `scripts/cora-all-excluded.sh` as it is on the
  base branch and fails closed: any file Cora would review, any lockfile, or any doubt runs
  the review as before.

## 3. Mandatory pre-commit checks

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/arch-check.sh         # crate kinds and the crate dependency matrix (#1250), the size guard (#1251), the unsafe opt-in list (#1252) and the .cora.yaml silencing (#1249: whitelists over the file parsed with PyYAML, and the binary-only scope of the index-breaking-change entry proven with rustc's dep-info after a `cargo check`); exits 1 on a crate without a kind, a dependency that points upward, a UI toolkit below a ui or bin crate, a file over 500 lines or a crate src/ over 50,000 that is not in scripts/arch-size-allow.txt, an allow-list entry that no longer matches, an unsafe_code opt-in without a SAFETY comment or not in the AGENTS.md list, a crate without the workspace lints, or an `ignore.files` / `review.exclude` glob, an `ignore.rules` string or a key of .cora.yaml outside the whitelists, or the rule named outside its scoped entry, or a scoped file that does not exist, is not compiled into a bin target or is compiled into a lib target of any workspace crate (exit 2 when PyYAML, cargo or the dep-info is missing)
# only when you add or update a dependency (Cargo.toml / Cargo.lock; #1253): licence gate, needs the pinned cargo-deny (version in security.yml)
cargo deny check licenses bans sources   # exits 1 on a licence outside deny.toml, a banned crate or a non-crates.io source
cora review --staged          # exit 0 clean · exit 2 blocking → fix · exit 1 cora error (non-blocking)
# only when you touch scripts/arch-* (#1249):
python3 scripts/test_arch_lint.py # self-test of the architecture guardrail (rules and fail-closed paths)
# only when you touch the container recipe (Dockerfile, scripts/container/, templates/container/, .github/workflows/container.yml; #1015):
scripts/container/test-image-tags.sh   # self-test of the image tag rules (nightly and release channels, no `latest`); docs/container.md "Channels and tags"
# only when you touch crates/tole-desktop or crates/tole-desktop-model (#1028; run `cargo fetch` once first):
scripts/test-desktop-check.sh # self-test of the guardrail script
scripts/desktop-check.sh      # exits 1 on: dependency graph (no toolkit in the model, no session host in the desktop, toolkit optional and exactly pinned), size caps (500 lines per file, 60,000 per crate). ADVISORY (warns only): literals in the ui layer
# only when you change a version or a dependency of crates/tole-core, tole-client, tole-desktop or tole-desktop-model (#1610):
(cd desktop && cargo update --workspace)   # refreshes desktop/Cargo.lock; commit it in the same PR. The `Check` job runs it with `--locked` and fails when the file is stale
# only when you touch desktop/ (the second workspace; F1.3 condition 6; not part of `arch-check.sh all`; self-test: scripts/test_arch_desktop.py, run by test_arch_lint.py):
scripts/arch-check.sh desktop # exits 1 on: a desktop crate without a kind, a dependency that points upward, a toolkit (crossterm, ratatui, gpui*, zed*, the Rune crates) below a ui, feature-ui or bin crate, tole-rune-ui that is not kind ui or depends on more than tole-desktop-model and the toolkit, a session host dependency, a file over 500 lines or a crate src/ over 60,000 (no allow-list: split), a cargo target outside src/tests/examples/benches/build.rs, a Cargo.toml outside `members` (exit 2 when cargo or python3 is missing or a file cannot be read)
scripts/desktop-render.sh <dir> # a desktop UI change: render the real window offscreen, one PNG per screen and state, and compare with the board (not a gate; see docs/design/desktop/README.md)
```

CI enforces the first three, `scripts/arch-check.sh` and its self-test (steps of
the `Check` job, so no new required check name; #1250). The `Features alone` jobs of
`ci.yml` (#1254) `cargo check` `tole-core` and `tole-cli` with each Cargo feature
alone and with none (`--no-default-features [--features X]`, warnings as
errors): when you add or rewire a feature in a `[features]` table, run the
same locally and add it to the matrix of that job. The `Desktop` workflow also
checks `tole-desktop-model` for `wasm32-unknown-unknown`
(`rustup target add wasm32-unknown-unknown`); which crates are portable to
which targets is in "Portable crates and targets" in docs/architecture.md. The licence gate runs as the
`Licences, bans and sources` job of the `Security` workflow (#1253) with a
pinned cargo-deny release; install the same version locally from its GitHub
release (checksum in the workflow) rather than `cargo install`. The desktop script runs in a separate `Desktop`
workflow (`.github/workflows/desktop.yml`; not part of `ci.yml`, and not a
required check unless the owner adds it to the branch protection: require only
`Desktop model and guardrails`). The literals check is a heuristic: it
warns and never fails, and it cannot see a literal bound to a variable first.
There is no pre-commit hook installed by default — run these yourself.

**Before opening a PR** (agents: mandatory) run Cora on your whole branch, not
just the staged diff, and fix real findings first:

```bash
scripts/review-local.sh        # git diff origin/develop...HEAD, split by crate/dir, findings only
```

The script splits a large diff into chunks of at most 600 changed lines
(`--max-lines`), so each Cora call stays small; exit 0 means no findings, 2
means findings, 1 means Cora errored or ran without an LLM (not a pass). State
the result in the PR **Testing** section (for example "scripts/review-local.sh:
no findings" or the findings and how each was handled). This only moves
feedback earlier: the CI Cora Review job stays the merge gate.

**Cora as the agent's reviewer (`cora mcp`) — before the PR exists (agents:
mandatory).** An agent session has no LLM key, so `scripts/review-local.sh` on
its own runs only the deterministic checks and is not a pass. Run the
agent-as-reviewer flow on the finished branch **before you push and open the
PR**:

```bash
scripts/review-local.sh --agent /tmp/review-<branch>      # chunks, then cora.review_prepare per chunk
# a fresh reviewer answers each chunk-N.prompt.md into chunk-N.findings.json
scripts/cora-agent-review.py finalize /tmp/review-<branch>   # cora.review_finalize: verdict; exit 0 / 2 / 1
```

The reviewer is a different agent from the author (for example a fresh
read-only subagent given only the prompt files and the checkout), never the
agent that wrote the code. Fix the real findings, re-run on the fixed branch
until `finalize` reports none (or each remaining one is answered in the PR),
then open the PR and state in its **Testing** section the chunks, the verdict
and how each finding was handled. A missing findings file or a failed call is
not a pass. This is in addition to the independent read-only reviews that the
approval, egress, auth, sandbox and guard paths need (section 2) and to the CI
Cora Review, which stays the merge gate. Run the helper inside the checkout or
worktree that holds the branch, so cora's index matches the code.

## 4. Tooling — cora & team memory first

These sibling tools are the ecosystem's force multipliers. Use them instead
of reinventing or brute-forcing:

**cora (code intelligence) — recall before edit, verify after:**

- `cora index --stats` — confirm the repo is indexed before relying on
  search (0 symbols → run `cora index`).
- `cora brain "<topic>" --json` — semantic recall of existing patterns
  **before writing code; prefer this over blind grep**.
- `cora callers <sym>` / `cora impact <sym>` / `cora affected <files>` —
  mandatory before any refactor: who breaks, and which tests to rerun.
- `cora query "main -> *"` / `cora trace <sym>` / `cora arch` — structure
  and path questions without reading whole files.
- `cora dead-code` — after removals; `cora debt` — trend checks.
- `cora review --staged` before every commit and `scripts/review-local.sh`
  (`--agent DIR` + `scripts/cora-agent-review.py finalize DIR` when there is no
  LLM key: Cora as the agent's reviewer through `cora mcp`) before every PR
  (mandatory, see §3); `cora scan` after significant or
  security-adjacent changes.
- Run the code-intelligence commands (`cora callers` / `cora impact` /
  `cora affected`) before: moving, renaming or removing a public item
  (anything `pub` in a published crate); changing a ledger, session, lock or
  config file format; touching the sandbox, approval, allowlist or secret
  redaction paths. Put what they showed (callers, tests to rerun) in the PR
  description. On Rust these commands are noisy (calls resolve by bare name,
  macro bodies are not parsed; #669): treat the output as a pointer and verify
  every caller and test with grep before acting on it.

**Team knowledge rooms (semantic memory) — continuity across sessions:**

- Recall before starting unfamiliar work — the decision may already be
  recorded; save durable outcomes and decisions of real work sessions back to
  the repo's room (`repo-<name>` convention).
- The team knowledge rooms hold the ecosystem standards (branch strategy,
  PR/issue rules, merge gate, governance) — they are the source of truth when
  this file and reality disagree.
- Long-form knowledge (runbooks, retros) is saved as a durable, searchable
  document in the same system.

## 5. Session start (continuity ritual)

- New session or round: read & understand the team knowledge rooms before any
  work, then recall this repo's context.
- Save every decision or important outcome back to the responsible room during
  or at the end of the session.
- Handing over mid-task: leave a `[HANDOFF]` entry (current state, next step,
  blockers).
- Repo files are canonical over mirrors.

## Workflow summary

Issue → branch from `develop` → code + pre-commit checks → push → PR to
`develop` (What / Why / Changes / Testing, English) → CI green + review
verdict → squash-merge → cleanup → release (bump + CHANGELOG + tag).
1 issue = 1 branch = 1 PR.

## 6. Design rules — do not bend

- `tole-core` stays platform-agnostic: no stdin/stdout, no CLI assumptions.
  Host interaction goes through traits (`Storage`, `Provider`, `Tool`,
  `Approver`).
- Session storage is append-only JSONL. Never mutate or delete entries;
  corrections are new entries. A *settled* session file (state `Idle` or
  `Final`, writer lock free, replays without error) may be moved, whole and
  byte for byte, by the owner command `tole sessions archive` (#1020,
  `docs/session-retention-design.md` section 12): it holds the file's writer
  lock, copies and verifies, and removes the source only after the verified
  copy is durable. Entries are never edited, dropped or rewritten, a file is
  never compressed in place, and tole has no command that deletes a session
  file; that command is not a `Tool` and a model cannot run it.
- Every non-ReadOnly tool goes through an `Approver`. No bypass path.
  `Destructive` is structurally unregistrable without an interactive
  approver and never allowlistable — do not weaken the three enforcement
  layers (registry / `AllowlistApprover` / host prompt).
- MCP tools are always `Risk::Write`. Server-supplied metadata is never
  trusted for risk classification.
- One capability, every face: a new capability goes into the shared assembly
  (`session::assemble`, `tool_roster`, `turn_runner`), not into one face's
  code. Ask in review: "does this exist on one face only?" If it must, it is
  a row in [docs/faces.md](docs/faces.md) with its reason, and
  `cargo test -p tole-cli --test face_parity` passes (it fails on a
  difference with no row).
- Adding code is a last resort — first check whether configuration or an
  existing mechanism solves the problem.
- Crate kinds (CodeCora modular + thin-UI standard, #1249): every crate
  declares `[package.metadata.tole] kind` in its first commit and
  `scripts/arch-check.sh` checks the crate graph against the standard's
  matrix (core on core only; integration on core and engine; ui on core, app
  and ui; app on core, engine, integration, os and feature; bin on
  everything), and keeps a UI toolkit (`crossterm`, `ratatui`, `gpui*`,
  `zed*`) below `ui`, `feature-ui` and `bin` crates. The published crates stay
  three and layering inside `tole-core` and `tole-cli` stays a test
  (`cargo test -p tole-core --test layering`, #752); the matrix is the crate
  level above it. See "Crate kinds" in [docs/architecture.md](docs/architecture.md).
- Size guard (standard rule D1, #1251): `scripts/arch-check.sh size` fails a
  `.rs` file over 500 lines (`src/`, `tests/`, `examples/`, `benches/`,
  `build.rs`) and a crate `src/` over 50,000 lines (60,000 for the desktop crates
  `tole-desktop` and `tole-desktop-model`, owner decision 2026-12-07) that is not in
  `scripts/arch-size-allow.txt`. The list can only go down: never add or raise
  an entry; when you split a file, lower or remove its entry in the same PR (an
  entry that no longer matches the measured size fails the check). The desktop
  crates keep their own, stricter script.
- Licence gate (rule D2, #1253): everything tole ships, desktop GPUI stack
  included, passes `deny.toml` (`cargo deny check licenses bans sources`): a
  licence allowlist, `bans`, crates.io as the source, plus one named git
  source, Rune (`allow-git`, owner decision 2026-12-02; any other git URL stays
  denied and adding one is an OWNER decision). A dependency under a licence outside the list is an OWNER
  decision, never an agent's: do not widen `allow` or add an `exceptions` entry
  to make CI green. Name the crate and the licence in the PR, and give each
  non-permissive entry a comment (why, which crates). Advisories stay with
  `cargo audit`; an advisory with no usable upgrade is ignored in
  `.cargo/audit.toml` only by an OWNER decision, with the reason and the
  condition that removes it (#1609).
- `unsafe` is denied workspace-wide (standard rule D4, #1252):
  `[workspace.lints.rust] unsafe_code = "deny"` in the root `Cargo.toml` and
  `[lints] workspace = true` in every crate, so an `unsafe` block, fn, impl or
  `#[no_mangle]`-style attribute fails the build unless its module opted in.
  An opt-in is one `#[allow(unsafe_code)]` (or `#![allow(unsafe_code)]`) on a
  **named module or function** that wraps the FFI, not one per call, with a
  `// SAFETY:` comment on it or within 3 lines of it; each unsafe block keeps
  its own `// SAFETY:` comment. Adding an opt-in is a last resort (prefer a
  safe std API or an existing wrapper) and the file goes into the list below
  in the same change. `scripts/arch-check.sh unsafe` (part of `all`, a step of
  the `Check` job) fails when a site has no SAFETY comment, when a file holds
  an opt-in that is not listed, when a listed file holds none, or when the lint
  wiring is gone. `tole-tui` and `tole-desktop-model` have no opt-in and stay
  that way. Opt-in files today (libc FFI and test helpers):

<!-- unsafe-opt-ins:start -->
- `crates/tole-cli/src/delegation/delegate/queue.rs`: `kill` of a delegated child
- `crates/tole-cli/src/delegation/delegate_tests.rs`: test; `atexit` cleanup, `mkfifo`
- `crates/tole-cli/src/delegation/ledger_file.rs`: pid liveness probes (`kill 0`, macOS `proc_pidinfo`)
- `crates/tole-cli/src/doctor.rs`: `flock` of the doctor lock file
- `crates/tole-cli/src/plugin/cmd_tests.rs`: test; `mkfifo`
- `crates/tole-cli/src/serve/token.rs`: termios echo guard of the token prompt
- `crates/tole-cli/src/serve_support/shutdown.rs`: `sigaction` handler installation
- `crates/tole-cli/src/serve_support/transport.rs`: serve socket (euid, `flock`, token descriptor)
- `crates/tole-cli/src/serve_support/token_fd.rs`: the `--token-fd` reader moved out of transport.rs (fcntl validity, isatty, poll)
- `crates/tole-cli/src/serve_support/windows_pipe/ffi.rs`: Windows named-pipe, event and overlapped-IO FFI (kernel32 wrappers)
- `crates/tole-cli/src/serve_support/windows_pipe/conn.rs`: `unsafe impl Send` of the pipe connection (one kernel-handle owner moved to one request thread)
- `crates/tole-cli/src/typed_ahead.rs`: `select`, `tcgetattr` and `tcflush` of the terminal before the plain approval prompt
- `crates/tole-cli/tests/common/test_dir.rs`: test helper; `fcntl` write lease
- `crates/tole-cli/tests/cron_webhook_send.rs`: test; `mkfifo`
- `crates/tole-cli/tests/mission_e2e.rs`: test; `pre_exec` privilege drop (`setuid`)
- `crates/tole-cli/tests/serve_shutdown.rs`: test; signals, `flock`
- `crates/tole-cli/tests/serve_socket.rs`: test; `geteuid`, `pipe`
- `crates/tole-cli/tests/test_dir_helper.rs`: test; `pre_exec` to force a real fork
- `crates/tole-cli/tests/tui_e2e/pty.rs`: test; pty (`openpty`, `ioctl`)
- `crates/tole-cli/tests/unit/assemble_server_skill_tests.rs`: test; `mkfifo` (moved from `src/session/assemble.rs` with #1519, included by `#[path]`)
- `crates/tole-cli/tests/unit/store_tests.rs`: test; `mkfifo` (moved from `src/webhook_out/` with #1394, included by `#[path]`)
- `crates/tole-client/src/unix.rs`: local socket (euid, `poll`)
- `crates/tole-core/src/children/agents.rs`: `flock` of the agents root lock
- `crates/tole-core/tests/unit/delegation_report_tests.rs`: test; `mkfifo`
- `crates/tole-core/src/delegation/resource_guard.rs`: host probes (macOS `sysctl`, `statvfs`, `setpriority`)
- `crates/tole-core/src/delegation/resource_guard_tests.rs`: test; macOS probe
- `crates/tole-core/src/integrations/git.rs`: closing inherited descriptors (`syscall`) in the git child; test
- `crates/tole-core/src/jobs.rs`: `kill` / `killpg` of a detached job
- `crates/tole-core/src/mcp/probe.rs`: `killpg` and `pre_exec` of the probe's process group
- `crates/tole-core/src/paths.rs`: `getpwuid_r` account home
- `crates/tole-core/src/plugin_lock_tests.rs`: test; `mkfifo`
- `crates/tole-core/src/process_guard.rs`: `prctl` non-dumpable
- `crates/tole-core/src/sandbox/command.rs`: command sandbox child hardening (`pipe2`, rlimits, descriptor close)
- `crates/tole-core/src/sandbox/command_tests.rs`: test; `mkfifo`
- `crates/tole-core/src/session/safe_dir.rs`: `openat` directory walk of the session store
- `crates/tole-core/src/session/safe_dir_tests.rs`: test; `mkfifo`
- `crates/tole-core/src/skills/mod.rs`: test; `mkfifo`
- `crates/tole-core/src/tools/read_file.rs`: test; `mkfifo`
- `crates/tole-core/tests/command_sandbox.rs`: test; `dup2`, `kill`
- `crates/tole-core/tests/mcp_probe_parent_death.rs`: test; `kill` of the probe's group
- `crates/tole-core/tests/process_guard.rs`: test; `pre_exec` privilege drop (`setuid`)
- `crates/tole-core/tests/support/test_dir.rs`: test helper; `fcntl` write lease
- `crates/tole-core/tests/test_dir_helper.rs`: test; `pre_exec` to force a real fork
- `crates/tole-desktop/src/supervisor/sys.rs`: supervisor (euid, `flock`, `kill`, socket owner)
- `crates/tole-desktop/src/supervisor/token.rs`: test; `mkfifo`
<!-- unsafe-opt-ins:end -->

- Desktop crates are modular monoliths (owner rule D1; the crate cap is 60,000
  lines, the file cap 500): one small module per page or capability, shared
  pieces (text cleaning, badges, caps, strings, tokens) in their own reusable
  modules and not copied, a module directory with small files instead of one
  growing file, a new page as a new module with its own tests. A crate that
  grows toward the cap is split along those module lines first.

## 7. Docs sync

The README status line and `docs/epics.md` must be updated **in the same PR**
that makes them stale. This regression has happened twice (#33 and again
2026-09) — do not ship a third one.

## 8. Infra facts (verified only, with dates)

- **2026-10-05:** cora auth is re-provisioned (`cora review --staged`
  returns a real verdict with NO `CORA_*` exports in the environment —
  verified across PRs #164/#166). The 2026-09-18 export requirement is
  obsolete.
- **2026-10-29:** both `tole-core` and `tole-cli` are on crates.io at
  **0.9.0** (released via the GitHub release `v0.9.0`; `publish.yml`
  published core then cli; checked via the crates.io API). 0.8.2 was never
  tagged or published; its changes shipped in 0.9.0. Registry parity with
  the checkout is current as of this date; live missions still run the
  freshly built `./target/release/tole` (see CONTRIBUTING →
  Live-mission binary hygiene). Since #168 `mcp-http` is a default `tole-cli` feature —
  `cargo install tole-cli` includes `tole serve --transport mcp`.
- **2026-10-29:** CI Cora Review returns an empty result on very large
  release ranges (v0.9.0: 87 files, ~14.7k lines). The release PR was
  reviewed instead with `cora mcp` `review_prepare` / `review_finalize`
  (agent as reviewer) over ~4k-line chunks, with the verdict posted on the PR.
  A release sync whose tree equals `develop`'s is no longer reviewed at all, by
  tree identity (#1022, `scripts/cora-release-sync.sh`); see CONTRIBUTING.
- **2026-11-17:** cora-code **0.21.1** is released. The CI action
  (`codecoradev/cora-review-action@v1`, `cora-version: latest`) therefore
  runs it: it chunks a large diff (`review.max_chunk_chars`, default 48,000
  characters), retries an unanswered review in smaller pieces, honours
  `review.exclude` (set in `.cora.yaml`, #705) and exits 1 on an incomplete
  review (`review.fail_on_incomplete`). A cora binary can be installed in a
  container without a build: `CORA_VERSION=v0.21.1 CORA_INSTALL_DIR=<dir> sh
  install.sh` from the cora-code repository (the `/releases/latest` lookup
  gets a 403 through the container proxy, so pin the version; checksum-only
  without cosign). Without an LLM key `cora review --staged --no-llm` runs the
  deterministic checks only; the agent-as-reviewer path is `cora mcp`.
- **2026-09-18:** cora 0.13.0 no longer reads the legacy `~/.cora/auth.toml`
  / `~/.cora/config.yaml`. Until re-provisioned with `cora auth login`,
  exports are required: `CORA_API_KEY`, `CORA_BASE_URL`, `CORA_MODEL`
  (superseded by the 2026-10-05 note above).
