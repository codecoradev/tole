# Threat Model — tole

Status: initial version (2026-09-12), mapped against the OWASP Agentic/LLM
Top 10 checklist (issue #72); each shipped feature adds its own row or section,
and the residuals were last reviewed against the code for 0.11.0 (2026-11-14). Every item resolves to **control** (where it
lives) / **gap** (tracked) / **N/A** (with rationale).

## Assets

| Asset | Where | Notes |
|---|---|---|
| Provider API key | `TOLE_/OPENAI_*` env; for the desktop, the owner's OS keychain and the environment of the serve it starts (see "Local desktop and its serve supervisor", the AI service key row) | `tole` itself never persists it; scrubbed from wire errors/messages |
| Session logs (JSONL) | sessions dir | Transcript incl. tool results, stored in the redacted form since #596 (lines written before stay raw) — local only |
| Job logs | `<workspace>/tole-jobs/` | Child stdout/stderr, attacker-influenceable content |
| Workspace files | `--workspace` dir (default cwd) | Readable AND writable by the model via tools |
| Host env of child processes | inherited by spawned commands | See ENV-1 |
| Subprocess execution authority | run_command / job_start / git / gh | The model chooses argv within argv-split + jail rules |
| Device tokens (#1320) | `<tole data dir>/serve-tokens.jsonl` | The file holds only SHA-256 hashes of 256-bit random tokens, names, scopes and times; a token is printed once and never stored. 0600 in a data dir that is not group or world writable, the last component opened `O_NOFOLLOW` (unix; parent directories are followed; the owner is not compared with the euid), append-only by convention (a revoke is a line, nothing enforces it), and an unreadable line, a repeated hash or a revoke of a name that is not active makes the whole store unusable so a damaged revoke cannot revive a token. Restoring the file from a backup brings back every token revoked since: rotate all tokens after a restore. Writing the file is minting a credential, so `add` and `revoke` refuse under an agent session (#684, defense in depth, not a boundary: an interpreter that edits the file is not stopped, see #601). **Enforcement (the REST face of `tole serve`):** the shared token and Basic stay `full`; a device token is looked up by the SHA-256 of what was sent, compared over every active hash with no early exit, on every route but `/health` and an uncredentialed `/ready`. A `read-only` token passes only `GET` on an explicit list of read routes and gets `403` on everything else before the route runs (every `POST`, any other method, any path not listed, so a route added later is refused until it is listed), the answer to an approval included, so it cannot approve a Write or change a session, mission, discussion or cron job; a test walks the whole route table. A wrong, unknown and revoked token get one `401` (the bytes of a wrong shared token) and count towards the per-IP failure limit; a revoke is seen on the next request. `GET /info` reports the scope. A file that cannot be read refuses every device token, never a guess. No token value is logged, returned or sent in a webhook. `--transport mcp` takes no device token (its tools cannot be classified as reads or writes). `POST /hooks/{name}` is signed by its sender and never reads the token. Revoking a token also ends the event streams it opened (checked every 150 ms), and a read-only token cannot take the last 2 of the 8 stream slots. A file damaged after start-up is said on stderr once per change of state. Residual: the failed-auth limiter is per peer IP, so behind a proxy a revoked device that keeps retrying locks out everyone sharing the proxy address; an agent session that can write the data dir could append an `add` line (#601). A `read-only` token reads every transcript and the approvals list (a pending approval shows the tool and its summary), so it is for a device you trust to look, not for one you do not; its scope is not bound to a session; the last-used time is written at most once per 15 minutes per token and is information, not authority |

## Trust boundaries

1. **Provider responses → context.** The model's output becomes intent
   entries; tool args are argv-validated but otherwise untrusted.
2. **Tool results → context.** File contents, job logs, command stdout flow
   back into the transcript and are sent to the provider. A malicious
   workspace file or a compromised job subprocess can inject
   instructions here (OWASP: prompt injection).
3. **Workspace → filesystem.** File tools jail to `--workspace`
   (component-validated walk using `symlink_metadata`, final component
   opened with `O_NOFOLLOW` on unix, #68; a parent-directory swap between
   walk and open remains a residual race — see Deliberate limitations);
   an absolute path is read as its relative remainder when it lies under the
   workspace root (as given or canonical, compared as text) and then held to
   the same checks, and is refused without touching the file system
   otherwise (#1285);
   `run_command`/`job_start`
   run with cwd jailed but FULL process authority — the jail bounds *cwd*,
   not capability.
4. **Child env.** Spawned commands get the host environment scrubbed of
   secret-shaped variables (ENV-1) except what the `[secrets]` release grants
   the launching tool (#598).

## OWASP Agentic/LLM Top-10 mapping

| OWASP item | Status | Where / rationale |
|---|---|---|
| Prompt injection (direct/indirect) | **control + documented residual** | Tool results on the wire are wrapped in `TOOL_RESULT_BEGIN/END` fences with inner fence markers neutralized (this fix); secrets scrubbed (E11). Residual: an injected instruction inside data can still steer the model — no framework fully solves this; delimiters + user-visible tool audit lines (`what: …`) limit blast radius. |
| Insecure output handling | **control** | Same fence treatment; result sizes capped (read_file 1 MiB file cap and 20,000-char head cap per call, run_command 4000/2000 chars, job_poll 8 KiB window). |
| Excessive agency / tool misuse | **control (defense-in-depth) + documented residual** | Primary control: the per-call approval gate (every non-ReadOnly spawn needs consent). Secondary: `check_destructive_argv` blocklist refuses headline catastrophic patterns (teardown tools, recursive rm escaping the workspace, wrapper-nested variants) in BOTH `run_command` and `job_start`. A program written as a path (`./target/release/foo`, `/usr/bin/make`) is refused by `check_destructive_argv` itself (the cron argv keeps that rule) and passes in `run_command` and `job_start` only through `program_path::check_command_argv` (#1286): the path must resolve, from the workspace for a relative one (no shell, so `~` is not expanded), to a regular file with an execute bit; the program is judged under every name it goes by (the one written, each link on the way, the file it resolves to: a link to `rm` is `rm`, a link to `sh` is `sh`) and so is every interpreter of its `#!` chain (read up to a NUL as the kernel does and split at every blank, where the kernel passes the rest of the line as one argument, so as strict or stricter; the program and at most four interpreters, deeper is refused, slightly stricter than the kernel's five nested scripts; each judged with the argv the kernel would run (so a script argument that looks like `-c`, such as `./x.sh -clean`, is read by a shell interpreter as a command string and refused, as `sh x.sh -clean` is by the blocklist; the refusal shows the argv judged): the interpreter, its `#!` argument, the script path, then the caller's arguments): the teardown and recursive-`rm` rules, a name of tole, the same inode as the running binary (a hard link; read through `/proc/self/exe` on Linux, and refused when it cannot be read), and the session guard (#684) on each, so the tole binary is refused by name, link, hard link and `#!` line; the file is opened without following links and without blocking, and a pipe or other non-regular file is refused; a program inside a `sh -c` text stays refused (a shell resolves it); a bare-name allow pattern never matches a path (`run_command:git status *` does not allow `/usr/bin/git status`, which asks), a deny matches the file name, and a sandboxed consumer still runs a bare name only. Nothing a bare name is refused for is allowed this way; what is new is running a file by its path, which `sh ./x`, `python x.py` and `cargo run` already allowed. Residual: the file can be swapped between the check and the spawn (the approval gate and the sandbox are the controls), and a renamed COPY of a program is not what its name says (for a copy of the tole binary only the session marker of #684 stands, and it refuses the owner-only subcommands). The blocklist is best-effort by nature — wrapper/interpreter bypasses (`sudo apt ...`, `timeout 5 dd ...`, `find / -delete`, `python -c rmtree`) are expected and accepted residual risk. **Session scratch and the authored-file exception (#1491).** The headline refusal is unchanged; two additions keep a mission from stranding its own litter without relaxing it. (1) Each session has a harness-owned scratch directory, `<tole data dir>/scratch/<session id>/` (0700, created lazily, outside every workspace), exported to `run_command` children as `TOLE_SCRATCH` (not under the command sandbox, which hides the data dir; not for `job_start`). The HARNESS deletes it, never an agent tool call: when the session's registry is dropped (mission end, `tole serve` session close or stop, end of a run) and by an idle-age sweep (7 days, run by the next session that uses a scratch directory) for a session whose process was killed or left through `process::exit`, which never drops the registry; every removal is confined to the scratch root (the root and the entry must be real directories, a link or odd name is refused and never followed, the name must be a session id, the canonical parent must be the canonical root). (2) A recursive `rm` is let through to the normal `run_command` approval gate (`Write`, allowlistable) instead of refused only when ALL of: the argv is exactly the bare name `rm`, with flags limited to `-r -R -f -v` (alone or clustered), `--recursive --force --verbose` and `--` (anything else, `--no-preserve-root`, `-i`, `-d`, a wrapper, a shell string or a path-qualified program, stays refused); every target is a plain path (no glob character, `~`, `..` or NUL), absolute or relative to the command's directory; and every target, resolved through symlinks in its directory with its last component not followed, is in THIS session's authored-file ledger: a file or directory that a `write_file` call of this session created (a path that did not exist before the call, and the directories the call made), recorded by canonical path, device, inode and birth time; for a directory, the directory itself and every entry below it (walked without following links, at most 2,000 entries and 16 levels) must be recorded and unchanged. One target outside the ledger refuses the whole command. Not in the ledger: a pre-existing file (overwriting it does not add it; an `edit_file` re-records only a file already recorded), a file made through `run_command` or any other process, another session's file (the ledger is per registry, in process memory, and empty after a resume), a symlink, a path whose file was replaced by another inode, anything past the caps. The ledger is written only by the host's file-tool decorator and removed from by a cleared `rm`, by `delete_file` and by any check that finds an entry's path gone or holding another inode (that entry and everything below it is pruned); no tool input can reach it. Because the file tools are jailed to the workspace, the exception can only ever match paths inside it: its use is an absolute (or otherwise RC-1-looking) spelling of a path the session created, not `/tmp` (temporary files belong in the scratch directory of (1), which needs no `rm`). Residual, the check-then-`rm` window: the ledger check runs just before the spawn and the `rm` then resolves the written paths again on its own, so the two are not atomic. A process of the same user (a detached job of the same session, for one) that acts in between can add a file to a recorded directory that the walk did not see, or put something else at a checked path, and the `rm` deletes that instead. The window is accepted and not closed: such a process could delete those files itself, and the approval gate stays the control for the command; a file system that reports no birth time records nothing, so the exception never applies there (fail closed: an inode number alone could match a foreign file after reuse); the ledger and the sweep are best-effort bookkeeping, not a sandbox. A real sandbox is now in scope (#601, owner decision 6 of `docs/sandbox-design.md`): the first slice runs third-party stdio MCP servers inside bubblewrap on Linux, opt-in through `[sandbox] mode` in the user config (off by default; wrapper `tole_core::sandbox`): private `/proc`, `$HOME` and the tole data dir absent, workspace read-only, no network unless the profile says `host`, no capabilities, no nested user namespace, bwrap started with the scrubbed environment and no secret ever in its argv. `required` refuses to start a server when there is no working bwrap, and an `optional` sandbox counts as `required` in unattended runs (`tole serve`, cron); an `optional` server that does start unsandboxed (a human attached, no working bwrap) is announced on stderr and recorded as a `sandbox_fallback` line in the plugin ledger (server, profile name and hash, reason; append-only, once per server and session, #750); `TOLE_VERBOSE=1` prints the redacted bwrap command line of a sandboxed launch to stderr only, never to the session log (a secret tole does not know, under an innocent flag name, is not recognised). Since #748 `run_command` and `job_start` can opt in too (`[sandbox.consumers] run_command` / `job_start` = `off` (default) | `optional` | `required`, user config only): the built-in `command` profile (workspace writable, the top-level `.git` directory and `.tole` read-only, and the effective sessions directory when it is inside the workspace (#866: a moved one, or the default relative to a working directory below `--workspace`; a layout the mount cannot protect, such as one deeper than a direct child, is refused; paths are resolved by the operating system, a `..` after a link is not collapsed as text) (#849: when they existed at launch they cannot be renamed, removed, replaced or written, so a sandboxed command cannot commit; the `.git` files and gitdirs of the `.gitmodules` submodules, of `.tole-worktrees` and of a gitdir file's target inside the workspace are read-only too; a link in that chain is refused; refused, not protected: a linked worktree whose `.git` file is inside the workspace but outside `.tole-worktrees`, an uninitialized `.gitmodules` submodule, nested submodules, a `commondir`/`config.worktree` redirect of an in-workspace gitdir, and an in-workspace gitdir target that does not exist), data dir and `$HOME` absent, no network unless `network = "host"`, the same hardening flags, the ENV-1 scrub and `[secrets]` release unchanged, CPU, address-space, process-count and file-size rlimits, no inherited descriptor above 2, the command passed as argv after `--`); `required` refuses without a working sandbox, `optional` runs unsandboxed with a warning only when a human is attached and refuses in unattended runs; a sandbox never replaces the approval of the tool. The mission `--verify` command and the `on_turnend` stop gates opt in the same way (`[sandbox.consumers] verify` / `turnend`): both are always treated as unattended (`optional` counts as `required`), a refused verify (no sandbox, a workspace layout the profile refuses, or a launcher that fails to start) ends the mission `verify_refused` and never passes, and a refused stop gate (the same causes, a launcher that fails, and a gate killed at its timeout inside the sandbox, #860) is a deny of the turn, never a pass (an unsandboxed gate keeps the non-blocking timeout of #110). Cron script jobs and `command:` deliveries opt in with `[sandbox.consumers] cron` (#748, third slice; the same profile, the job's `workdir` is the workspace, so a workdir below a repository root does not see the repository's `.git`): a cron job is unattended, so `optional` counts as `required` and there is no unsandboxed fallback; a refused job (no backend, a workdir or layout the profile refuses, a workdir that holds or is inside the cron dir (`TOLE_CRON_DIR`; the grant check only knows the default data dir, so the launcher checks the cron dir itself and fails closed when it cannot resolve it), a launcher that fails or cannot be spawned) settles `error` with `usage.sandbox_refused` and the reason in the run log, a refused or failed delivery is a `failed` delivery record, and a launcher failure is never a pass; a delivery that needs the network or `$HOME` fails under the profile (`network = "host"` is shared by every consumer, there is no per-consumer grant); cron agent jobs use `run_command` and `job_start`. Residual: a gate script inside the writable workspace (`./gate.sh`) can be rewritten by the agent (the profile protects `.git` and `.tole`, not the gate; keep it outside the workspace), and `tole serve` / `tole acp` bind the process working directory, so a gate there is refused when it is `$HOME` or `/`; a missing user config is announced where it may be a wrong directory (`CODECORA_HOME`, no resolvable data directory, a session, serve/acp/mcp) and an uninspectable path is a startup error, but a process that controls its environment can still point `CODECORA_HOME` elsewhere, so the boundary is the command sandbox that masks the data directory (#864); `--no-config` and the policy-loosening flags need a terminal (stdin and stderr) when the user config sets `[sandbox]` or `[secrets]`, marker or not (#867; a user config that sets neither is unchanged, a file that cannot be read keeps the strict rule; the marker and the terminal are NOT a security boundary, a deliberate pty or a copied binary gets past them, and the command sandbox that masks the data dir is the boundary; no new marker); under an agent session a flag or `TOLE_TRUST` may only narrow the user config's `allow`, `trust` and hook lists (#865: exact entries, every user deny and hook kept; keyed on the same environment marker as #867, so a copied binary with a cleared environment, a deliberate pty or a forged depth marker is not stopped, and the child tole itself starts, the project config and serve/acp/mcp are exempt, except that a child inherits the marker when its parent is itself marked and is then guarded too (fails safe); `--profile`, `--yes`, MCP server flags and `--workspace` are not covered; the boundary is the command sandbox); a cron agent run gets the owner's `[sandbox]` and consumers like any other run (`tole cron run` and `tick` load the user config, #863), but `verify` and `turnend` are sandboxed BY DEFAULT as `optional` since the flip of #748 (owner decision 2026-11-16; `required` is not the default because a sandboxed verify cannot see `~/.cargo`; opt out with `verify = "off"` / `turnend = "off"`; the implicit default relaxes "no unsandboxed fallback" ONLY on a host with no sandbox backend at all (no `bwrap` on an absolute `PATH` entry, `bwrap` older than 0.8, a `bwrap` that cannot create a namespace because user namespaces are refused, or a non-Linux host; the backend is looked up as an executable regular file in absolute `PATH` entries only, first working one wins, and probed at start-up; a writable ABSOLUTE `PATH` directory is still trusted, as for explicit modes; a failure that may pass, such as EAGAIN or ENOMEM, is retried and not cached, so a persistent one is probed again on each later launch): there the command runs unsandboxed with a stderr warning, a `sandbox_fallback` line in the plugin ledger and a doctor WARNING, because refusing every verify and stop gate on Windows, macOS or a Linux without bubblewrap would break those hosts and push owners to switch the consumers off; a backend that exists but cannot sandbox the run, a refused workspace layout and a failing launcher still refuse, and an explicit `optional` or `required` never falls back; the default does not turn on the `git` tool hardening, which stays tied to a consumer the owner wrote), `cron` is opt-in (no fallback, ever; plan in `docs/sandbox-design.md` §9.4); inside a `command` sandbox only what exists at launch is protected (a `.git` or `.tole` that did not exist at launch, or a `.git` made after a detached job started, is unprotected; a nested repository not named by `.gitmodules` or inside `.tole-worktrees` is unprotected, in particular a gitlink in the index with no `.gitmodules` entry (an accidental embedded repository, also with an empty or missing directory), and a linked worktree of a submodule elsewhere in the workspace (only the top-level worktree registry is read), and a plain `git status`, `git diff` or `git add -A` on the host in the outer repository can fire a `core.fsmonitor` planted in it; a `core.hooksPath`, `include.path` or `core.fsmonitor` in the (read-only) `.git/config` that names scripts inside the workspace, whose scripts stay writable; files outside `.git` that run later on the host (`.envrc`, Makefile, package scripts, CI and hook-manager configs, `.gitattributes`) can be planted; a diff does not show `.git` internals, so treat a workspace a sandboxed command wrote into as untrusted until its git config and hooks have been inspected, or use a fresh clone), the limits are per process and not a cgroup, and `/tmp` is a tmpfs without a size limit; macOS and Windows have no sandbox and `tole doctor` says so; no host-allowlist proxy (network is all or nothing); the kernel is shared, so a kernel escape is not stopped; every grant is resolved and re-checked at each launch and only the resolved path is bound, but a same-user process racing a path component between that resolution and bubblewrap's mount is not stopped by user space alone (that attacker already owns the account; see the design note §5). |
| Sensitive data disclosure (env) | **control (ENV-1, #595)** | Children inherit a scrubbed env: any var whose name contains `API_KEY`, `APIKEY`, `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, `PASSPHRASE`, `CREDENTIAL` or `PRIVATE_KEY`, ends in `PASS`, `_KEY`, `_DSN`, `_SK`, `_COOKIE`, `_AUTH`, `_BEARER` or `DATABASE_URL`, or starts with `AUTH_` or `BEARER_` (case-insensitive; `SSH_AUTH_SOCK`, `GPG_KEY`, public keys and `*BYPASS` excepted, #682) is removed, and so is any var whose VALUE is a secret: a URL with a password (`REDIS_URL=redis://:pw@host`; proxy settings `*_PROXY` excepted, as every network command needs them, their password is still redacted) or a value tole holds by role whatever the var is called (webhook keys from `hmac_key_env` or `hmac_key_file`, the serve token, `${NAME}` web header expansions; `secrets::is_secret_var`, #682). Removed except what the `[secrets]` release grants to the launching tool (#598): by default only `GITHUB_TOKEN`, only for the `gh`/`git` tools and the owner's pre/post tool hooks and MCP servers; `run_command`, `job_start`, cron scripts, the mission `--verify` command (consumer `verify`) and the `on_turnend` stop gates (consumer `turnend`) get none (#676: the last two run code the agent wrote, unattended). A project config can only narrow a binding. The name rule is `secrets::is_secret_name`, shared with the redactor below. Child agents get the same scrubbed env plus only their provider keys and base URLs (`TOLE_API_KEY`, `OPENAI_API_KEY`, `TOLE_FALLBACK_API_KEY`, `TOLE_BASE_URL`, `OPENAI_BASE_URL`, `TOLE_FALLBACK_BASE_URL`); before #595 they inherited the full env. |
| Sensitive data disclosure (parent process) | **control (#675)** | The ENV-1 scrub edits only a child's own environment; a same-user child could still read tole's `/proc/<ppid>/environ` (every secret tole was started with) and `/proc/<ppid>/mem`, or ptrace it. On Linux every `tole` process marks itself non-dumpable (`prctl(PR_SET_DUMPABLE, 0)`, `tole_core::process_guard`) first thing in `main`, before any thread or child exists: the kernel gives those files to root and refuses same-user ptrace. `tole doctor` shows the state (`process guard: ✓ non-dumpable`). Side effects: no core dumps, a debugger needs root. tole does not also remove secrets from its own environment: `unsetenv` leaves the exec-time block that `/proc/<pid>/environ` shows, granted secrets reach children by inheritance, and changing the environment once threads may run is unsound. Residual: a process running as root (or with `CAP_SYS_PTRACE`) still reads it; macOS (`KERN_PROCARGS2`) and Windows expose a same-user process's environment by other means; and a secret the owner keeps in a readable file (a config, `~/.netrc`) is readable by any same-user child. Those belong to the sandbox work (#601). |
| Sensitive data disclosure (process arguments) | **control (#682)** | A value in a process's arguments is readable by every local process (`ps`, `/proc/<pid>/cmdline`, which stays readable even when the process is non-dumpable). `tole serve` takes its bearer token from `TOLE_SERVE_TOKEN` or `--token-file` (a regular file, no link or FIFO, at most 4 KiB); `--token <value>` still works but prints a warning naming the alternatives. Residual: `tole approvals --token` is a client and keeps the argument form; prefer `TOLE_SERVE_TOKEN` there too. |
| Sensitive data disclosure (files) | **control (#598 part b)** | `read_file`, the `git` diff and `cora_search` never return the content of a sensitive file: `.env*`, `*.env`, `*.env.*`, `*.pem`, `id_*`, `.npmrc`, `.netrc`, `*.key`, `credentials`, `.git-credentials`, `.pgpass`, `.htpasswd`, `.pypirc`, `.dockercfg`, `config.json` directly under `.docker`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.tfvars`, `kubeconfig`, `secrets.y*ml`, or a name matching the `sensitive_files` config list (#683; file name, case-insensitive, requested or resolved real path): values become `«redacted»`. The verbatim read is `read_file_raw`, `Risk::Write`, so it needs approval or an explicit `--allow read_file_raw`. Residual: a command (`run_command`, `job_start`) can still read any file; it is approval-gated and known secret values are redacted on egress; a hard link to a sensitive file under another name is not detected. |
| Sensitive data disclosure (egress) | **control (E11 → #595) + documented residual** | `SecretSet` collects the values of every secret-named env var, the password of every env var whose value is a URL with one (#682), the values web backend headers expand from `${NAME}` (whatever the variable is called), the secrets tole holds by role (every webhook route key, the serve token, whatever carried them, #682), the provider key and its base-URL password, and replaces each value, and its base64 / hex / percent-encoded / JSON-escaped forms, with `«NAME»` (#681: base64 standard and URL-safe alone and embedded at any offset of a larger payload, such as HTTP Basic `user:token`, a docker `auth` or a base64'd `.env`; hex in either case; JSON `\/` and `\uXXXX` escapes; a value split by a zero-width, bidi or soft-hyphen character, found by a second scan of the text without those characters; at most 24 needles per value, none shorter than the 8-character floor) at every egress sink: the provider request body (system prompt, messages, tool arguments, tool results) and provider errors, MCP tool arguments (every string, keys included, structure preserved), the `web_search` query, the `systemone_decide` request, the memory-loop session summary (redacted before the length cap), `uteke_document` markdown, and the live turn events every observer gets (#677: `tool_started` input, the `tool_finished` preview of an output or error, reasoning; redacted in the turn loop with the session's own set before the 200-character preview cut, so serve SSE, ACP `tool_call_update` and the TUI never show what the log hides). Streamed answer text (`text_delta`) is model output and is not redacted live; the committed entry is. A `web_fetch` URL (direct or via the fetch backend) that carries a known secret is refused instead, since a redacted URL would fetch something else. Values under 8 characters are not redacted (false-positive guard); they are reported by name only. Residual: export, handoff documents, round digests and skill drafts are later sinks of the same set; MCP tool RESULTS are not scrubbed (documented residual); secrets tole never knew (pasted, printed by a command) are masked by the shape detector (#597) as `prefix[REDACTED:<kind>]`, after the known-value pass and at the same sinks: the shared `uteke-privacy` ruleset covers AWS, GitHub, npm, Slack and Google keys, `sk-` style keys, bearer headers, JWTs, PEM private keys, URL passwords and `NAME=value` secrets with an entropy check; it is precision-first, so a secret of another shape (a bare random string, a vendor key without a known prefix) is not caught, and a false positive is kept with the user-layer `redaction_allowlist`; a `web_fetch` URL holding such a shape is refused like one holding a known value; a `«NAME»` marker is kept only where it is the whole secret position, so text that carries a marker cannot hide a secret next to it; a JSON field is masked by its name (`{"api_key": ...}`); an entry that only had a shape masked lists `shape:<kind>` in its `"redacted"` field; upstream residuals of the detector: a value with a non-ASCII character is treated as prose and a value containing `[REDACTED` as a placeholder, so a secret glued to either is not caught by the shape pass; a literal `«` or `»` inside a value counts as such a non-ASCII neighbour (`API_KEY=«Zx9$kQ2mPz7Lw4Rt8Vb`, `API_KEY=Zx9$kQ2mPz7Lw4Rt8Vb»`, `API_KEY=«A«B»»<pw>` are not masked), a lone `«`, `«»` or `é` next to a value switches the detector off for that candidate (upstream treats the value as prose); the stand-in of a marker is alphanumeric, so it counts as a word character: `«A»eyJ...` (a JWT is word-boundary anchored), a marker adjacent to or inside a fixed-length vendor token: directly BEFORE it (`«A»ghp_...`, `«A»sk_live_...`, `«A»xoxb-...`, `«A»npm_...`, `«A»AIza...`) or directly AFTER it (`AIza...«A»`, `npm_...«A»`) and a marker inside a keyword (`API_«A»KEY=`, `--p«A»assword=`) are not masked; while a `«NAME»` marker (any name the set holds, or a well-formed one in the text) is swapped for a letters-and-digits stand-in the text cannot contain, so a secret glued to a marker is masked; a known value under an arbitrary transform is not recognised (#681): line-wrapped base64 (`base64` wraps at 76 characters), mixed-case hex, gzip or other compression, encryption, ROT13 and other substitutions, a value cut into pieces or reordered, escapes of invisible characters (`\u200b` written out), or an invisible character other than the ones listed in `invisible::is_invisible` (Unicode's default ignorable code points, the annotation marks and the braille blank); the shape detector cannot close that either, only keeping the secret out of the agent's reach does (`[secrets]` grants, the sandbox work #601); since #596 the durable log stores the redacted form too: every entry payload and the pinned system prompt are redacted with the same process set before the line is written, the entry names what it hid (`"redacted": ["NAME"]`), and the provider is fed from those entries, so replay is exact. Logs written before #596 keep their raw lines (append-only; nothing is rewritten). Tool-call arguments and tool results in the provider body are redacted structurally (`SecretSet::redact_value`), so a secret that appears as a bare JSON number (`{"pin":12345678}`) becomes the string `"«NAME»"` and the replayed arguments stay valid JSON. `SecretSet::redact` memoizes its result for texts of 1 KiB or more (#908): the memo keys on the exact input text and so RETAINS the raw input in process memory, including text the detector does not recognise as secret, for the lifetime of the set (the process-wide set lives as long as the process), bounded to 64 MiB of keys and values per set and emptied when exceeded; it is never written to disk, and an allowlist install empties it. **The process set is a union over the sessions of a process (#1314):** every session build (`provider_chain::build`, on each turn) and every `add_role_secret` MERGES into the process set with `tole_core::secrets::merge_process_secrets` (one read-modify-write under one write lock; a poisoned lock is used as it is, never reset) instead of replacing it, so with several sessions in one `tole serve` (different provider keys per profile, #1038) the key of a session that built earlier stays redacted at every egress that reads the process set (`GET /approvals`, the approval JSON and its summary, `problem.detail` of a store without its own set, the error texts below). A key is not removed when a session ends or a key rotates, EXCEPT by the cap: the union holds at most `MAX_PROCESS_ENTRIES` (512) entries, the newest set always whole and the oldest entries of earlier builds dropped first, so a process that cycles through more than 512 distinct secret values stops redacting the oldest of them (residual; in practice one entry per distinct key, and a repeated turn adds none). `set_process_secrets` is still the replacing install (an embedder's, and tests'); the host does not call it. Residuals of the union: a value that occurs inside the `«NAME»` marker of another session's secret is skipped by `SecretSet::build` (the `InsideMarker` rule, a pathological case) and a merge reports no `skipped` names of earlier builds. A value held as both an environment value and a role value (or by two sessions) keeps the name it was first given (`add_role_secret` does not merge a value the set already holds), so its `«NAME»` marker does not change between turns. The per-session set is the storage's `egress_secrets()`, which is the process set unless an embedder installed one with `JsonlStorage::set_secrets`. **Error texts on the wire (#1314):** the top-level `error` string of EVERY `tole serve` answer, whatever its status (`serve/response.rs::respond_with`; this covers the 500s, the 409s that carry a message, the 4xx that echo a workspace path, `GET /missions/{id}` with `status: error` and the hook and discussion errors) and the `message` of every ACP error reply (`reply_error`) go through the same redact-then-cut as `problem.detail` (`tole_core::problem::redact_then_cut`: the process egress set, then at most 4096 bytes, never more than the cap even for a tiny one), and every MCP tool error (`tole_core::mcp_server`, the common sink of `tole mcp`, the MCP transport of `tole serve` and `tole_session_prompt`) is redacted with the process set (`secrets::redact_text`; no length cut there). The `usage.error` and `usage.output_error` of a cron run are redacted with the process secrets before they are written to the run record, so `GET /cron/runs`, `tole cron runs` and the delivery targets read the redacted text (a record written before this change keeps its text). The field stays one string (additive-only wire). Cost, residual: every error response (also a 401) pays one rebuild of the egress set (`approvals::egress_secrets()`), about 0.3 ms at 20 entries and about 13 ms at the 512 cap; a cache per merge generation is a possible follow-up, not done. Not covered, residual: an error that is not the top-level `error` of an answer (a nested field of a body, the SSE stream of a failed turn, a `warning` text), the successful result of an MCP tool (documented above), and the Rust client `tole-client`, which shows what the server sent and was not checked. The `problem` of a prompt answer is redacted with the storage's `egress_secrets()` (`finish()`), the error texts with the process set; in production they are the same set. |
| MCP tool poisoning / rug pull | **control (#599 part 1)** | Each MCP server's tool manifest (names, descriptions, input schemas, canonical and length-prefixed) and version are hashed on every connect and must match the owner's approval in the user plugin lock, or the server's tools are not registered (fail closed: unapproved, changed, revoked and unreadable-lock all refuse). A refused server contributes no other model-visible text either (#680): `register_server_tools` records the admission decision on the session's own `ToolRegistry` (never process-wide, so sessions with different locks in `serve` or the cron loop do not share it), and the host probes extras, offers `mcp_read` and lists or renders `/mcp:<server>:<prompt>` only for servers that registry admitted, and a server with no lock entry, a revoked one, or any server under an unreadable lock is not even started (a stdio server is code). Prompts and resource templates are not part of the manifest hash: they are reachable only from a server whose pinned tools match. Approval shows the full model-visible text, terminal-safe, and happens only in an interactive terminal before the session starts; unattended runs never approve. A project lock can only narrow. Since #679 the lock entry is also bound to the host's own facts, which a server cannot replay: the configured source (`stdio:<command line>` or the url) must equal the approved one, and for a stdio program that resolved to a file at approval, its SHA-256 must equal the recorded `integrity`; otherwise the server is refused before it is started (`source_change` / `binary_change` in the ledger) until it is re-approved, so a program the owner never approved under that name never runs; the same checks run again at connect. A server's stdio process receives only the secrets its approval recorded (`secrets`, the `mcp` grants held then; a project lock can drop names), and only while the `[secrets]` release still binds them to `mcp`. Residual: an approved description is still model-visible text (the description scanner is part 2 of the design); with `TOLE_TOOL_DEF_INDEX=local` (off by default, first-party servers only, #1553, #1554) so is the approved input schema of a tool the model selected through `search_tools`, taken from the admitted manifest or the locked snapshot, at most 8 KiB and 16 levels, strings cleaned, dropped for the generic object when it does not fit; deferring a definition changes what the model sees, never what is registered, the `Write` tier, the approval text or the gate; for a launcher source (`npx -y pkg`, `uvx`, `docker run`) the integrity covers the launcher, not the package it fetches, so pin the package version in the command line (#600 resolves and pins packages). Revocation (#600): `tole plugin approve` and `revoke` refuse under an agent session; `list` and `diff` never start a server the lock would refuse and start nothing under a session; the plugin ledger is compared with the lock, so a lock edited by hand (a revoked entry flipped back, a manifest hash re-pinned) is treated as revoked until the owner approves again. Not protected: the lock and the ledger are files of the owner, so a process that can rewrite both (or a copied binary with a cleared environment) revives a server undetected. Owner commands (#599 part 2): `tole plugin list|diff|approve|revoke` run without a session, write only with a terminal yes or a matching `--hash`, print only redacted, terminal-safe text, and never write a lock that does not read safely; `revoke` blocks the next connect. `list` and `diff` report a binary that changed since approval, which is refused at connect (#679). |
| MCP client servers on server faces (`tole serve`, `tole acp`, #946) | **control + documented residual** | **Who names a server:** only the owner, once, at start-up: the `--mcp-server` flag of `tole serve` / `tole acp` or `mcp_server` in the USER config. A session's profile (user config, `mcp_servers`, #1555) can only leave some of them out, for that session: a child it delegates to without a profile of its own attaches every server the config lists, so the list saves context and is no boundary around a server. No request body, header, ACP `session/new` `mcpServers`, session override, cwd file or project config can add, change or name one: the list is installed once at start-up (`session::owner_mcp`, set-once) and read from nowhere else; No request type carries an MCP field; `SessionOverrides` carries only the server names the profile keeps (a test pins it). `tole serve` and `tole acp` refuse an `mcp_server` that comes from the PROJECT config (a repository file) at start-up, as they refuse hooks from it. There is NO PATH-based auto-preset: the `cora` preset the CLI attaches when a `cora` binary is on the PATH is never attached on a server face, and with no configured server a server session behaves as before. **The lock:** every server goes through the same code as the CLI (`tool_roster::build`): approval bound to source, program binary and secrets (#599, #679, #680), `[sandbox]` profile (#750, #810) and the unattended rule: `tole serve` (no human) counts an `optional` sandbox as `required`, so with no usable backend the server is not started. `tole acp` is attended like the CLI (a live editor user): with `optional` and no backend the server starts unsandboxed, with the stderr warning and a `sandbox_fallback` line in the plugin ledger. An unapproved, changed, moved or revoked server is not started and registers no tool, and no server is ever approved on a server face (approval is a terminal act). **The notice:** a server that is not started is reported once per server in the session log as an `error` entry with `notice: mcp_server_not_started`, naming the server and the lock's own reason (never the server's output, never a secret, redacted again with the process secrets), which a client reads with `GET /sessions/{id}/entries`; the session still opens without it. **The gate:** every MCP tool stays `Risk::Write` (server metadata is never trusted for risk) and goes through the one approval gate, so over `serve` it queues in the approvals queue like any Write; the ReadOnly `mcp_read` resource tool is not offered on a server face, so no MCP surface is ReadOnly. **Residual:** (a) an unsandboxed server is one process per name, shared by every session and client of a `serve` (`conn_key_for` keys by the bare name when not sandboxed), while every session still re-runs the lock gate; a sandboxed server is keyed per session workspace. (b) Owner-controlled allow patterns (`--allow`, a profile's `allow`, `allow_patterns`) such as `mcp_*` let MCP tools skip the approval queue; that is the owner's pre-authorization. (c) An `mcp_server` from the project config stops `serve`/`acp` at start-up (fail closed; a value from the environment or a profile is refused the same way). (d) The `mcp_server_not_started` notice is appended once per distinct server and reason per session log (a resume does not repeat it). (e) An approved server's tools run with the owner's account and whatever its sandbox profile grants (an unsandboxed or `network = host` server can reach anything the account can). A server's output is untrusted model input (fenced like every tool result, but it can still mislead the model). A stdio server's stderr is never inherited (#1543): tole drains the pipe and, only with `TOLE_VERBOSE=1`, shows it on its own stderr one line at a time (`mcp <server>: …`), every control or invisible character escaped visibly, each line cut to 400 characters (at most 1600 bytes of a line are held, so a server that never writes a newline cannot grow tole's memory) and at most 200 lines per server process, so a server cannot write escape sequences (an OSC 52 clipboard write, a redrawn approval prompt) to the terminal; tole's own notes about a server (admission, lazy connect) are its own text and still go to stderr. A prompt injected through a tool result (or a file, or a web page) can ask the model for further Write calls, including more calls to an approved server; those still queue for approval, so the owner approving without reading them remains the weak point. A server that changes what it does without changing its manifest (a backend behind the same tools) is outside the lock, as on the CLI. `tole mcp` (stdio) refuses `--mcp-server`, and neither it nor `--transport mcp` re-exports a third party's tools through its own tool surface (a separate decision); the sessions `--transport mcp` opens with `tole_session_new` use the owner's list like any server session. `POST /missions` and cron runs attach none. |
| Supply chain (deps) | **control** | Cargo Audit + Trivy FS Scan required by rulesets on every PR and push. Since #1253 a licence gate (`cargo deny check licenses bans sources`, `deny.toml`, pinned cargo-deny binary with a checksum) fails on a licence outside the owner-approved allowlist, a banned crate (OpenSSL, aws-lc) or a source other than crates.io (no git dependencies). |
| Resource exhaustion | **control + fixed here (JOB-2)** | Provider request timeout (default 900 s, #1236; 30 to 3600 s through the user config or `TOLE_REQUEST_TIMEOUT_SECS`), subprocess 30 s ceiling, step budget 32, loop guard, read caps; job logs are read via bounded windows on poll (never a whole-log load). Since the 2026-09-18 scan triage, a ReadOnly poll no longer rewrites the log file — runaway log disk growth is bounded by the job's lifetime and clearing a runaway log is an operator action. |
| Session/message tampering | **control** | Append-only JSONL, CAS state transitions, seq monotonicity, torn-line recovery with truncation (#68); compaction never drops entries. |
| Injection via config | **control (MCP shipped)** | `.cora.yaml`/session headers are owner-controlled. MCP servers (#74) add an untrusted surface: server-supplied tool metadata is never trusted for risk tier (everything is Write → approval gate), tool results flow through the same fence/scrub path as native results, and the connection env is scrubbed. Residual: a malicious MCP server controls its own tool descriptions (model-visible) — treat server config as operator trust. |
| Identity & authz of sub-agents | **N/A** | tole v0 is single-agent, single-tenant. MCP servers are external tools, not sub-agents. |
| Human oversight | **control** | Risk-tiered approval gate (every non-ReadOnly call; Destructive never auto-allowed), #68 closed the replay-without-consent hole. |
| Approval text that misleads (a risky call worded as harmless, #1041) | **control + documented residual** | The wording of an approval is built by code next to the gate (`tole_core::action_summary`, `Tool::action_summary`, called by `ToolRegistry::decide`): `kind`, `effect`, `insideWorkspace` and the English sentence come from the tool and code, never from model-written wording or server metadata. `target` and `preview` carry strings the model sent (a path, a command, a profile or participant name, arguments, a file's new lines): they are data, sanitized to one line (control, bidi, soft hyphen, filler, braille-blank and tag characters become visible escapes) and redacted with the process secrets as one text BEFORE they are split and cut (model-sent names are redacted before the 96-character cut too), not validated, and delegation and discussion names are labelled "requested by the model". The `agent_start` and `delegate` summaries and their `describe` text are parsed by the same code `execute` runs (`requested_allow`, `task_text`, `budget_numbers`), so the shown allowlist, task and budget are the ones that run (an unusable `allow` shows the parent's inherited list); the `discuss` summary re-reads its own fields (participants, budget, rounds, question) and `discuss` refuses a malformed input, so for a call that runs it shows the input; a path a file tool would refuse is shown as refused, never as "creates a file", and a resolved path whose name is not UTF-8 is shown lossy and marked, never as refused. The summary never changes `Risk` (the tier stays the authority), a tool without a summary is the neutral "use the tool <name>" with its own description and raw input, and every MCP tool is "use the connected tool <server>.<name>" at `Write`. The TUI prompt shows the summary sentence and then the tool's whole `describe` text, uncut (`describe` of `agent_start`, `delegate` and `discuss` and a connected tool's arguments no longer cut the task, question or arguments), as it always did, so it shows no less than before (the child's allowlist, the resolved repo, the full command). The structured summary, which other clients show, is bounded: a cut keeps head and tail, names the omitted amount, says the whole text is in the row's `description` (redacted, never cut), and sets `targetTruncated` / `previewTruncated`; an allowlist or participant list is one line per entry with a `+N more entries` line, a command keeps the token quoting of `describe`, and an edit shows both the removed and the added lines under the cap. The ACP permission `title` is the summary as one sanitized, bounded line. The stdio prompt prints the summary sentence on a `does:` line before the `what:` text, and neutralizes every value it prints (tool name, description, input preview, sentence) as one line (controls, bidi and zero-width characters, fillers, the braille blank, U+034F, U+FE0F and the tag block become visible escapes); a prompt that cannot be written is Deny. Residual: delegated children's (`dap-`) approvals and webhook events carry no summary (`docs/faces.md`); a client that renders only the bounded summary of a very long command shows its head and tail, so it must show or link `description`; the preview is the model's own data and can be misleading text; a replacement is decided "as of the request": the serve queue holds an entry up to 15 minutes, so the file can change before an allow; homoglyphs are not detected. |
| Guessing, sniffing or replaying the serve credential (`tole serve --auth basic`, #742) | **control (first slice) + documented residual** | One `Authenticator` decides every serve route (REST, event stream, uploads, `--transport mcp`; webhooks keep their signature gate). Basic checks one user against a salted PBKDF2-HMAC-SHA256 hash (at least 10000 iterations, 600000 by default; `tole serve-hash`) that comes from a file or the environment, never a flag and never plaintext, and is held as a role secret like the token; a wrong user, a wrong password and a malformed header get one identical `401` (hash always computed, constant-time compare), failures are limited per IP (`429` after 10 a minute), a credential over 512 bytes is not hashed, a verified header is cached 5 minutes by SHA-256 only, and no credential reaches a log or error. Plain HTTP is refused off loopback unless `--allow-insecure-basic`. Residual: Basic over plain HTTP on a trusted network is readable on the path (TLS terminates at a reverse proxy, which tole does not serve); one user and one password, no scopes (every credential is full authority, approvals included), no identity bound to a session, so a leaked password is a leaked approval authority until the hash is replaced and the server restarted; behind a proxy all clients share one IP in the limiter; an unauthenticated client can still ask for one PBKDF2 run per request up to the limit; the failure limiter is in memory (a restart resets it). OIDC is not built. |
| Unattended approval resume (cron) | **control (#581)** | A parked cron Write runs only after an `/approvals` allow (serve bearer token): the run resumes once, through a `resume` ledger record the fold accepts only for an `awaiting_approval` run of the same job not resumed before (forged or repeated lines are ignored), and the one-shot approval covers exactly the approved call. Denied, expired or lost approvals never run it. A session with a pending approval is never evicted from serve's live map (#979), and an allow that finds neither a live session nor a parked run answers `409`, never `resuming: true`. An unanswered approval holds its session's slot for up to 15 minutes (`EXPIRY_SECS`), so 256 pending approvals make every new session answer `503` until they expire (a self-inflicted denial of service by an already trusted token holder; accepted). Residual: approvals live in serve's memory, so a restart drops them (the run stays `awaiting_approval`; re-run it). |
| Agent self-grants power through cron (P8) | **control (#581)** | An agent creates a job only through `cron_create`, a Write tool registered for session faces at depth 0 outside plan mode (never in a cron run). The host sets `paused`, `created_by = agent`, `creator_allow` (the session's allow list) and the workdir; the input type refuses any other field by name. `allow` must be within the creator's and keeps its deny patterns; a `command:` delivery is refused. A job not saved through `tole cron create`, hand-written lines included, runs only after `tole cron resume` (`enabled_by = cli`), within `creator_allow`, and never as a script; otherwise it is `blocked`. The ledger fold fixes `created_by` and `creator_allow` to the line that created a live job. An agent run whose workdir holds the cron dir is `blocked`, so its file tools cannot write job lines. No config defines jobs. A template pack (#1394) is the owner's tool, not a way around this: `tole pack apply` refuses under an agent session, saves every job paused with no `allow`, and a pack file has no key that could set `allow`, `created_by`, `enabled_by` or `paused` (see "Template packs"). Residual: the ledger file is the trust root, so a process that can write it directly (the owner, or a command the owner allowlisted) can write a line claiming `created_by = cli`. |
| A cron change watch reads outside its workdir, runs a program for a non-owner, leaks what it watches or injects the model (#1392) | **control (#1392) + documented residual** | `tole cron create --watch` makes the check run before the job body. **Jail:** a `file` or `folder` target is a relative path resolved inside the job's workdir by the `file:` delivery rule (no `..`, not absolute, the parent canonicalized and re-checked against the canonical workdir, a symlink as the final component refused); a file is read with `O_NOFOLLOW`, regular files only, at most 16 MiB; a folder is walked with `lstat` and a symlink in it is listed, never followed, at most 5000 entries, a top-level `.tole` and `.git` are not listed, and an unreadable subdirectory is listed as such. **Self-trigger:** `create` and `edit` refuse a watch that contains one of the job's own `file:` deliveries (and an agent job's watch of `.tole`), so a job cannot trigger itself through its own output; a script body or `command:` delivery that writes into the watched folder is not detectable, nor is a symlinked directory or hard link leading back into the watched folder or a case-insensitive filesystem (the save-time overlap check is textual), nor, for a script job, a watched folder that holds the cron dir, and every change runs an agent body (up to `max_tokens`), so anyone who can touch a file in a watched folder can force a run per interval (`cron.daily_token_cap`, the job's `--max-tokens` and the interval bound it). **Owner-only:** a job with a `watch` whose `created_by` is not `cli` is `blocked` (`watch_untrusted`) before the check, so a hand-written ledger line or an agent's job cannot make tole run a `command` watch; `cron_create` refuses the field by name; `create`, `edit` and `resume` refuse under an agent session. **Command:** argv, no shell, through the same launcher as a script job (env scrub, `[sandbox.consumers] cron`, destructive argv refused, the job's timeout, stdout capped at 1 MiB); a non-zero exit is a failed check, never a change. **No content kept:** only a hash, flags and a size reach the ledger (the stdout of a `command` is hashed as raw bytes, and over 1 MiB is a failed check); the names of a watched folder are in the snapshot `<cron dir>/watch/<job>.json` (created 0600, never through a planted link, deleted when the job is removed); the `.env` of a workdir can be watched and leaves one hash. **Injection:** a watch-fired agent run is told the kind, the relative target and the names and counts (or size and hash prefix) of the change as the webhook's fenced JSON string (names stripped of control and Unicode format characters, neutralized and capped, redacted with the process secrets, up to 20 per kind), with `read_only: true` so it never has the Write tools; it reads content through its own jailed `read_file`, never from the prompt. Residual: a file name is text chosen by whoever can write the folder, in the model's context (fenced and capped, as for a webhook payload, but a weaker origin than an HMAC-authenticated payload); the SHA-256 of a low-entropy file can be guessed offline by anyone who reads the ledger (the owner's data dir; `GET /cron/runs` behind the serve token); a directory swapped for a symlink between the `lstat` and the `read_dir` of the walk lists names from outside the workdir (names, sizes and times only, hashed, and shown to an agent run as names), and one swapped between the canonicalize and the open of a `file` watch hashes a file outside the workdir (a hash and a size) - the same window the `file:` delivery has, and the attacker needs write access inside the workdir; a folder fingerprint is size and mtime only (`touch -r` hides a content edit, `touch` is a spurious change); more than 5000 entries blind a folder watch (repeated error runs); the check of a `command` watch can have side effects the owner wrote into it; an older binary ignores `watch` and runs the body every interval, and an older `tole cron edit` drops it (downgrade hazard); every tick of a watch job writes a ledger line and no retention exists yet; a `cron remove` during an in-flight check can leave one orphan snapshot (names only) |
| Forged or replayed webhook (`POST /hooks/<route>`) | **control (#582 part 1)** | Every route needs an HMAC-SHA256 key (`hmac_key_env` or `hmac_key_file`; at least 16 bytes); a route without one stops `tole serve` at startup. Native deliveries (v2, #678) sign `v2\n<timestamp>\n<delivery id>\n<event>\n<body>` (`X-Tole-Signature: v2=<hex>`) and must be within ±300 s, so a capture can neither be replayed under a fresh id nor relabelled as another event; the v1 form (`sha256=` over `<timestamp>.<body>`), which signed neither, is refused. GitHub deliveries sign the body only (`X-Hub-Signature-256`), so their idempotency key is the signed body (`gh:` and its SHA-256), not the unsigned `X-GitHub-Delivery`: a capture re-sent under a new id is `duplicate`. The compare is constant-time, and a failed signature counts toward the source IP's failed-auth limit. Each key is recorded as `hook_seen` in the cron ledger; a repeat is answered `duplicate` and never fires, across restarts too. Unsigned routes (`insecure_loopback`) load only on a loopback bind and answer loopback clients only. **Accepted residual (owner decision 2026-11-12, narrowed by #678):** GitHub signs no timestamp, so a captured GitHub delivery replayed after the 7-day `hook_seen` retention verifies again and is accepted as new, and its unsigned `X-GitHub-Event` header can be changed then: a route's `events` list is not a security boundary for GitHub deliveries (a `filter` on the payload is, since the body is signed). Two distinct GitHub deliveries with byte-identical bodies count as one. Forging a new delivery still needs the route's key. For a route with `allow_writes`, prefer the native scheme (and TLS in front of `tole serve`, which speaks plain HTTP). Native deliveries are not affected: their 300 s window ends long before the retention does. |
| Webhook flooding and oversized bodies | **control (#582 part 1)** | An unknown route (404) or a body over the route's `max_body_bytes` (413, at most 1 MiB) is answered before the body is read. Rate limiting has two parts. The per-route `rate_per_minute` counts accepted deliveries (`hook_seen` records in the ledger), so it survives a restart. Requests with a bad or missing signature are limited per source IP by the existing failed-auth limiter, which is in memory and starts empty after a restart. The fold keeps seen deliveries for 7 days, so memory stays bounded. **Accepted residual (owner decision 2026-11-12):** the ledger file `jobs.jsonl` is append-only and never rotated, so it grows by one line per accepted delivery, at most the route's rate per minute. No rotation or compaction is planned for now. |
| Webhook route defined by a repository | **control (#582 part 1)** | `[hooks]` is user config only: a project config's `hooks` is ignored with a warning, and `config check` marks it IGNORED. The key is named by an environment variable or a file path, never stored in the config. The key file is opened without following a link or waiting on a FIFO, regular files only, at most 4 KiB. The key never appears in errors, logs, responses, `config check` or the ledger. |
| The advisor steers or leaks the run | **control (#587 part 1, core)** | The advisor model comes only from the user config (`profiles.<name>.models.advisor`), and a blank one is refused. Its instructions are fixed; the executor supplies only a capped question. The task contract, the transcript window (the last 12 entries) and the question are each redacted with the process secrets, neutralized (fence markers, control characters) and capped before they are fenced as data. A reply is parsed only for a verdict word (`plan`, `correction`, `stop`) and capped, redacted text; nothing else is read, so an advisor cannot name a tool, grant or budget for the host to act on. A reply without a verdict is a `plan`, never a `stop`. It goes back to the executor fenced as advisory data. Consultations are capped per run (`advisor_max_uses`, default 3, at most 20), and `Budget` makes advisor tokens part of the run's own budget; usage is tagged `role: advisor`. **Part 2 constraints (owner decisions 2026-11-13):** the tool is registered only where the run's meter shares that budget (never an uncounted advisor). The window comes from the host's in-memory view of the transcript, never from a file the model or a child can write. **Part 2 (`consult_advisor`):** registered only in `tole mission` (delegated children included, by their own profile) and cron agent runs. The window is an in-memory copy of what the turn loop sends the run's provider; no file is read. The run's budget is shared: a consultation that cannot fit, or past the cap, is refused before any call. What a call spent is counted even when it fails, and written to the session as `role: advisor` usage, so the run's reported tokens and the cron daily cap include it. The call sends no tools, does not stream and has no fallback to another model. An advisor's own tool call is answered with an error, and nothing runs. Residual: the advisor sees redacted transcript text, so a model provider for the advisor tier receives that text like the run's own provider does. |
| Model routing picks a model or power the owner did not choose | **control (#586 part 1)** | The router returns only a tier (`light`, `standard`, `heavy`); tiers map to models only in the user config (`[router.tiers]`, `profiles.<name>.models`). A project config cannot add tiers or rules or enable routing: it can only set `enabled = false` or narrow `allow_tiers`. A rule's tier that is not declared where it resolves, or an unknown profile, is a load error naming the remedy, never a fallback to another model. No match keeps the configured model. A route has no field for a budget, an allow list or a secret, so routing cannot raise them. The brief reads the task text only for its size and the owner's keywords. Every string a decision records or prints is redacted with the process secrets before it is capped, and `tole doctor` / `config check` show names only. **Part 2:** a new run, mission, delegated child or cron run is routed once, before its first provider call. Only `fact/model` and the redacted `fact/route` record change; budgets, allow lists, plan mode and secrets are built exactly as before (an end-to-end test compares the tools sent with and without a route). An explicit model (`/model`, a cron job's `--model`) is never overridden. A cron run is routed on the job's own prompt, never on a webhook payload, so a delivery cannot steer the model. A broken router stops the run before any provider call. **Server sessions (#945):** a `tole serve` / `tole acp` / MCP session is routed once, at its first prompt, by the same step; the owner's config is read then, a request cannot add tiers, rules or enable routing, a client-set model (`POST /sessions/{id}/model`), a profile's model and a resumed session are never overridden or re-routed, and a config or router error fails that prompt redacted before any provider call. Residual: a rule can route to a costlier declared tier; the run's own budget still caps what it spends. |
| Webhook key or wider power through the `tole hook` CLI | **control (#582 part 3)** | `tole hook add` writes the user config only. It takes the key's source (`--key-env NAME` or an absolute `--key-file`), never the key, so the key stays out of shell history and process listings. No `tole hook` output (list, test, errors) shows a key. `list` does not show its variable or file either; a load error may name them, as serve's does. `allow_writes`, `insecure_loopback` and filters have no flag, so widening a route stays a manual edit (design P8). `tole hook test` is a local dry run whose printed context is redacted and capped like serve's. `--fire` posts only to a loopback `http://` URL, so a signed delivery never leaves the machine through it. |
| A multi-round discussion acts on what a model wrote, drops dissent or overspends | **control (#588 part 2)** | Participants are user-config profiles only, never the built-in scribe or claim-checker; those two run with fixed instructions, no tools and no streaming, and only `[profiles.scribe]` / `[profiles.claim-checker]` in the user config can change their model (an unresolved tier is a load error, never a fallback). Inline participants are provider calls with no tools; a tool call in a reply runs nothing. An independent helper is read-only (plan mode, an empty allow list, the participant marker); when the owner allows it connected tools (#1039, owner-set, never model output) it keeps exactly those, still `Risk::Write`, and the first call of each goes to the owner's approval queue, which is owner-only for a connected tool; "allow" covers that tool for that discussion only: it is recorded in the discussion ledger by the driver, handed to the helpers started later in the same discussion, and ends when the discussion is stopped or closed. Residual: a helper already running at a stop keeps its grants until it ends; a denial is not remembered, so the next helper asks again; the grant is for a tool, not for its arguments. A tool outside the allowance, `Destructive`, an allow pattern (the report tool's own apart) and `--yes` never apply to it, and the host removes the scope variables from the environment of every helper it launches before it sets the launch's own, so a value inherited from the host's environment never reaches one. The variables are not authenticated: a process that can start `tole` with the whole delegation environment (which takes `run_command`, itself approved) could set them, which grants nothing it could not already do. Every reply passes pass 1 (control characters, then secret redaction, then fence neutralization, then the cap) before the ledger records it, and reaches the next model only fenced as data. A scribe reply is read only through the digest validator (every line cites a real entry of its author, every voice appears); anything else is dropped and the round is passed on as its pass-1 text. The claim-checker's checklist is read only through its parser; an unreadable one meets nothing. The gate is computed by the ledger from its own records, so no digest or contribution can report, write, change the roster or call a tool. Every call is reserved in the ledger before it runs and settled after, and charged to the goal's pot the discussion was carved from; a call that does not fit, or `max_rounds`, ends the discussion with an escalation to the owner. A crashed call stays counted. A participant turn or scribe call that failed with the provider's own timeout (and no other error: not an HTTP status, not a malformed reply) is made once more (#756): the retry is reserved and settled like any call, so the discussion budget and the goal's pot still stop it (a retry that does not fit is the budget escalation), the ledger records it as a reservation carrying `retry_of` (the timed-out call) and refuses a second retry of a call or a retry of a retry, and a second timeout fails the turn as before; the checker is not retried, and the gate, `max_rounds` and the dissent rules are untouched. A call that fails with no reported usage after the request may have left (a transport timeout above all, #804) is charged its reserved estimate in the ledger and the goal's pot, like a crashed call, because the provider may have generated and billed the reply before the client gave up: two timeouts cost two estimates and the budget stops the discussion at the cap with the same escalation, instead of running past it unseen; the settle record carries `charged` (`timeout` or `unreported`) so the audit shows why, and `tole audit --discussion` shows retries and charged calls even for a round that never completed. Only a failure that provably came before the request left (refused connection, DNS, a rejected URL, the TLS handshake) stays at 0; the classifier is a closed list of anchored error prefixes and charges anything it cannot place. A settle is final, so a resume never charges a call twice. Residual: the charge is the estimate, not the real bill (a reply longer than the estimate, or billed at a different rate, is still not seen), and a reported usage is trusted as before. Records (512 KiB) and the log (16 MiB) are capped on write and read; the log and its lock are never opened through a symlink. Independent participants (review and critique only) are `consult` children of the delegation tree: read-only, carved from the caller, within the depth and live-process caps and the machine guard; their contribution is the completion report the parent reads with the report caps, then pass 1. A child is started at most once: its reservation (the intent) is in the ledger before it starts, its task is tagged with that call, and its node id is bound after; a resumed driver polls a bound child, and for an unbound intent looks for the tagged child (only among direct children of a goal, or of the session's own node in a delegated child, so a child cannot plant one) before it starts any. uteke round documents hold digests and the contract only, never a raw contribution, redacted then capped. `Driver::from_config` is the one builder that wires them (#717): slug, parent and room are host-built, a failed write is a note in the outcome (never silent, never a change of gate), and without uteke one note says documents are off. Residual: a participant can still argue for something false inside the fence; the checker's evidence rule and the owner's decision are the controls. The number of participants is advice, not a limit (#856): above 8 voices the CLI prints one line on stderr and the `discuss` tool result carries an `advice` array, and nothing else changes, so what stops a discussion that costs too much is still the budget (every call reserved before it runs, a hard cap), `max_rounds` and the reservation of each independent child. The only ceiling is technical and measured: 16 voices, the most whose worst-case round (every voice at the 8000-character cap in 4-byte characters, the digest refused) fits one 512 KiB ledger record; a test writes that record and checks that one more voice would not fit, and a contract above it is refused naming the ceiling. A model-callable `discuss` therefore cannot buy more than its carved budget with more voices; independent participants take their turns one at a time, so more voices never raise the number of live processes. How a discussion is started is the next row. |
| A discussion is started or steered by something other than the owner | **control (#588 part 3)** | Two entry points, both fixed by the owner (`automation-design.md`, "Entry point"). `tole discuss start\|resume\|list\|show` is owner-only: the contract (question, criteria, participants, budget, max rounds) is what the owner typed, nothing a model wrote; participants are user-config profiles, inline, read-only, at depth 0; the budget is a hard cap reserved call by call in the ledger, and the stop at the cap or at `--max-rounds` is an escalation to the owner. `--dry-run` validates and prices the contract without a provider call or a write. The model-facing tools `discuss`, `discuss_status` and `discuss_stop` are `Risk::Write` (each call approved or allowlisted; the prompt shows the question, participants and budget) and are registered only where `delegate` is, so never at the goal's depth limit. The input has five fields and refuses any other; the id is the host's. The budget is carved from the caller's remaining budget in the delegation tree (never more than is left; a crash is charged the whole carve), at most two run at once per process, and the participants must be user-config profiles whose allow patterns the caller's allow list covers, never a built-in role. `discuss_status` and `discuss_stop` reach only discussions the same session started (a host-only tree node, not a task string), never the owner's; status text is fenced and redacted. A stop is the ledger's own `stopped` escalation, so no participant text can start, prevent or delay it. Residual: a model with `discuss` can spend up to the carve it was given on participants' calls, and a discussion whose process died stays open until a stop or `tole discuss resume`. |
| An owner note steers a discussion past its contract, or reopens a closed one (#1078) | **control + documented residual** | `tole discuss resume --note` is owner-only like the rest of `tole discuss` (refused under an agent's session marker; `--dry-run` writes nothing), and over serve it is behind the token and refused with `--plan-mode`; the model-facing `discuss` tools have no such field. The note goes through the question's sanitizer (controls, known secret values, fence marks), is refused over 12,000 characters, and reaches every role as fenced data, never in a system prompt; the gate reads no note. No other key is accepted with it, so it adds no tool, participant, file, round or token. Every refusal comes before the one ledger write. A closed ledger is never written: a new discussion gets the old contract and what the ORIGINAL budget has left, a closed one is continued once (the ledger takes one contract per id, so two notes at once cannot both spend the rest), and helper-tool approvals are not carried over. An older binary refuses the new records by line instead of ignoring them. Residual: a note can persuade the participants, which is its purpose; the earlier discussion's last round is model text and is shown to the round-1 voices as fenced data; secrets the host does not know by value stay in the note. |
| A discussion's web searches leak or steer; a parallel round overspends (#902) | **control + documented residual** | Both are off by default and set by the owner in the contract; neither is a field of the model-facing `discuss` tool, and web searches are not a field of the serve routes either. Web: one tool, `web_search`, run by the host through the search backend the owner configured (`TOLE_WEB_SEARCH_URL` or nginjen); never the built-in public engines, no page fetch, no other tool. Searches are capped per participant for the whole discussion and reserved in the ledger before they run, so a crash or a resume gives none back. The query is sanitized and secret-redacted; results are sanitized, capped and fenced as data; source lines are written by the host and a forged one is defused; a backend's error text is shown to the owner only. Parallel: the calls of a round are reserved in one step under the ledger's lock, all or none, before the first one starts, so calls in flight never exceed the budget; at most 4 run at once. Residual: the model that writes a query has read the question, the criteria, the background files, its persona, the owner's notes, the summary of the discussion this one continues, the previous round, its own last turn and earlier search results; text of any of them that the host does not know as a secret can reach the search backend in a query; a hostile page can try to persuade a participant through its snippet. |
| An agent grows or keeps its own skills (drafts and curator) | **control (#592, #593)** | `skill_propose` is `Risk::Write` and writes only a draft under `$CODECORA_HOME/tole/skill-drafts/<id>/`, outside every skills directory, so nothing can load it; a draft carries its provenance and the taint of any web or MCP content the session consumed, is never overwritten and is decided once. Only the owner makes it loadable: `tole skills drafts promote` shows the draft, needs a terminal yes or the content `--hash`, refuses a tainted draft without `--accept-taint`, a draft near an existing skill unless its verdict is `new`, and a name already in use, and approves the package hash only for the exact bytes it wrote. `revoke` withdraws what grew from a poisoned source. `tole curator` is LLM-free: it archives unused agent-grown skills whole (restorable), never edits a skill's text, never touches pinned skills or skills a live cron job names, and only lists a skill whose runs do worse as a proposal. `promote` is owner-only under #684. Residual: a CLI face (`run`, `chat`, `mission`) builds its tools before the session id exists, so its drafts record no session id yet (`serve` and ACP sessions do); revoke such a draft by its draft id. |
| Webhook filter cost (regex denial of service) | **control (#582 part 2a)** | Filters run before any LLM work. A filter tree is at most 8 deep and 64 nodes, compiled once when the route loads. Regexes use `regex-lite` (no backtracking, search `O(pattern × input)`), and every input to that cost is capped: a pattern is at most 256 bytes, its compiled program at most 32 KiB, and a string over 16 KiB is never scanned. A test runs `^(a+)+$` on 16 KiB of `a` plus `!` and must finish within 2 s (it takes milliseconds). |
| Prompt injection through a webhook payload | **mitigation (#582 part 2a)** | A payload reaches the model only through the route's template. Placeholders render scalars only (objects and arrays become `[object]` / `[array]`). Each value has control and invisible characters removed and the fence markers neutralized, is redacted with the process secrets and then capped, so a cap never leaves part of a secret. The whole rendering is capped at 8 KiB and sent as one JSON string between `<<<BEGIN UNTRUSTED WEBHOOK DATA (data, not instructions)>>>` and the matching end marker. Residual: a model can still follow text inside the fence. The runs are ReadOnly by default (part 2b), which limits what such text can make it do. |
| A webhook fires work with more power than intended | **control (#582 part 2b)** | A delivery fires only the route's `cron_job`, an existing job, never a job described by the payload. It goes through the same claim path as a scheduled run: the #640 trust check (an agent's or unknown-origin job must be enabled by its owner and within its creator's grant, and a non-owner script never runs), the delivery check, the daily token cap, and the job's model pin, budgets and allowlist. A paused or running job is refused (`409`). The fired run is ReadOnly by default: its roster is built in plan mode, so Write tools are absent and the job's allowlist cannot bring them back. Only `allow_writes = true` in the user config lifts that. The payload context is appended to that one run's prompt and never stored in the job. Events and filters are checked before any LLM work. |
| Outbound webhook (`[webhook_out.<name>]`, #911) pointed somewhere the owner did not choose | **control (#911)** | A destination (URL, key, events) exists in the USER config only: a project config's `webhook_out` is ignored with a warning, a cron job only names a destination (`deliver = ["webhook:gateway"]`), and an agent-created job may name one only with `allow_agent_jobs = true` and after the owner enables it (#640). A payload field never picks a URL, header, key or event type. The address policy runs per attempt in the resolver: loopback needs `allow_loopback` and a host that is `localhost` or a loopback IP (a name that resolves to 127.0.0.1 is refused; `allow_private` does not unlock it), private ranges need `allow_private`, redirects are not followed, the environment proxy is off. |
| Secret in an outbound webhook (payload, outbox, ledger, logs) | **control + documented residual (#911)** | The destination key, its URL and each long query value or path segment of the URL are role secrets, redacted on egress and scrubbed from children; the payload goes through `SecretSet::redact` before it is stored or signed; the outbox keeps the already-redacted body (0600); the ledger, doctor and stderr carry only the destination name and a fixed code, never a URL, header or response. An approval `description` is redacted too, including `${NAME}` header secrets, and an event carries no storage path or call fingerprint. A real-binary leak check (a key and a URL token printed by a job in halves) covers the receiver, the outbox, the ledger and stderr. Residual: a value added to the secret set after an event is queued is not re-redacted in a stored body. |
| Model-written `verification` card in a cron run's outbound payload (#990) | **control + documented residual** | The card is parsed by a strict, bounded reader (`webhook_out::verification`): one closed `verification` fence that ends the message (a block quoted mid-draft is text), at most 8 KiB, only the documented fields (unknown keys ignored), at most 10 entries a list, 200 bytes a text and 3 KiB for the serialized card (so it can never push the event past its body limit and blank the summary), control and invisible characters (bidi, zero-width, separators, variation selectors, the Tag block) flattened, every text redacted after JSON unescaping and then cut. Anything else is no card: never an error, never a failed run, and no key in the event. The card names no destination, target or tool and is read by nothing in tole as an instruction; a `command:` delivery gets it only as the data variable `TOLE_CRON_VERIFICATION`. Residual: the claims, sources and scores are the model's own unverified words, so a gateway must render them as plain text and treat them as a hint for the approver, not as evidence. |
| Forged or tampered outbox line (same account) | **control + documented residual (#911)** | The sender re-validates every line before signing: a destination the config does not name, a body naming another destination, an event type the destination does not list, an id that is not the body's, an unknown schema version, a time in the future or past the deadline, an oversized or malformed body is refused and marked dead. Residual: the same account can edit the user config, so a well-formed event for a configured destination can still be appended. |
| A webhook mistaken for authority | **control (#911)** | A notification only says that a run finished or that an approval is pending. It carries no credential, token or link; the decision arrives only on `POST /approvals/{id}/decision` with serve's own credential. A receiver that applies the documented 300 s timestamp window rejects a replay, and a replay cannot grant anything. The notifier on the approval queue cannot change, delay by lock or fail an approval (called after every lock is released, panics caught, an event announced exactly once). |
| Transcript, tool output or error text leaves through the `turn_finished` webhook (#962) | **control (#962, provisional defaults for D1-D10)** | The event is built from a typed `TurnEnd` (a status enum, a fixed code enum, an integer log position) made inside `session/host.rs` by one exhaustive match on `TurnOutcome` with no wildcard arm: every payload string (the final answer, a provider message, a tool name, a stop-gate reason, a storage error) is dropped there and no `String` field exists to hold free text, so adding a variant or a field fails to compile or fails the key-set test. The body is the session id, a status word, `last_seq` and, only when they apply, an approval id read from the approval queue entry (never from the outcome) or a fixed code; at most 1 KiB, refused rather than cut. An id outside its charset or one the redactor would change is not sent (counted, one stderr line with the destination name and `bad_id`). A destination receives it only when it lists `turn_finished` in `events` (user config only; the default is unchanged, so an existing destination gets nothing new); a serve session is the only producer. A real-binary leak check puts a marker in the environment, the prompt, a tool result, the final answer, a provider error message and an unknown tool name, and requires it in no delivered body and in none of the notifier's stderr lines, while a separate assertion shows the marker was in the session log. Residual: the pre-existing `log_outcome` stderr line still prints a provider message, a tool name and a gate reason (a named, older sink); a volatile queue loses queued events when `tole serve` restarts (the receiver reconciles through the authenticated reads); which `status` word appears can be influenced by an agent that causes a failure, a loop or a stop-gate trip (the same trust position as `approval_resolved.status`). |
| A `turn_finished` webhook mistaken for authority or flooding a receiver (#962) | **control + documented residual (#962)** | It says only that a turn ended; it decides nothing (a decision stays `POST /approvals/{id}/decision` with serve's own credential) and selects no persona or session (the receiver's own map does). One event per settled turn, so the rate is the owner's own session activity; the queue is bounded (256 per destination), a full queue replaces the oldest event of the same session instead of growing, one request is in flight per destination, and the producer does no I/O (a push under the queue mutex, panics caught), so a slow or dead receiver never delays a turn or changes its outcome. Residual: delivery is at-least-once with no ordering, so a receiver dedupes on the id. The id (`turn:<session>:<hash>:<last_seq>:<settle>`) is the same across retries and different for every settle of a session within one process; the settle counter is in memory and restarts with the process, so across a restart a receiver also ignores an event whose `last_seq` is not larger than the cursor it holds (a failed turn that appended nothing keeps the previous `last_seq`). |

## Deliberate limitations (documented, not fixed)

- **A granted secret is readable by its consumer's whole child** — since
  #598 `GITHUB_TOKEN` reaches only the `gh`/`git` tools (and the owner's
  hooks and MCP servers) by default, but a user who grants a secret to
  `run_command` hands it to every command the model runs.
- **Workspace width is the operator's choice** — `--workspace /` is
  technically possible and a terrible idea; the flag validates existence,
  not sanity. Documented in CONTRIBUTING.
- **Symlink swap inside `tole-jobs/`** — requires a local attacker with
  write access to the operator's workspace, at which point host
  compromise is already achieved. Jobs dirs are created 0700 to reduce
  exposure; no further control planned.
- **`write_file` parent-component swap (residual TOCTOU)** — the walk
  checks each component with `symlink_metadata`, then the final `open()`
  uses `O_NOFOLLOW`, which protects only the FINAL component. A leaf
  symlink swap is refused; replacing an already-verified parent directory
  with a symlink between the walk and the `open()` is not caught and can
  escape the jail. Exploiting it requires a concurrent local process with
  write access to the workspace, and the model already has full process
  authority through `run_command`/`job_start` (the jail bounds cwd, not
  capability), so severity is low. A per-component `openat` descent
  (`O_DIRECTORY | O_NOFOLLOW`, e.g. via `cap-std`) could close it as a
  possible future hardening; none is planned or promised. Non-unix hosts
  have no `O_NOFOLLOW` equivalent wired (best-effort `symlink_metadata`
  check only).
- **`edit_file` read-modify-write window** — `edit_file` checks the
  quoted content hash against the file it just read, then writes the edit
  through a temp file and an atomic rename. A write by ANOTHER process
  between that read and the rename is overwritten. The window is the
  duration of one temp-file write; closing it would need a lock every
  other writer honours, which editors and build tools do not. Within one
  session tool calls are sequential, so only concurrent outside writers
  are affected.
- **`git status`/`diff` are repo-wide by design** — they take no
  pathspec and run with cwd = the tool's workdir, so they show the whole
  repository containing it; in a monorepo subdirectory that includes
  modified files of sibling directories. This is not a jail escape: the
  jail (#247) applies to `add` pathspecs (no absolute paths, `..`, or
  pathspec magic), and the whole git tool is `Risk::Write` (it runs on the host, so with a command consumer on no host-side code execution is reachable from state a sandboxed command can write: hooks are off for every op, so the owner's own pre-commit and commit-msg do NOT run for a model commit through the tool (a human's own `git commit` still runs them); `core.fsmonitor` is always off, no system gitconfig, no external diff drivers, status and diff never descend into a nested repository; and before every op git is asked which git directory it uses and the tool REFUSES unless that is a plain `.git` directory (not bare, not a linked worktree or submodule) whose config holds only allowlisted inert keys, so `filter.*`, `include.*`, `alias.*`, `core.hooksPath`, `core.sshCommand`, `gpg.*` and every key that can name a program or a file stop the tool whenever and by whomever the repository was created; `add` is refused while the index holds a submodule entry; residuals: a still-running sandboxed process can write the config between the vet and the spawn and get that same call to execute it (the spawned git re-reads the config after the vet; later calls refuse; narrow window), a sandbox-written `.gitattributes` with `* filter=lfs` triggers the owner's global `filter.lfs.*` command on attacker-influenced input, a detached `git maintenance run --auto` (`gc.autodetach`) can outlive the vet, git gets an allowlist environment with `HOME` from the passwd database (a tole started by a sandboxed command cannot redirect its config through `GIT_CONFIG_*`, `XDG_CONFIG_HOME` or `HOME`; the git binary and its `PATH` are fixed trusted directories, never the inherited `PATH`; a grant that holds the passwd home is refused; the identity variables, `TMPDIR` and extra descriptors are not passed on), an owner global `include.path` that points at a workspace file is not vetted, and `GIT_CONFIG_NOSYSTEM=1` can cause "dubious ownership"; #748), so every call
  — reads included — goes through the approval gate.
- **Injection residual** (above) — fences are a mitigation, not immunity;
  the model must still treat fenced content as data.

## Follow-ups (filed)

- Per-call Destructive classification heuristics (from RC-1) — needs a
  design discussion before code.
- MCP (#74, SHIPPED): stdio client live (and a Streamable HTTP client,
  #530, see "Remote MCP servers" below); trust-model extensions applied
  (metadata never trusted for risk, scrubbed env, fenced results). The
  former "remaining surface" items shipped: HTTP transport + server auth
  are `tole serve --transport mcp` (#96/#137, hardened in #136) — see the
  Server surfaces section below. Resource subscriptions remain unshipped;
  that would re-open this document.
- MCP prompts and resources (#213): a prompt template is
  **server-controlled content** — same trust tier as a tool description,
  but it lands as the next *user* message when the operator types
  `/mcp:<server>:<prompt>`, so tole prints the rendered text before it is
  sent, caps it (256k chars) and keeps only text parts. It adds no
  authority: every tool call it provokes still passes the approver.
  `mcp_read` (`resources/read`) is a ReadOnly tool registered only for
  servers that advertised the `resources` capability; the server list is
  fixed at startup (the model cannot name another), URIs are server-side
  (no jail), results are capped and fenced like any tool result. Residual:
  a malicious server can put prompt-injection text in either surface —
  server config stays operator trust, and `mcp_read` assumes a server's
  `resources/read` has no side effects (a spec expectation, not enforced).

## Server surfaces — `tole serve`, `tole mcp`, `tole acp` (#94–#96, #137)

All three faces share one rule set: non-interactive hosts never gain
interactive powers. Concretely: `Destructive` registration is refused
behind a non-interactive approver (structurally absent from `tole mcp`
and serve; ACP is the exception by design — its approvals are genuine
per-call human decisions routed to the editor, so `delete_file` may
register there). The daemon adds (both transports): mandatory credentials (a bearer token,
or Basic with `--auth basic`, #742; refuses to start without one), per-IP auth-failure rate limiting, a connection
cap (32), IO timeouts (30s: header, auth-header, and request-body
phases on the MCP transport — SSE response streaming is never cut),
and the **jail-of-jails** — a client-supplied session
cwd must canonicalize inside the server workspace root (default the
server cwd, `--workspace` override), or a remote client could jail a
session to `/`. Multi-session MCP routing strips the `session_id` key
before the tool sees its arguments, and a no-id registry call with 2+
open sessions is refused (the #138-documented ambiguity refusal,
implemented 2026-10-05) rather than silently executing against the
server-level registry.

## Skills loading (#161/#162)

SKILL.md files are operator-supplied prompt content, loaded into the
system prompt (`--skill`) or served on demand via the ReadOnly
`load_skill` tool (discovery index only — name + description — until
loaded). The surface is the same as `--system`: whoever controls the
workspace `skills/` dir or `~/.codecora/tole/skills/` controls prompt
content; discovery from a compromised repo is prompt injection by
another name. Frontmatter is validated loudly (name/dir mismatch is a
hard error) and bodies are capped (16 KiB) — but content itself is
trusted by definition, same tier as the system prompt. A SKILL.md over
1 MiB is never read (its length is checked first and the read stops one
byte past the cap): it is left out of every listing with a startup note
and `load_skill` refuses it, so a cloned repo cannot exhaust memory with
one huge skill file. A FIFO or other non-regular SKILL.md is refused
without blocking. The approvals file (#591) is capped at 1 MiB the same
way.

**Server sessions (#945).** `tole serve` and `tole acp` sessions load approved
skills from the session workspace like the CLI. Their explicit skill files
are the owner's process-level choice (`--skill`, `TOLE_SKILL`, a profile, the
user config), checked at startup and again at each session creation (regular
file, size and body caps). A `skill` named by the PROJECT config stays refused
on these faces: the config trust binds the config's bytes, not those of the
file it names inside the served repository, so a later `git pull` would change
what loads into every new session without an approval.

**Skill index (#590).** With `TOLE_SKILL_INDEX=uteke` a session lists a
pinned core plus the skills a `uteke doc` index recalls by meaning. The index
only finds NAMES: every listed description and every loaded body is read
from the local skill files, and a name with no local skill is dropped, so a
tampered or shared index entry cannot put text into the prompt; at worst it
changes which local skills are listed. The recall query is the owner-written
`run` prompt, never tool output, so a fetched page cannot steer which
instructions get listed. Every query (that prompt, a model-written
`skill_search` query, a `tole skills search` query) is redacted against the
process secrets before it reaches the index, because `uteke doc search` may
forward it to a cloud store. `tole skills index` sends only
each skill's name, description, status and content hash to uteke, never the
body. Only entries tagged `skill`, with status `approved` and in scope for
the active `--profile`, are recalled; `tole skills retire` keeps a skill on disk
but stops its recall. Skill approval is required by default, so only
owner-approved content loads (below).

**uteke store location (#992).** uteke resolves its home, which holds the
store, the embedding model (`models/`), `uteke.toml`, logs and the server
routing config, from `--store`, then `UTEKE_HOME`, then `$HOME/.codecora/uteke`;
it does not read `CODECORA_HOME`. Every uteke tole spawns (the memory loop,
`uteke_recall`, `uteke_document`, `UtekeSkillIndex` and `UtekeDocIndex`, the
child-agent mailbox cleanup) therefore gets `UTEKE_HOME=<CODECORA_HOME>/uteke`
when `CODECORA_HOME` is set, so an isolated run never reads or writes the store
under the real `HOME`. All of it moves, not only the store: the new directory
holds no model and no config, so the first recall downloads the model (about
188 MB) or fails offline or sandboxed, and an owner with a populated
`~/.codecora/uteke` sees the memory as lost. `tole doctor` warns when
`CODECORA_HOME` is set, `~/.codecora/uteke` exists and `<CODECORA_HOME>/uteke`
does not; the remedies are `export UTEKE_HOME=~/.codecora/uteke`, or copying or
symlinking the directory (at least `models/`). Fail closed: a `CODECORA_HOME`
that is set, non-empty and relative is unresolvable for tole itself (its own
data features skip or error; tole does not refuse to start), so no uteke is
spawned and the caller gets the error `CODECORA_HOME is not an absolute path`
(the mailbox cleanup, which has no caller to tell, just does not run). An empty
`CODECORA_HOME` counts as unset, as everywhere in tole, and uteke keeps its own
default under `HOME`. Residuals: a `UTEKE_HOME` the owner already exported
wins, as a deliberate choice of store; a uteke an agent runs through
`run_command` is not covered (it inherits the process environment, so it is
covered only when the owner exported `UTEKE_HOME` themselves, and the sandbox,
when on, has no `$HOME` anyway); a uteke tole did not spawn (a hook, a
terminal) is outside this control; and the `--version` probe of
`tole doctor` is not pointed at the store, because it opens none.

**Registry approval (#878).** `tole skills fetch <id> --pinned-sha <sha256>`
approves a third-party skill by registry id, and downloads nothing: uteke
0.24.1 returns no skill body (`skill show` is a manifest, the package hash and
a ledger), so the bytes are whatever the owner placed in a skills directory
by a channel they chose. The command computes the package hash over that
directory and refuses unless it equals both the owner's pinned hash and the
hash uteke recorded for the id; the uteke answer is read as a name and a hash
only (the adapter drops everything else) and can only make the command refuse,
never approve or supply text. The ledger line and the approval are those of
`tole skills approve`, with the stated source. Owner only: refused under a
session or child agent (#684) and without a terminal on stdin, with no `--hash`
bypass; no model tool exists for it and a project config cannot reach it.
uteke computes the hash it records from the same directory (`uteke skill
index`), so equality with the pin adds almost nothing when the pin was copied
from `uteke skill show`: the pin must come from a source the owner trusts
independently of the directory, and the success message says only that the hash
equals the pin and uteke's record. File names in the listing the owner reads
before answering are sanitized (no escape, CR or newline survives), so a name
cannot forge or hide a line. The owner-only gate is advisory like every other
owner command (#601): a model with a shell can drive a pty (`script -qc 'tole
skills fetch ...'`) and answer y; the approvals are loaded before the prompt
and saved after it, so a revoke or approve made while the prompt is open can be
overwritten (the same as `approve`); the uteke binary is found by a plain
PATH lookup like the existing adapter. Residuals: the pin and uteke's record are not signatures, so a pin the owner
copied from the same hostile page as the bytes proves only that the bytes did
not change after pinning; whoever can write uteke's library and the skill
directory and also drives the owner's terminal is the owner-equivalent
attacker of every approval. Nothing is executed at approval, and an approval
does not vet what a `scripts/` file does later (normal tool approvals apply).

**Approved-hash loading (#591).** Required by default since 2026-11-11 (owner
decision), so the trust is no longer "whatever is on disk": a discovered skill loads only when
its package (SKILL.md plus every other file of its directory, paths and
bytes) hashes to the owner's approval, recorded by `tole skills approve` in
`$CODECORA_HOME/tole/skill-approvals.json`, outside every workspace. A
skill that is new, edited (any file), or added by a cloned repo is listed
by name only, marked unavailable, with no description, and `load_skill`
refuses it; the body that loads is parsed from the exact bytes that were
hashed. A symlink in a package makes it unloadable. A malformed approvals
file fails startup. `approve --hash` pins the hash the owner reviewed, so a
file changed between review and approval is refused. The approvals file is
as strong as the user's home directory: a process that can write it can
approve anything. The append-only `skill-ledger.jsonl` next to it records each
approval and revoke, and the approvals file stores the ledger's length and
SHA-256 (#879), so deleting, truncating or rewriting the ledger alone makes
every approval refused until the owner runs `tole skills recheckpoint`; a
process that can write both files forges a matching checkpoint. Skills the owner names directly (`--skill`, a profile's
`skills`) are not gated. An approval covers the bytes of the package as
they are when a session starts and loads the skill; it does not vet what a
`references/` or `scripts/` file does when a skill later tells the model to
read or run it (those reads and commands go through the normal tool
approvals). `tole skills approve` shows the files, their sizes and the hash
before it asks; without a terminal it requires `--hash`. With `TOLE_SKILL_INDEX=uteke` the same gate covers
the pinned core, the recalled skills and every `skill_search` hit. The only
opt-out is `TOLE_SKILL_APPROVAL=off` in the environment: there is no config
key for it, and the config schema refuses unknown keys, so a project config
(`.tole/config.toml`) in a cloned repository can never loosen the gate. A
session with unapproved skills prints one startup note (the count and the
fix command, never a description); `tole doctor` warns when approval is
required but the CodeCora home is unresolvable, which means no skill can
ever be approved.

## verify_package (#144)

The ReadOnly registry check before any install answers the
slopsquatting class: hallucinated names surface NOT FOUND with registry
candidates, one-character candidates carry a typo-squat warning, and
registry 429/5xx report `rate_limited` honestly (never "not found").
It is advisory to the model — installs still go through the normal
approval gate (`run_command` Write tier).

## Trust presets (#160, env fixed in #166)

`--trust` / `TOLE_TRUST` presets are pure sugar over `--allow` globs —
they widen nothing structurally: Destructive is never auto-allowed,
write-capable native tools keep prompting under `internal` (`job_start`
included: until #1545 its `job_*` glob allowed it), a deny pattern is final
on every face (serve and cron refuse it rather than queue it, #1546), and unknown
preset names (flag or env) fail loudly. The `internal` glob `mcp_cora_*` reaches
the server `cora` only (#1548): a server name is ASCII letters, digits and `-`,
at most 58 characters (`McpServerConfig::parse`, checked again when tools are
registered), so the first `_` after `mcp_` always ends the server part of a
registry name and no other server's tool can match it or take its name. Two
tools of one server whose names share their first 64 bytes still collide; the
first registered wins and the second is skipped with a warning. A typo'd env value breaks every
invocation with a clear error — deliberately, per the
typo-silently-narrowing-trust rule.

`workspace` (#437) is the one preset that auto-allows write-capable native
tools: `write_file` and `edit_file`, through the path guard
(`write_file@workspace`). Their reach is the workspace jail (root
canonicalized; `../` and symlinked targets refused), and the guard keeps
prompting for every dot-path (a write to `.git/hooks/*`, `.envrc`,
`.vscode/`, `.tole/` or `.github/workflows/` would turn into code execution
the next time git, direnv, an editor or CI runs), for build and task files
(`build.rs`, `Cargo.toml`, `Makefile`, `package.json`, `pyproject.toml`,
`setup.py`, `Dockerfile`, ...), for instruction files tole or another agent
loads (`SKILL.md`, `AGENTS.md`, `CLAUDE.md`) and for scripts (`.sh`, `.ps1`,
...). The guard reads the target the tool reports through
`Tool::approval_target` — the same jail resolution `execute` uses, so a
symlink already in the workspace (`docs -> .git/hooks`) cannot launder a
hook write — with Windows trailing dots/spaces normalized and 8.3 short
names refused; a tool that reports no target fails the guard (prompts).
Residual (#1548, accepted): the guard's decision and `execute` resolve the
path separately (`approval_target`, then `jailed()` again in `execute`), so a
concurrent process of the session (a detached `job_start` job) that swaps a
parent directory for a link to `.git/hooks` between the two can make an
auto-allowed write land on a guarded path inside the workspace (the jail still
holds: the second resolution is checked against the root). Handing the
approved target to `execute` needs a change of the `Tool` trait across every
tool, and only a per-component `openat` descent would also close the open
itself (the parent-component swap above); the session already has that reach
through `run_command` / `job_start`, which the job needed in the first place.
The preset needs an explicit workspace (never the implicit cwd, which
is usually a whole repository) and is refused on a home or filesystem-root
workspace. Residual risk, accepted and documented: an
auto-allowed write can still change ordinary files the user later executes
(a `Makefile`, a script, source code); the preset is for a workspace whose
results the user reviews, not a sandbox. `delete_file` (Destructive) and
`run_command` keep prompting, unlike `--yes`. A project config can name the
preset only after its content was trusted, the same bar as
`allow = ["write_file"]`.

## Command patterns (#438)

`run_command:<argv pattern>` allow patterns match the argv the tool
executes — the same splitter, no shell — so `git status; rm -rf /` cannot
chain a second command (it would run `git` with literal arguments). An
ALLOW compares the program literally (`/usr/bin/git` does not match `git`,
`run_command:*` matches nothing), so an allow can only be as wide as
written. Choose allows with care: `run_command:git *` also allows
`git -c core.pager=… log`, `git config alias.x '!…'` and other ways a
program runs code from its arguments.

A DENY (`!…`) wins over every allow and over `--yes`; it compares the
program by file name, case-insensitively and without a Windows executable
extension, so `/bin/RM` and `rm.exe` do not slip past `rm *`. A deny list
cannot be complete — `env rm`, `sh -c 'rm …'`, `find -exec rm`,
`python -c`, `git -c …`, `make` all reach other programs — so the rule
FAILS CLOSED: while any `run_command` deny is set, a command runs
unattended only when an explicit `run_command:` allow names it (a bare
`run_command` allow or `--yes` is not enough), never when its program is a
known wrapper (`sh`, `bash`, `env`, `sudo`, `xargs`, ...), and everything
else asks the human (refused where nobody can be asked). The ALLOWLIST is
the boundary. Denies travel with allow lists (config, ACP, serve), a child
agent always inherits its parent's denies, and a child's command pattern
must be covered argument by argument by a parent pattern: a parent whose
program token is a glob covers nothing, because for an allow the program is
literal.

## Built-in `routine` defaults, "always allow" and `config onboard` (#1490)

**`routine` preset.** The interactive faces (`run`, `chat`, `resume` with
stdin and stdout on a terminal, and the TUI) add the trust preset `routine`
unless the trust list holds `none`: the `git` tool, `todo_write`,
`write_file@workspace` / `edit_file@workspace` (the guard above, plus any path
with a `target` component) and ten exact `run_command` lines (`cargo build`,
`test` and `check`, each bare or with `--workspace`; `cargo clippy` bare or
with `--workspace --all-targets`; `cargo fmt` bare or with `--all`). No
trailing `*`: an extra argument
(`--manifest-path`, `--target-dir`, `--config`, `-- <path>`) prompts. It is
appended to the effective `allow`, so a `!` deny still wins; headless faces
(`mission`, `serve`, `mcp`, cron) and a run without a terminal never get it
unless they pass `--trust routine`. Unlike `--trust workspace`, it needs no
explicit workspace: the file tools' jail is `--workspace` or else the cwd.
Residual risk, accepted: at a terminal the agent writes ordinary source and
test files and runs `cargo build` / `cargo test` unprompted, and those execute
`build.rs`, proc macros and the tests — code the agent may have just written.
The guard keeps `build.rs`, `Cargo.toml` and `.cargo/` prompting, not
`src/` or `tests/`. This is the code-execution reach of an unreviewed
pull request, granted to a human who is watching the terminal; `trust =
["none"]` removes it.

**Children do not inherit it (#1547).** A child the session starts
(`delegate`, `agent_start`) and a cron job it creates run detached, with
nobody watching. The allow list they inherit is the face's list without the
tail the implicit terminal defaults appended (`trust::child_allows`, wired in
the CLI registry): the owner's own `allow` entries, every `!` deny and an
explicit `--trust routine` / `trust = ["routine"]` (the owner's choice for
every run, headless faces included) are inherited; the implicit defaults are
not, so a child prompts (or, with stdin closed, is refused) for a `cargo test`
or a workspace write the parent ran unprompted.

**"Always" answer.** At a prompt, `a` saves an allow pattern into the USER
config (never the project file) and allows the call. The pattern is derived by
code from the request, never from model text, and shown before the human
answers. It is offered only from a positive list (`todo_write`, `git`,
`write_file@workspace`, `edit_file@workspace`, and a `run_command` as exactly
the argv shown for `cargo` (only its `build`, `check`, `test`, `clippy`, `fmt`,
`doc`, `tree` and `metadata` subcommands, a positive list: `add`, `update`,
`fetch`, `vendor`, `fix`, `clean`, `new`, `init`, `package`, `remove`, `run` and
`install` get no offer) or a bare `ls`, `cat`, `head`, `tail`, `wc`, `grep`,
`rg`, `stat` or `which`, with no `/`, `..`, glob or shell character and none of
the arguments that write a file, read configuration or run a program, `--fix`
and `--allow-dirty|staged|no-vcs` included), never for `Destructive`
(`InteractiveApprover` passes no offer for it, and the TUI request drops one),
only when stdin and stdout are terminals or in the TUI, and never in a process
an agent session started (#684). The edit is textual, re-parsed and must
equal the old config plus exactly that pattern; a profile's empty `allow` is
seeded from the top-level list so the save cannot drop it. Residual risks:

- An exact-argv grant is exact in its arguments, not in what they act on: a
  saved `run_command:cargo test` (or `cat notes.txt`) is replayed by the
  model later, in any repository, after it changed the files that command
  reads or runs. `cargo test` saved once is unprompted code execution for
  every later test file the agent writes: the model-written tests run with
  your rights. Accepted residual risk, as for the `routine` preset above.
- The saved pattern reaches every face that reads the user config,
  `mission`, `serve`, `mcp` and cron included, not only the terminal where
  it was answered.
- The config edit runs under an exclusive advisory lock on the sidecar
  `config.toml.lock` (mode 0600, a symlink is refused, a 5 second bound),
  which every `tole` command that edits the user config takes, so two `tole`
  processes cannot lose each other's edit (#1516). A program that does not
  take the lock (a text editor) can still lose a save made between the last
  re-read and the rename; a change before that re-read makes the edit give up.
- What was typed or pasted before the plain prompt's question is dropped at
  every prompt, with or without `a` (#1516, #1591): the request is printed, the
  waiting lines are read away until none came for 400 ms, the line typed
  without Enter is cleared, and only then is the question printed. Input still
  arriving after 3 seconds, a waiting Ctrl+D, a terminal that cannot be read
  or cleared and one that is not in line mode (`stty -icanon`, where an earlier
  read may have taken later lines too) deny. This reads stdin itself, so it also holds for a terminal that
  is not the controlling one. Not covered: the rest of a paste that pauses for
  more than 400 ms, a terminal that was out of line mode when `chat` read a
  paste and is back in it at the prompt, and Windows, where nothing is dropped.
  The y/N questions of
  owner commands and of the start (a project config, a skill, `tole upgrade`,
  ...) do not have this guard.

**`tole config onboard`.** Writes a comments-only template (no key, so it
switches nothing on for any face), create-only (exclusive create, mode 0600;
an existing file is never touched), after a `y` at a terminal or with
`--yes`, and refuses under an agent session. The first-run hint is one line
on stderr for a human at a terminal; it never reads input or writes.

## Memory loop — decision typing (#143)

The session summary stored by the memory loop keeps its content contract
(first prompt + final answer only — never raw tool output), so the
prompt-injection-into-memory surface is unchanged. What #143 adds is a
TYPE: sessions that executed a Write/Destructive tool are stored with
`--type decision` and a `wrote` tag. The `wrote` bit is derived from the
harness's own tool-risk accounting (durable, session-scoped
`fact.wrote_this_turn` register — set on fresh execution AND
crash-replay, never reset by turn machinery), not from model-asserted
content — the model cannot claim or suppress the decision typing.

## Turn-end stop gates (#145)

`--on-turnend` gates run owner-controlled scripts at the final-message
boundary. Two surfaces are deliberate and bounded: (1) the deny reason is
owner-authored input (the gate script is trusted the same way
`--on-pretool` scripts are — argv-executed, env-scrubbed, timed out; since
#676 a gate is its own `[secrets]` consumer, `turnend`, with no secret by
default, because it usually runs code the agent wrote), and
it enters the transcript as a user-role entry the model will read; (2) the
final-text preview handed to the gate is capped at 8 KiB and never leaves
the host process. Denials are capped at 3 per turn, so a permanently
failing gate cannot livelock the loop — the turn settles durably as
`StopGateBlocked`, visible to replay.

## Cooperative cancellation (#178/#184/#185)

All three server faces expose cooperative turn cancellation: ACP
clients send `session/cancel`, REST callers `POST /sessions/{id}/cancel`,
MCP clients call `tole_session_cancel`. Steering (soft interrupt, #377) goes through the same authenticated faces (`POST /sessions/{id}/interrupt`, `tole_session_interrupt`; detaching, #217, via `POST /sessions/{id}/detach` / `tole_session_detach`, only stops waiting — it never runs or approves anything) and adds no authority: the message is ordinary user-role input to the session, so every tool the steered turn runs still passes the session's approver. Every path sets the same
per-session token; a blocking turn observes it at checkpoints (between
provider calls and tool executions) and settles
`stopReason: "cancelled"` as a normal, durable turn end — the session
resumes as usual. Per the ACP and MCP specs the receiver MAY ignore
cancellation for work that cannot be stopped: a single in-flight tool
call (including `run_command`) is not interrupted; the token is
checked before the next one. Unknown session ids 404; cancelling an
idle session is an idempotent no-op. The `tole_session_*` glob in the
`--trust internal` preset covers the new MCP tool.

## Depth-1 child agents (#171/#174)

`agent_start` spawns a child tole session; `agent_poll` reads its
result. Both are `Risk::Write` (#300): a settled poll consumes the
mailbox (uteke forget + `mailbox_consumed` in meta.json), so the tier
matches the side effect and plan mode drops it (plan mode also drops
`agent_start`, so no child exists to poll). `--trust internal`
allowlists `agent_poll` by exact name to keep the poll loop unattended;
`agent_start` still prompts. The registry enforces a structural depth cap (no
grandchildren), results travel via ephemeral uteke mailboxes, and the
parent-only `--agents-worktree` flag gives each child its own git
worktree. A child's prompt is model/operator-supplied — the same trust
tier as the session system prompt. Child sessions are ordinary durable
sessions: approval gates, risk tiers, and secret redaction apply
unchanged inside them. Since #595 a child does not inherit the parent's
whole environment: it gets the ENV-1-scrubbed env plus only its provider keys
(`child_env::PROVIDER_SECRETS`), so MCP tokens, the serve token and other
secrets of the parent never reach it. Since #598 it also gets its parent's
grant (the secrets the parent's `[secrets]` release binds to some tool,
narrowed by a profile's `grants`), so `GITHUB_TOKEN` reaches it only that way. Consequence: a child cannot use an integration whose secret
lives only in the parent's environment (HTTP MCP servers, `systemone`, web
backend headers).

Typed handoff (#383) and sibling notices (#380) add two child-to-agent
channels, both carrying model-authored text that is treated as untrusted. A
role child gets a Write-tier `handoff_submit` tool that `agent_start`
allowlists by exact name; it can only write one schema-validated, bounded
file at the path the parent chose (the role is fixed by the parent), so it
does not widen what the child may do. Artifact paths and refs are validated
(workspace-relative, no `..`, backslash, colon or leading `-`; plain ref
names), and any handoff or sibling-log text shown to another model is
escaped and bounded. The shared sibling log is a same-user channel between
processes that already share the parent's authority; a forged line can only
add notices, and ids read from it must match the agent-id charset.

The verify gate is cooperative, not adversarial: a child that shares the
parent's workspace can write files under `tole-agents/<id>/`, including
`meta.json` (role, `keep_mailbox`, prompt) and its own handoff, so a
deliberately hostile child can make its gate read `closed`. It gains no
authority from that — it already runs with the parent's approvals and could
report a passing handoff directly. What a forged `meta.json` must never
reach is anything outside the child's own agent dir: the mailbox room is
derived from the validated agent id, never read from the file.

## `systemone_decide` (#172/#173)

ReadOnly tool, active only when `SYSTEMONE_API_KEY` is set
(`SYSTEMONE_BASE_URL` selects the backend — hosted Jev default,
self-hosted compatible). The decision payload sent to the backend is
model-controlled context: treat the System One backend as an external
data flow. The tool executes no writes; results are advisory input to
the session like any other ReadOnly tool.

### Task-list tools (#198)

`todo_write` mutates only the session's task list, which lives in the
write-once session log itself (the tool's result entry is the record; no
side channel, no file). The threat surface equals any Write tool: prompt
injection could rewrite the plan, but the list is data, never executed —
and every revision is auditable in the replay. `todo_read` is ReadOnly.

### Mission mode (#199)

`tole mission` chains normal durable turns autonomously. The risk frame
is unchanged and deliberate: the same approval gates, risk tiers, and
write-once audit apply per chained turn — autonomy does not widen the
boundary. Budgets bound blast radius in time, steps, and tokens
(#201); exhaustion is resumable, never a dead session. The durable cost
report keeps autonomous spend honest and comparable — an unmeasured
mission is an unaudited one. `--verify` gives the operator a
machine-checkable completion condition stronger than the model's own
claim. It runs without approval and usually executes code the agent wrote
(`cargo test`), so it gets the ENV-1 scrub as the `verify` consumer, with
no secret unless a `[secrets]` entry grants one (#676). Destructive tools remain structurally un-auto-allowable in
missions.

### Remote approver trust boundary (#200)

The `/approvals` decision endpoint is the remote trust boundary: it is
behind the same bearer-token auth + rate limiter as every serve route,
and a decision is a one-shot for exactly one queued effect (keyed by the
64-bit fingerprint of tool + canonical input, and spent only by a call whose
SHA-256 digest of tool + canonical input equals the approved one, #1548, so a
fingerprint collision cannot spend another call's grant) — never a blanket
allow. Decisions expire to
denied so a lost connection cannot strand a mission, and every decision
writes a durable audit register naming the approval id, tool, and
verdict. The phone/CLI holder is therefore a full approver: treat the
token as approval authority and scope it accordingly.

### Event streams (#524)

`GET /sessions/{id}/events` is read-only and behind the same bearer token and per-IP auth
limiter as every route; it adds no authority. What it adds is **long-lived connections**: each
open stream pins a connection thread, so streams are capped at 8 per server (the 9th is `429`)
and count within the 32-connection cap, which keeps `/approvals` and `/prompt` reachable while
streams are open. A stuck client cannot stall a turn: ephemeral frames go through a bounded,
non-blocking per-stream queue (a full queue drops frames and reports `resync`), and writes carry
the existing 30 s write timeout. What flows is what the token holder could already read:
durable frames are the log's entries (the same as `GET …/entries`), and ephemeral frames carry
streamed model text, tool inputs and previews, and the pending-approval rows `GET /approvals`
returns. Approvals are still decided only through `POST /approvals/{id}/decision`; the stream
only reports them, and nothing about it can approve, deny or run a tool.

### Phone as approval surface (#202)

uteke-mobile consumes the #200 queue: the phone becomes a remote
approver. The boundary is the serve token — it carries approval
authority, so device compromise equals write access to the box. Locked
down accordingly: the token is a revocable secret (rotate = serve
restart), decisions are one-shot per (session, effect) with expiry to
denied (a stolen device cannot bank future approvals), every decision
is audited on the session, and there is no push endpoint in tole — the
phone pulls, so the attack surface tole exposes is exactly the
authenticated REST face. Scoped device tokens (#1320: per-device,
revocable with no restart, `read-only` or `full`; `tole serve token
add|list|revoke`, see "Device tokens" in `docs/mobile-control.md`) let a
phone watch a task with a `read-only` token that cannot answer an
approval. The deployment guidance is unchanged for the shared token and
for a `full` device token: a dedicated OS user + minimal
`--allow`/`--trust` on the serve process.

### Remote MCP servers (#530)

`--mcp-server name=https://…` connects the MCP client to a remote
Streamable HTTP endpoint instead of a child process. The trust model of
the tools is unchanged: every tool is `Write`, server metadata is never
trusted for risk, results are capped (256k chars) and fenced, and
`--allow 'mcp_<name>_*'` is the operator's way to pre-authorize a server
they trust. What the transport adds:

- **Token handling.** The bearer token is read from `TOLE_MCP_<NAME>_TOKEN`
  only (never from a spec, flag or config file, which get committed and
  printed), re-read on every (re)connect, and sent only to that server's
  endpoint. `TOKEN` in the name also makes the child-process environment
  scrub (ENV-1) drop it from the processes tole spawns. Errors and the
  warnings tole prints never carry it: every reactor error is scrubbed of the
  token, the url and its host (transport errors echo them, and a sloppy
  server may echo the `Authorization` header in an error body). The client
  echoes the NORMALIZED url (lowercased host, default port dropped), not the
  string the operator typed, so the url, its path and query, the authority and
  the bare host are each scrubbed case-insensitively (a server `https://Example.COM:443/x`
  must not surface as `example.com`).
- **Transport safety.** `https` is required; plain `http` only for
  `localhost`, `127.0.0.0/8` and `::1` (lookalikes such as
  `127.0.0.1.evil.com` are refused). A url the client's own parser (the `url`
  crate) refuses, one with embedded credentials, whitespace, a percent-encoded
  host or a backslash is refused (parsers read `\` as `/`, so the host that was
  validated could differ from the host contacted). A redirect to another origin is not followed (rmcp's same-origin
  redirect policy), so a server cannot bounce the token to a third host. The
  url is re-validated at connect time because the config type is public.
- **Disclosure.** Tool arguments and results go to the remote operator, like
  any hosted API; use `--allow` only for servers you would send that data to.
- **Residual: the token is bound to the server NAME, not the url.** A config
  that points an existing name at a different url sends that name's token
  there. The place where that can be abused is a cloned repository's
  `.tole/config.toml`; `mcp_server` is already behind the content-bound
  project-config trust gate above (a changed file is untrusted again), so a
  repo cannot add or repoint a server without the operator approving the
  exact bytes. User-level config and flags are operator trust.
- **Residual: the env name folds case.** `Nginjen` and `nginjen` are two
  server names but one variable (`TOLE_MCP_NGINJEN_TOKEN`), so they would
  share a token. Name servers distinctly; a trusted config is operator trust.
- **Residual: system proxy.** The HTTP client honors `HTTPS_PROXY` /
  `HTTP_PROXY`. An `https` token stays end-to-end encrypted through a CONNECT
  proxy, but a loopback `http` url reaches a proxy in clear unless
  `NO_PROXY` lists loopback.
- **Residual: availability.** A remote server can hang or stream slowly; the
  handshake and per-call timeouts and the connection-eviction contract are
  the same as for stdio, and a transport failure drops the connection so
  the next call reconnects (and re-reads the token).
- **Build.** The HTTP client lives behind the existing `mcp` feature, so an
  embedder or mobile build without it links neither `reqwest` nor the HTTP
  stack. TLS is rustls with the `ring` provider already used by `ureq`
  (installed once, process-wide, unless the embedder installed another).

### Review gate before `git commit` (#534)

While the cora review tools are attached, the `git` tool's `commit` op and
`run_command` / `job_start` running `git commit` ask cora's own commit gate
(`cora hook verify`, cora >= 0.20.0) first and are refused when the staged
diff has no validated review (exit 11) or a blocking one (exit 10). cora owns
the record: its marker is bound to the exact change set of the staged diff, so
tole computes and trusts no hash of its own, and a verdict for another diff
(or an edited index, or a marker older than 24 h) does not unlock the commit.

- **Which repository is asked.** `cora hook verify` reads the staged diff of
  the repository it runs in, so the gate runs it where the commit really
  happens: `git -C <dir> commit` is verified in `<dir>` (each `-C` relative to
  the previous one), never in the session repository. A commit that redirects
  git's git dir or work tree (`--git-dir`, `--work-tree`, `GIT_DIR=`,
  `GIT_WORK_TREE=`, `GIT_INDEX_FILE=`, `-c core.worktree=`) has no directory
  cora can be asked about, so it is refused under `block` rather than verified
  against the wrong index.
- **A guardrail, not a boundary.** The approver is the security boundary. The
  gate makes a cooperating agent do the review step; it does not stop one that
  is trying to avoid it: `sh -c "git commit"`, a script written then run, a git
  alias (`git -c alias.x=commit x`), or other commit-creating porcelain
  (`merge`, `cherry-pick`, `am`, `revert`) are not recognized. Each of those
  still goes through the approver like any other Write call (which `--yes`
  pre-approves). A direct `git commit`
  by a human is not gated by tole (cora's own pre-commit hook is the tool for
  that).
- **The review is self-review.** The reviewer is the model that wrote the
  change (cora's agent-as-reviewer has no LLM of its own). The gate guarantees
  the review ran on this exact diff, not that its judgement is sound, and it
  does not replace the independent CI review.
- **Fails open on tooling trouble, on purpose.** A cora without `hook verify`
  (usage error), a missing or broken binary, or a 15 s timeout produces ONE
  warning and the commit proceeds; locking an agent out because a tool broke
  would only teach operators to turn the gate off. `tole doctor` shows whether
  the gate can work.
- **Only when a review is possible.** The gate activates after both review
  tools are registered. With `--no-auto-mcp`, no cora, or any face without MCP
  servers (`serve`, `acp`, `mcp`), there is no gate.
- **Operator control.** `TOLE_REVIEW_GATE=off|warn|block` or `--review-gate`
  (the flag wins), or the config key `review_gate`. A project's
  `.tole/config.toml` is untrusted input, so the key is merged differently from
  every other one: the STRICTER of the project and user values applies
  (`block` > `warn` > `off`), so a cloned repo can keep or tighten the gate but
  never switch off what the user chose. With only the project layer set, the
  value is used as given, behind the same content-bound trust gate as the other
  security-sensitive keys (a trusted file that says `off` is the user's own
  decision). Flag and env still win over config. The model cannot
  change it (the environment is not model-writable and `cora hook verify` runs
  with the child-env scrub). Child agents inherit the non-secret environment, so they are
  gated the same way.

### `tole setup cora` (#535)

`tole setup cora` runs the fixed command `cargo install cora-code --locked`
(the one constant `tole doctor` also prints; never assembled from user input)
so the review flow can be set up without hunting for the install line. Trust
is that of `tole upgrade`: crates.io is the source, cargo verifies the registry
checksum, tole downloads and executes nothing itself, and `cargo install`
compiles the crate and its dependencies (their build scripts run on the
operator's machine, as for any `cargo install`).

- **Never unprompted.** It needs a `y` at a terminal or an explicit `--yes`;
  without a terminal and without `--yes` it refuses (exit 2). It is a CLI
  subcommand only: no tool exposes it, so a model cannot trigger an install,
  and it is skipped by the config gate like `upgrade`.
- **Idempotent and bounded.** A supported cora is left alone; `--check` only
  reports. The result is verified at `$CARGO_HOME/bin/cora` (not on PATH
  yet, or an older copy may come first), and a result that is still too old
  or does not answer `--version` is an error, not a success.
- **Residual.** Whatever `cora` resolves first on PATH is what tole runs,
  including the auto-attached `cora mcp`; setup warns when PATH still resolves
  a missing or too-old copy but does not rewrite PATH. A prebuilt-archive
  download path is not implemented: `cora-code`'s release layout was not
  verified, and cargo already gives checksum-verified installs.

### Web tools (#215)

`web_fetch`/`web_search` are ReadOnly: results enter context as model
content and are never executed — the exfiltration framing is identical
to any tool output. Fetch is text-only (no JS, no browser), size-capped
(512 KB), content-type allowlisted; search used to require an explicit
`TOLE_WEB_SEARCH_URL` backend (no keyless scraping); since #625 the default
build has built-in keyless search (below), and a build without `web-builtin`
keeps the old rule. A
crafted page CAN steer a mission via prompt injection; the mitigation
is the same as every other untrusted input: tool-result fencing,
approval gates on anything that matters, and mission budgets bounding
the blast radius.

Built-in web tools (#625, the default `web-builtin` feature of tole-cli):
without a `TOLE_WEB_*` backend, `web_search` uses nginjen-lite's keyless
engines (DuckDuckGo Lite, then Bing, then Brave; a non-2xx answer moves to
the next) and `web_fetch` uses its HTML converters, both on tole's own HTTP
client (one client, one TLS stack). The guards stay in tole:
- **Every hop is vetted.** The client follows redirects one hop at a time
  (`get_following_redirects`); each hop goes through `web::vetted_get`,
  which checks the host up front and again in the connection's own
  resolver (pinned, so a DNS rebinding between the two fails closed). An
  https request never hops to plain http, and a hop whose URL carries a
  known secret is refused before it is sent.
- **Fetch:** http(s) only, a URL carrying a known secret is refused, a
  private or loopback host is refused before anything is sent
  (`TOLE_WEB_ALLOW_PRIVATE=1` opts out), robots.txt is honoured (a robots
  failure is fail-open, as in lite), the content type must be text, JSON or
  XML, and the body is capped at 512 KiB (truncated and flagged) and the
  text at 20,000 characters.
- **Search:** the query is redacted with the process secrets and capped
  (512 characters) before it leaves; engine answers are capped at 2 MiB,
  results at 8.
- **Politeness:** `web_fetch` and its robots.txt requests send
  `tole/<version> (+https://github.com/codecoradev/tole)`. The search
  engines get nginjen-lite's own browser-like User-Agent, because they
  block other agents. A host gets at most one request per second.
- **Memory:** the robots cache (64 origins) and the per-host pacer
  (64 hosts) are bounded; no threads.
- **Residual:** the engines see the (redacted) query, and their results
  and every fetched page are untrusted text (prompt injection as above).
  There is no domain allowlist (owner decision): unattended runs use the
  same tools.

nginjen backend (#625 part 2): with `NGINJEN_BASE_URL` and
`NGINJEN_API_KEY` both set, both tools go to that service. The search query
(redacted) and the fetch target are disclosed to its operator, as with the
generic backends.
- **The key** is a bearer token sent only to that backend. No redirect is
  followed, so it never reaches another host. It is a secret-named
  variable, so the process `SecretSet` redacts it everywhere; no error,
  spec or doctor line carries it.
- **The fetch target** is vetted before anything leaves: http(s), no
  credentials, no known secret, and a public host
  (`TOLE_WEB_ALLOW_PRIVATE=1` opts out). The backend resolves the host
  again itself, so as for the generic backend this keeps internal
  addresses from being asked about; it is not a defense against DNS
  rebinding at the backend.
- **Jina:** a result marked `engine_used: "jina"` is discarded, so text
  from a third party tole did not choose never reaches the model.

The order per tool is a `TOLE_WEB_*` backend, then nginjen, then the
built-in tools. `tole doctor` names the lane, never the URL or the key.

Receipts (#1046): `verify_quote` is ReadOnly and wraps the session's own
`web_fetch` tool (a second instance of the same lane), so it adds no fetch
path, no egress and no new disclosure: every guard above applies to its fetch
unchanged. It calls the matcher (`tole_core::receipts`, pure string windows,
inputs bounded: quote 400 words, text 2 MiB) on the fetched text. The text
and the quote are matched as they are (redacting first could make two
different secrets look alike); the matched quote, the url and error text are
redacted with the session's secrets before they are returned, and the matched
quote shows invisible and bidi characters as `\u{..}` escapes. The passage is
cut out of the redacted page, so a secret shape that needs words outside it to
be recognised (`API_KEY=`, a private key header) is masked in it too (#1519); a
passage that cannot be placed there is masked whole. Residual: the output is a
passage of an untrusted page (model content, never executed, as above, and a
skill-draft taint source like `web_fetch`); a `partial` match is evidence for
a human to read, not proof. The instance keeps the page's whole text instead
of the 20,000 characters the model gets from `web_fetch` (#1519): the byte caps
on the read are unchanged (512 KiB, or the backend's 1 MiB envelope), the text
stays in the process, no tool input reaches the choice, and the model still
gets one passage. A page over the 512 KiB cap is cut (the nginjen lane refuses
an answer over 1 MiB instead), so a `none` on it can be a
false negative (the result says when the text was cut).

Fetch backend (#532): with `TOLE_WEB_FETCH_URL` set, `web_fetch` sends the
target to that backend instead of fetching directly (backend only, no
fallback, so behavior is predictable). It stays ReadOnly with the same
model-content-never-executed trust as search. What changes: the **target
URL is disclosed to the backend operator**, and the backend, not tole,
makes the request. tole therefore vets the target first and sends nothing
if it fails: https only, no credentials in the URL, and a host that
resolves to public addresses (`TOLE_WEB_ALLOW_PRIVATE=1` opts out as for
direct fetch). The backend resolves the host again itself, so this keeps
internal addresses from being *asked about*; it is not a defense against
DNS rebinding at the backend, which is the operator's to enforce. Headers
(`TOLE_WEB_FETCH_HEADERS`, same rules as the search headers) go only to the
backend, redirects from the backend are not followed, and errors never
carry a value. The backend's JSON envelope is bounded (1 MiB) and its text
is truncated to the direct-fetch limits. Not covered: what the backend
returns is arbitrary text from the internet (prompt injection as above).

Search backend credentials (#436): `TOLE_WEB_SEARCH_HEADERS` values (with
`${VAR}` references expanded from the environment) are sent only to the
`TOLE_WEB_SEARCH_URL` backend: the search agent follows no redirects, so a
backend cannot bounce the credential to another host. Header names are
RFC 9110 tokens, transport headers (`Host`, `Content-Length`,
`Transfer-Encoding`, `Connection`, `Content-Type`) are refused, a value
with a line break is refused (no header injection), and errors name the
header or variable, never the value.

### Project config trust (#208)

`<cwd>/.tole/config.toml` is untrusted input from a cloned repo: it may
carry `allow`, `trust`, hooks, `skill` and `mcp_server`. Part 2 added the
trust machinery, part 3a wired the startup gate and the low-risk keys, part 3b
applies the security-sensitive ones (`trust`, `allow`, `mcp_server`,
`on_pretool`/`on_posttool`/`on_turnend`, `skill`, `plan_mode`, `no_auto_mcp`,
`no_skills`, `[mission]` `verify`/`verify_timeout`):

- **Content-bound, outside the repo.** The approval is a snapshot of the exact
  file bytes in `$CODECORA_HOME/tole/trusted-configs.json` (default
  `~/.codecora`), keyed by canonical project directory. Any byte change
  (including whitespace or CRLF) makes it untrusted again; the repo cannot
  pre-trust itself. There is no home-less fallback: with no `CODECORA_HOME`
  or `HOME` tole errors instead of writing a store next to the project. The
  home is resolved by ONE shared function (`tole_core::paths`, #344) also used
  for user-global skills and the update-check cache: empty = unset, a relative
  value is refused, and skills / the update check are skipped (never read from
  or written to the cwd) when it is unresolvable.
- **One change at a time.** Trusting and untrusting read and write the store
  under one lock (`trusted-configs.json.lock`, #1572), so a concurrent trust
  cannot write back an entry that another `tole` just removed. When the lock
  stays taken for 5 seconds the command fails and changes nothing. A change
  of `plugins.lock`, the user's or a project's, holds `plugins.lock.lock` next
  to the user lock, and a revoke that was confirmed on an entry that changed
  meanwhile writes nothing. (A project lock, which only narrows, is changed with
  a warning instead when the data directory cannot be written.) Skill approvals take no such lock: a skill revoke
  is also a line in the append-only skill ledger, written first, which blocks an
  approval that comes back.
- **Terminal-safe prompt.** The path, the full content and the diff against the
  previously trusted version are attacker-controlled text shown to a human at
  the decision. Control characters (ESC, CR, NUL, DEL, C1), bidi
  overrides/isolates, line/paragraph separators and zero-width characters are
  printed as visible `\u{hex}` escapes, so the prompt cannot be rewritten.
- **Fail closed.** Without a terminal there is no question: the answer is an
  error naming the file and `tole config trust`. A corrupt, unreadable or
  unsupported-version store is a hard error and is never overwritten.
  `tole config trust` refuses a file that does not validate.
- **Explicit path = intent.** A file named on the command line (`--config`) is
  user intent and does not consult the store. `--no-config` skips discovery,
  the gate and any output.
- **Startup gating.** Every command except `config`, `upgrade`, `setup` and `approvals`
  runs the gate before anything else (before the update banner, session
  creation or provider access). Only `run`/`chat`/`resume`/`mission` with a
  terminal on stdin AND stderr (and not `--prompt-file -`) may ask; `sessions`,
  `status` and the protocol faces `serve`/`acp`/`mcp` NEVER prompt — their
  stdin/stdout are protocol channels — and fail closed with the exact
  `tole config trust` instruction while the command does not run.
- **Vetted bytes only.** The gate reads the file once; that exact content is
  what gets parsed into the settings. The file is never re-read after vetting,
  so a swap between check and use cannot smuggle in other content.
- **No config, no change.** Without a config file nothing is read, printed or
  looked up (not even the trust store location).
- **Secrets stay out.** The API key and serve token are env-only; the schema
  rejects secret-like keys, and `config check` prints only model/base_url
  values.
- **Sensitive keys apply only after trust.** `allow`, `trust`, the hooks,
  `mcp_server` and `skill` take effect through the SAME single startup path as
  every other key: nothing from the file is read into the settings before the
  gate passed, and `--no-config` drops all of them. A config `allow` / `trust`
  list feeds the very same allowlist machinery as the flags.
- **Destructive is never allowlistable via the config.** `allow = ["*"]`,
  `allow = ["delete_file"]` or a trust preset cannot skip the Destructive
  prompt on the interactive CLI (the approver checks `Destructive` before any
  pattern), and on the non-interactive faces the Destructive tools remain
  structurally unregistered. Tests drive the real binary with such a config and
  assert the file survives.
- **Faces that refuse hooks refuse config hooks too.** `serve`/`acp`/`mcp`
  refuse `--on-pretool`/`--on-posttool` (and `mcp` `--on-turnend`), `mission`
  refuses the hooks, `--plan-mode`, `--memory` and the client-session flags
  (`--skill`, `--no-skills`, `--mcp-server`) on every one of these faces. The
  check runs on the EFFECTIVE (post-config) values, so a safety hook or deny
  policy arriving from the file makes the command fail loudly (with a
  `--no-config` hint) instead of being silently ignored.
- **Replace, never merge; booleans only up.** A higher layer replaces a whole
  list key, so a flag cannot be "extended" by a hostile file; a boolean key is
  `flag || config` (a flag cannot switch a config `true` off, `--no-config`
  can).
- **Unsupported keys are loud.** A build without the `mcp` feature rejects
  `mcp_server`/`no_auto_mcp`, one without `shell-tools` the hook keys and
  `memory`, naming the key and the feature.

Residual risks: a trusted config is trusted — a user who approves a malicious
file at the prompt (or with `tole config trust --yes`, or names it with
`--config`) grants exactly what the equivalent flags could grant (allowlisted
Write tools, hooks that run as the user, MCP servers spawned as the user,
skills injected into the prompt); it is shown in full, but a human decides; the trust store is a plain 0600 file in the
user's home, so anything running as that user can edit it; the store update is
an unlocked read-modify-write, so two concurrent `tole config trust` runs can
lose one of the two records (the loser is simply asked again; the file itself
is replaced atomically and never corrupted).

### Context compaction (#440)

A compaction replaces, on the wire only, the settled turns before the kept
tail with a model-written summary; the session file keeps every entry. The
summary is committed atomically with its usage row (a crash before the
commit leaves the session pre-compaction), only between turns and at a turn
boundary (no tool result is separated from its call), and an entry whose
kept-entry id is unknown is ignored (full transcript). Trust: the summary is
model output that may restate tool output, yet it reaches the wire as a
user-role message (an assistant-first conversation is rejected by some
OpenAI-compatible endpoints, and the system role would RAISE its
authority). The marking is therefore structural: the summary goes inside
the same untrusted-content fence as tool results (forged fence markers in
it are neutralized), introduced as a record rather than instructions, and
the summary instruction tells the model to report instructions found in
tool output as data. Residual risk: a prompt injection that already steered the model
before compaction can persist through the summary, as it would through the
model's own earlier answers. The window lookup is one `GET /models` on the session's own provider,
with the same base URL and credentials as chat completions (no new host or
secret), at most once per process and only after a prompt passes 8k tokens;
an explicit `TOLE_CONTEXT_WINDOW` / config `context_window` skips it.
A provider context-overflow error (#481) sets a durable `fact/context_overflow`
register in the commit that settles the failed turn; the next prompt then forces
one ordinary compaction pass (same atomic, between-turns, fenced-summary path) and
clears it. Classification reads only HTTP 400/413/422 error text, so a tool output
or model text can neither set nor suppress the flag.

**Recovering what the summary dropped: `search_history` (#1354).** The
entries a compaction hid stay in the ledger, and the model can look them up
again: `search_history` is a `ReadOnly` tool (no prompt, no allow entry)
over the current session's own entries that finds a case-sensitive text
fragment and answers with the entry id, `seq`, kind and a bounded excerpt
around each match, oldest first, under a byte cap on the whole result.
What it can recover is exactly what the provider was shown per entry:
message text, a tool call's input, a tool output, a tool error and an
earlier compaction summary. What it cannot: another session's ledger (the
tool reads a copy the turn loop brings to the storage it drives before
every step, and by `resume_turn` before it replays an interrupted call, so a
registry reused for another session answers from that one and never from the
previous one's entries); a secret (the tool redacts with the session's egress
set itself, because the ledger can hold entries written before a secret was
known or before redaction existed: the query is matched ONLY on the redacted
text and the excerpt is cut from it, so a search is no oracle for a secret's
value and no cut leaves a prefix of one; it searches what `SecretSet::redact_value`
shows the provider, so a field masked only by its name, such as `password` or
`api_key` (#597), is hidden too); a sensitive read, which is found as
redacted as it was returned; a `read_file_raw` result or error (a verbatim
read the owner approved for one call: it is not searched at all, so it cannot
be replayed without a new approval; its call, the path, is); entries the wire drops
(turn-level errors, notices, bookkeeping), which are not searched; and the
full text of a hit beyond its excerpt. An excerpt is one safe line (control
and bidi characters, the line separator and the zero-width space show as
`\u{..}` escapes, the approval prompts' rule). The result is a tool result like any
other: it settles through the same commit redaction and reaches the wire
inside the untrusted-content fence, so an old user message or tool output a
search finds is data to the model, never an instruction (a forged fence
marker in it is neutralized); the tool's own earlier calls and results are
skipped, so a hit is always an entry of the ledger itself, never one of the
tool's results.
One limit: the MCP server route with a `session_id` (`mcp_server`) runs the
tool with no turn, so nothing syncs first and the session answers from its last
sync (the start of its last step): without the entries committed since and with
the secrets known then. It never reads another session, since each session
resolves to its own registry and copy.
Residual risk: an instruction that already steered the model can be found
and followed again, as it could through the summary or the model's own
earlier answers.

### Global session index (#439)

`$CODECORA_HOME/tole/sessions-index.jsonl` maps session ids to session files
and cwds across projects. It holds no conversation content (previews are
read from the session file at list time), is created owner-only (0600), is
append-only (one `write` per line; a torn or foreign line is skipped, never
fatal) and is best effort: a failure never affects a session, and
`TOLE_NO_SESSION_INDEX=1` disables it. The index never moves a session
across projects: `resume <id>` for a session of another project REFUSES and
prints the command to run in that project, because this process's workspace
jail, project config and trust were resolved for the current directory and
would otherwise act on the wrong tree. Anyone who can write the index can
already write the session files it points to (same home).

### Image input (#212, #559)

Images are **user-supplied input, never a tool**. Input paths: `--image` on
`run|chat|mission`, `/image` in `chat` and the TUI host's pending images (any
turn, #559), and ACP `image` content blocks (#559). Every path ends in the
same resolver: a file path must canonicalize inside the workspace jail
(symlink and `..` escapes refused), inline bytes (a `data:` URL or an ACP
block's base64 `data`) are decoded, capped at 10 MiB and spilled
content-addressed to `$CODECORA_HOME/tole/images/`, and the type is sniffed
from the bytes (PNG/JPEG/GIF/WebP only). An ACP client's declared `mimeType`
is not trusted and its optional `uri` is never read, so a remote client
cannot name a host path; one bad image refuses the whole prompt instead of
being dropped silently. The log records only the reference (path, mime,
size, FNV-1a hash); every request re-reads the file and re-checks jail and
hash, so a swapped file is reported, not sent.

The image **content** is untrusted: text rendered inside an image can carry
instructions exactly like a fetched web page or a tool result, and the same
mitigations apply (approval gates on anything that matters, budgets). The
spill dir grows with each distinct inline image and is not pruned (same
home as the session logs; an operator cleanup).

**No model-callable image tool (decision, #559).** Tool results are text in
the OpenAI-compatible format, so a `read_image` tool would need an
attributed user message committed by the harness at a safe point, plus its
own threat-model entry (a model-chosen path, an injection channel the user
did not pick). Until a follow-up issue makes that case, the model cannot
pull images on its own.

### TUI `/export` and `/copy` (#463)

`/export` writes the session transcript to a file. Transcripts hold tool
output and can therefore hold secrets, so the file is created owner-only
(`0600`). Since #596 the entries it renders are the log's redacted form, so a
known secret value never reaches an export of a session started after it; a
session logged before #596 keeps its raw lines and exports them as they are. The target is
workspace-jailed (canonicalized parent, symlink-safe, `..` and outside paths
refused), an existing file or symlink is never overwritten or followed
(`create_new`), and the only directory it creates is `.tole/exports/`, level
by level with a jail check each time. The HTML page escapes every piece of log
text, carries no script and no external resource, and sets a
`default-src 'none'` CSP, so a hostile tool result or model answer is inert
text when the page is opened. `/copy` writes one OSC 52 sequence whose payload
is only base64 of the last answer (capped at 64 KiB), so answer text cannot
inject terminal escapes; what the terminal does with the clipboard write is
outside tole (some terminals ask first or ignore it).

### TUI themes (#463)

A theme decides how the approval prompt and error notes look, so it is an
input an attacker would like to control (a prompt drawn invisible, or styled
like a harmless line, gets a Write approved by accident). Three rules close
that: (1) the theme is read from the **user** config and the environment only;
`config::layered` drops a project config's `[tui]` table (which still parses,
so the file loads), startup prints one warning and `tole config check` marks
the keys `IGNORED`. (2) The theme vocabulary cannot hide text: no background
colors at all, no hidden / reversed / blink modifier, so the worst a user-set
theme does is choose a foreground color. (3) The approval and note roles are
critical: never dim and bold in every custom style. A foreground color close to
the user's own background cannot be detected and is not rejected; that choice
is the user's. Theme values are plain config strings: no code runs, and the
values shown in notes pass through the TUI sanitizer. An invalid value falls
back to the built-in default instead of aborting.

### TUI keybindings (#463)

A key map decides what a key does, so it is an input an attacker would like to
control: rebinding `y`, `n`, Esc or Ctrl+C would intercept an approval answer
or the cancel key, and a project config that rebinds keys could make a
familiar keystroke do something else. Four rules close that: (1) the keys are
read from the **user** config only (no environment variable): `config::layered`
drops a project config's `[tui]` table, startup prints one warning and `tole
config check` marks `tui.keys` `IGNORED`. (2) The set of actions is closed and
convenience only (tool-output and reasoning toggles, pickers, cycling,
newline, queue, history); sending, cancelling, approval answers and typing are
not actions. A binding must carry Ctrl or Alt (or be a function key), and
`y`, `n`, Esc, Ctrl+C, Enter, Backspace, Tab and the keys a terminal cannot
tell apart are refused. (3) At an approval prompt (and in a picker) the keymap
is not consulted: only `y`, `n` (plain, no Ctrl/Alt), Esc and Ctrl+C act, so no
table can intercept or swallow them; the dispatcher also refuses to map those
keys, bare characters, Tab and bare Enter whatever the table holds. (4) An
invalid or clashing table falls back to the whole default keymap with one
note; it never aborts and never leaves a key half-bound. Key values are plain
config strings; they pass through the TUI sanitizer when shown in a note.

### Profiles (#584)

A profile (`[profiles.<name>]`) names a persona, an allow list, skills, a
memory room and models, so it is an input an attacker would like to control: a
cloned repository that defines `profiles.coder.allow = ["*"]` would pre-approve
every Write for anyone who runs `--profile coder` there. Profiles are therefore
read from the **user** config only: `config::layered` drops a project
config's `[profiles]` table, startup prints one warning and `tole config check`
marks it `IGNORED`. A profile cannot widen what the existing rules allow:
`Destructive` stays unallowlistable, plan mode and the face refusals apply as
for the flags, and its values sit below the per-key flags. Secrets are never
stored in a profile: `grants` holds environment variable NAMES (a value-shaped
entry is a config error that does not echo it), and the secret-like-key guard
applies inside profile tables too. Dormancy is structural: resolving a profile
reads that profile's persona file (bounded to 64 KiB) and nothing else; no
process, provider call or memory read happens for any profile. The persona
becomes the system prompt and reaches the provider like any other system
prompt (secret redaction applies, #595).

### Delegation tree (#585)

`tole_core::delegation` holds the caps that replace the depth-1 rule for the
CLI faces (`run`, `chat`, `mission`) and, since #994, server sessions: there the agent tools are `delegate` /
`delegate_poll`, with `agent_start` / `agent_poll` kept as deprecated aliases
for one release. Server sessions (`tole serve`, `tole acp`) have the same
tools since #994 (see "Server sessions delegate (#994)" below), and cron jobs
register no agent tools, so an unattended run cannot delegate at all. All the caps sit in one module so no caller can skip one:
- **No budget multiplication.** A child's tokens and steps are carved from its
  parent's remaining budget and its deadline is never later than the parent's;
  a running child's whole carve stays reserved, so any number of children
  share one root pot. A spawn with nothing left is refused. Unknown usage is
  charged in full, so a crash cannot refund a budget it may have burned: a
  child whose process is gone is charged its whole carve unless the host
  measured less, a budget stop is charged its whole carve, a settle never
  goes below what the node already reported, and a node's reported own
  spend can only grow. Only a child that never started refunds everything.
- **Depth** is 2 by default and can never exceed 3 (`max_depth` outside 1–3 is
  refused when the goal opens); a node at the limit cannot delegate.
- **Authority only narrows.** The child allowlist is the profile's patterns
  that a parent pattern covers, plus every deny of both; uncovered patterns are
  dropped and recorded. A `consult` node cannot spawn an `execute` node or take
  a write lease. Its process runs in plan mode (no tool that changes the workspace), so it cannot write by itself either.
- **One writer per path.** An `execute` node takes a write lease before
  writing; a lease conflicts with any live lease on the same path, an ancestor
  or a descendant, and the first lease in log order wins a race. A lease path
  must be absolute and lexically normal (`/a/b`: no empty, `.` or `..`
  component, no trailing slash); any other spelling is refused, never
  rewritten, so `/w/src/../src/a.rs` cannot dodge a lease on `/w/src/a.rs`.
  The module does no filesystem access: the host must canonicalize paths
  (symlinks, `..`, case folding) before asking for a lease.
- **Mandatory report.** A run settles `done` only with a report (summary;
  changed files need a diff ref and the checks run) and no unsettled children;
  otherwise `incomplete`, with the reasons in the log. A terminal record is
  never overwritten.
- **Audit.** The tree is an append-only log (spawns, budgets, allowlists,
  workspaces, sessions, leases, reports); dead processes settle `interrupted`
  and queued children of a settled parent `cancelled` on recovery.
- **The fold re-checks every spawn.** The host launches what the log records,
  so the fold itself ignores a spawn record that breaks a cap: an unknown or
  settled parent, an id that is not the parent's next, a depth past the goal's
  limit, `execute` under a `consult` parent, an allow pattern no parent
  pattern covers or a parent deny missing, an empty budget, or a budget or
  deadline past what the parent can still carve at that point of the log. A
  settle is never charged below the node's reported own spend, and a budget
  stop always its whole carve.

The report and the summary are model-authored text: they are recorded and
shown, never executed or trusted as instructions.

Launch contract (#585 part 2): a delegated child carries the log path and its
node id (`TOLE_DELEGATION_LOG`, `TOLE_DELEGATION_NODE`; the log must be
absolute, the id charset-checked, with no leading, trailing or doubled dot) and
its real depth. An agent dir is only ever one plain component under the agents
dir (`agents::agent_dir` refuses empty, `.`, `..`, leading-dot and
separator-bearing ids). It takes allow patterns and trust presets ONLY from the flags its
parent passed (parent ∩ profile): its profile's `allow`, the config's
`allow`/`trust` and `TOLE_TRUST` are ignored, since any of them could be wider
than what the parent granted. `[delegation]` limits come from the user config
only.

The delegate tool (#585 part 3, `crates/tole-cli/src/delegate.rs`) adds:
- **Structural depth.** The tool is registered only where the tree says the
  session's node may delegate; a classic `agent_start` child and a delegated
  child at the goal's depth get no agent tools.
- **Authority.** The child runs as `tole mission` with `--allow` = parent ∩
  profile (and, per the launch contract, nothing else).
- **Secrets.** The child keeps its provider keys plus the parent grant ∩ the
  profile's `grants`; the parent grant is the set of secret-named variables
  the parent process holds. Every other secret-named variable is scrubbed.
- **Budget.** The carve becomes the child's `--max-steps`, `--max-minutes`
  and `--max-tokens`. A settled or recovered child is charged what its session
  usage records say, and its whole carve when they cannot be read. The records
  live in the child's agent dir, which the child can write: a hostile child
  could understate its usage there, within its carve (the same cooperative
  model as the handoff file).
- **Known limit: the root session's own usage is outside the goal budget.**
  The tool cannot read the root session's usage records, so the root reports
  zero own spend when it delegates; only its children's usage is carved and
  charged. A child's own spend is measured.
- **Writers.** An `execute` child's write lease is taken on the canonicalized
  directory it works in (its worktree, else the workspace), checked before it
  spawns. In place, the pre-check refuses a writer when any lease overlaps the
  workspace (a second writer in the same workspace is refused). With
  `--agents-worktree` each writer gets a fresh worktree under
  `.tole-worktrees`, so the pre-check refuses it only when that directory or an
  ancestor of it is leased (someone writing the whole workspace); sibling
  worktrees run in parallel.
- **Machine guard.** Past `[delegation] max_live_processes` a spawn is recorded
  `queued` and started by a later delegate or poll, strictly in log order: a
  new spawn joins the queue behind older ones, and a queued writer whose
  workspace lease is taken holds the queue until it frees. An exited but
  unreaped child process (a zombie) counts as gone, so its slot frees on the
  next delegate without a poll. The file kept next to the log for a queued
  spawn holds only what carries no authority (role, artifacts to read, mailbox
  choice): allow list, budget, depth, mode, task, workspace and profile are
  read back from the node the tree recorded and the secrets are recomputed, so
  a queued sibling cannot be widened through that file.
- **One canonical root.** The host canonicalizes the session root once; the
  log key, the agents dir, the agent dirs recorded in the log and every poll
  lookup use that one value, so a symlinked or `..` workspace path still
  finds and settles its children.
- **Completion report (#585 part 4).** A delegated child gets the
  harness-owned `delegate_report` tool (its parent adds exactly that name to
  its allow list, like `handoff_submit`). It writes ONE report, at most 64 KiB,
  to `<agent dir>/report.json` (`TOLE_DELEGATION_REPORT`): created new, never
  through a symlink, a second submission refused. Every field is capped and
  control or invisible characters are escaped. The PARENT reads the file when
  it settles the child (on poll, or on the next delegate for a child whose
  process is gone): only through a plain agent dir at its canonical path,
  without following a symlink, with the size cap applied before parsing, and
  cleaned again. It records the report in the log itself; the child never
  writes the log. A child that ends without a complete report settles
  `incomplete` with the reasons; a missing, oversized, symlinked or invalid
  report counts as none, and a child whose agent dir is not plain is charged
  its whole carve. The report reaches the parent model only between fence
  markers it cannot contain, labeled as data, not instructions.
  Every file the parent reads from a child's agent dir (the report, its
  session files for usage, and `agent_poll`'s pid, meta, log and handoff) is
  opened with `O_NOFOLLOW | O_NONBLOCK` and checked to be a regular file on the
  open descriptor, with a size cap before reading: a FIFO or symlink planted
  there is refused at once, so a child cannot block its parent (which settles
  children under the delegation log's exclusive lock) or point it at another
  file.
- **`tole audit` (#585 part 5).** Read-only: it opens only the delegation log
  in the data dir (never child-writable), without the host lock and without
  repairing a torn line, writes nothing, reads nothing from the children's
  agent dirs and makes no network call. Its output is bounded and redacted:
  the task is one capped line (never the full prompt), report summaries and
  reasons are capped, control characters are dropped, and every string passes
  through the process `SecretSet`.
- **Where the files live.** The log, its lock and the queue files live in the
  tole data dir, `<codecora home>/tole/delegation/<hash of the canonical
  workspace root>/`, outside every workspace, so a child's jailed file tools
  cannot reach them; children get the log's absolute path in
  `TOLE_DELEGATION_LOG`. What a child can still write is its own agent dir
  under `<workspace>/tole-agents/<id>/` (its meta, log and session records:
  usage understatement within its carve, see Budget) and, like any session,
  whatever its allow list and approvals let it touch. A child with an approved
  or allowlisted `run_command` could write the data dir like any other path
  outside the jail; that is the same authority it already holds, and the fold
  still refuses any spawn wider than its parent.

### Delegation resource guard

`tole_core::resource_guard` (owner requirement: delegation must never
overload or crash the server) decides whether a delegated child may start on
this machine. The `delegate` tool calls it before every launch, in the drain
that `delegate` and `delegate_poll` share, so both spawn levels (depth 0 and
1) get it. A child waits in the queue, never fails, while: the
machine-wide count of live delegated children (every goal and session) is at
`machine_max_live`; the last start was less than `spawn_interval_secs` ago;
free memory is under `min_free_memory_mb` plus `child_memory_mb` for the new
child and each one still ramping up (a cgroup v2 `memory.max` counts, so a
container's limit wins over the host's free memory; its use is the working
set, `memory.current` minus `inactive_file` of `memory.stat`, so page cache
left by builds does not starve the queue, and all of `memory.current` with
a startup note when `memory.stat` is unreadable); the one-minute load per
CPU is over `max_load_per_cpu`; less than `min_free_pids_percent` of the
process-id limit (cgroup `pids.max`, else `pid_max` against the threads in
`/proc`) is free; or the data
dir, workspace or worktree filesystem has less than `min_free_disk_mb` free
for an unprivileged user. A probe that cannot be read is skipped with one
startup note, so on another OS the guard degrades to the count and interval
rules instead of blocking forever. Delegated children run at niceness
`child_nice` (never lowered below the parent's). The thresholds are
`[delegation]` keys of the user config only, bounded (zero, negative or
absurd values are config errors), so a cloned repository cannot loosen them.

The census comes from one registry per machine,
`<data dir>/delegation/machine.jsonl` (`crates/tole-cli/src/machine_guard.rs`):
every delegated child registers its `{pid, start_time}` lease when it starts,
under `machine.lock`, which is only taken while a delegation log's lock is
held (one order, so no deadlock) and held for the census, the probes and the
spawn. A lease that is dead (including an unreaped zombie) no longer counts,
so a child that died without being settled frees its slot; "ramping" means
started less than 30 seconds ago. The registry is opened without following
symlinks or blocking and read up to 256 KiB. Like the log, it is outside every
workspace; a child allowed to run commands could forge entries, which can only
make spawns wait. A wait on the head of the queue holds the queue (strict
FIFO). The `delegate` and `delegate_poll` replies carry each queued spawn's
`queued_reason` and `waited_secs`, and `tole doctor` prints the headroom
against every threshold and warns about a spawn queued longer than 10 minutes.

### User config (#433)

`$CODECORA_HOME/tole/config.toml` (default `~/.codecora/tole/config.toml`) has
the project config's schema and sits below it in precedence. It is **not**
trust-gated: it lives in the same directory as the trust store, so anyone
who can write it can already write trust records (or set `CODECORA_HOME`).
It is still bounded and validated like a project file (64 KiB, strict
schema, secret-like keys refused), `--no-config` ignores it, and every face
that refuses a hook / skill / MCP server from the command line refuses it
from the user config too, naming the user config as the origin.

### Scheduled jobs (#579)

Cron jobs live in the user's data dir (`$TOLE_CRON_DIR`, default
`<codecora home>/tole/cron`), never in a repository. Unattended agent runs
pre-authorize Writes only through the job's `allow` list; anything else is
parked in `/approvals` (`tole serve --cron`) or refused (`tole cron tick`),
never auto-approved. Run output is redacted with the process's secret set
(env secrets and web-header secrets, #595) before it is written or
delivered. Delivery targets: a `file:` target is a relative path that must
stay inside the job's workdir (no `..`, no absolute path, no symlinked
target, the parent re-checked after canonicalizing); a `command:` target is
argv (no shell, destructive argv refused, scrubbed env, 60 s timeout) and is
trust-gated: only a job whose record says `created_by = cli` (saved by a
human with `tole cron create`/`edit`) may run one, any other job is
`blocked` before it runs. A change watch (`--watch KIND:TARGET`, #1392) is
the owner's too: a job with a `watch` whose `created_by` is not `cli` is
`blocked` (`watch_untrusted`), because its check reads the workdir or runs a
`command` before the body. A watch target is resolved inside the workdir by
the same rule as a `file:` target, nothing but a hash, sizes, names and times
is kept, and an agent run it fires gets metadata only, read-only (see the
table row and `docs/automation-design.md`, "Change watch"). `cron.daily_token_cap`, `cron.max_concurrent`,
`cron.timezone` and `cron.tz_source` are read from the user config only, so
a cloned repository cannot change them. A job's zone name is validated
before any file is read and resolves only inside the zoneinfo directory
(alias links included, nothing outside, no FIFO, at most 512 KiB). A job's skills (`--skill`) and profile (`--profile`) are validated on
save and again when a run is claimed: a skill that is gone or broken, or a
profile the user config no longer defines, records the run `blocked` before
any token is spent. Saving a job also pins each skill's content (a hash of
the skill package for a name, of the file for a SKILL.md path, and of each
profile skill): an unattended run never follows instructions that changed
after the owner chose them (a `git pull` in the workdir, a cloned repo's
`skills/`). A changed skill blocks the run (`skill_changed`) until the
owner re-pins it with `tole cron edit --skill` (or `--profile`); editing any
other field keeps the pins. Under skill approval (required by default) a skill
named by name must also be an owner-approved package (#591), else the run is
`blocked` (`skill_not_approved`). A profiled run auto-approves a Write only when both the
job's `allow` and the profile's `allow` cover it (never wider than either),
and gets the secrets `Profile::granted(job grants)`: a job grants none, so
a profile's `grants` give a cron run nothing. `GET /cron/runs` sits
behind the `tole serve` bearer token like every other route.

An `allow` on a parked cron call resumes the run (#581) through a
`resume` ledger record. The ledger fold accepts it only for a run that
settled `awaiting_approval` for the same job and was not resumed before, so
a hand-written `resume` line cannot revive a finished run or run a parked
one twice. The resumed turn gets no new prompt and the approval is a
one-shot for exactly the approved call; without an allow (denied, expired,
lost with a restart) the call parks again and never runs. An allow does
not run the call by itself: the call runs only if the resumed model makes
that same call again, otherwise it never runs. The continuation runs
under the job's model pin, step budget, token budget and time limit, each
counted for the continuation alone. The session file sits in the job's
workdir, which the job can write. `JsonlStorage::open` therefore opens it
once and uses that handle for the replay, the torn-tail repair and every
append, never re-opening the path. On unix that open never follows a
symlink at the last path component and never waits on a FIFO, and on
every platform the handle must be a regular file. The `.lock` sidecar and
compaction's temp file and reopen are opened the same way. The resume uses
`open_bounded` (64 MiB cap on the handle), so a file swapped for a symlink
or a FIFO after an earlier check is refused at the open. A directory on
the path (`.tole` or `.tole/sessions`) swapped for a symlink is covered on
unix too (#639): the storage resolves its directory once, walks the
canonical path from `/` with `O_NOFOLLOW | O_DIRECTORY` at every
component (a component swapped for a link in between is an error) and holds
that directory handle. The session file, the `.lock` sidecar, compaction's
temp file, the rename over the live file and the directory sync are all
relative to the handle, so a swap after the open redirects nothing. Still
not covered: a path that already goes through a link when it is opened (it
is resolved once, as the path says; the host cannot tell a legitimate link
such as `/tmp` from a planted one), and non-unix targets, which keep the
path-based behavior.

### Template packs (#1394)

`tole pack apply FILE` reads a TOML file and, for the owner, writes a profile,
skill files and cron jobs. The file is UNTRUSTED input (it may come from a
repository, a download or a chat), and applying it is the owner's decision. What
the design does about it:

- **Parsing.** The file is read with the report-file rules (`read_plain_file`:
  opened without following a symlink and without blocking on a FIFO, a regular
  file, at most 64 KiB, UTF-8) and parsed into closed structs
  (`deny_unknown_fields`). Keys, names and limits are checked against the same
  rules as the CLI flags and the config loader, and an error message that echoes
  pack text (a schedule, a time zone, a skill name) is cut and made terminal-safe. A parse error names a line and
  the parser's message, cut and made terminal-safe, and quotes no excerpt of the
  file; the message can still name a key or a value of that line.
- **Hidden text.** The persona (a SYSTEM prompt), a skill body, a job prompt and
  the title are refused, not stripped, when they hold a character the owner
  cannot see in the plan but a model reads: any control character but newline
  and tab, everything `skill_draft::is_hidden` knows (zero-width, bidi
  overrides, the tag block, variation selectors, Mongolian free variation selectors, the combining
  grapheme joiner, Khmer inherent vowels, the unassigned `U+2065`, the specials
  `U+FFF0..FFF8`, Hangul and braille fillers, the soft hyphen), and the rest of the Unicode categories Cf (format), Co
  (private use), Zl and Zp. Cn (unassigned) is approximated by the
  noncharacters and the planes with no assigned characters, because there are
  no Unicode tables in the tree. Refusing, not stripping, keeps the file on
  disk equal to what the plan showed. A zero-width joiner is Cf, so an emoji
  built with one (a family, a skin-tone sequence) and an emoji with the
  variation selector `U+FE0F` are refused; a plain emoji, accents and CJK are
  accepted. The refusal names the field and the code point.
- **What a pack cannot say.** There is no key for `allow`, `grants`, a skill
  file path, `workdir`, `script`, `created_by`, `enabled_by`, `paused`, a model
  name, a hook or `watch`, and `deliver` is only `log` or `session` (no
  `command:`, `file:` or `webhook:`). The profile table that is written has
  `system_prompt_file` and, when the pack names one, `memory_room`; nothing
  else. A profile without `allow` is read-only for a cron run, whatever the job
  says (the effective Write set is the job's `allow` intersected with the
  profile's, and both are empty). `model_tier` is printed, never written.
- **Memory.** A pack's `memory_room` must be exactly the profile's own default
  room, `profile-<name>`, and nothing else: no suffix form, because profile names
  may hold `-` and `profile-a-b` is the default room of another profile `a-b`. Any
  other room (another profile's, `repo-<dir>`) is refused: the profile's memory
  loop would read a privileged profile's memory and write model-made memory into
  it. An existing profile that names another room is not adopted.
- **Owner only, plan then confirm.** `apply` refuses under an agent session
  (`TOLE_UNDER_SESSION` or `TOLE_AGENT_DEPTH`, #684) before it reads the pack,
  `--dry-run` included (it reads any path, and a parse message can quote that
  file), so a session cannot apply one (the P8 row stays: an agent creates a job
  only through `cron_create`). `pack list` writes nothing and stays open; it reads the built-in
  examples, the cron ledger and the user config (to show which profile is applied). The plan shows the full persona, skill text
  and every new job's schedule, prompt, workdir and limits, and `[y/N]` is
  asked (`--yes` is the owner's explicit choice); the answer is read from stdin
  even when it is not a terminal and EOF is a no, on purpose, so a script must
  say `--yes`. Text that would not be written (an object that exists) is not
  quoted, and an existing job's plan line says it keeps its own workdir, not
  this run's `--workdir`. Extreme limits (`max_tokens` up to the maximum, a
  `* * * * *` schedule) are accepted exactly as `cron create` accepts them and
  are printed in the plan; no extra warning is made (`cron.daily_token_cap` is
  the cap).
- **Paused, unapproved, no allow.** A profile has no paused state (it is dormant
  by construction), so the same caution is built from three facts: every job is
  saved paused; every skill is written as text and never approved, and a job
  names its skill by NAME, so the pin and approval gates of #591 apply
  (`skill_not_approved` until the owner runs `tole skills approve NAME --hash
  H`); and the profile's `skills` list, which would skip the approval gate, is
  never written. A project skill of the same name in the workdir would be pinned
  instead of the pack's text, so `apply` refuses it. **Enabling is not only a
  terminal act:** `tole cron resume` enables a job, and so does a serve token
  holder through `POST /cron/jobs/{id}/resume` (and the desktop Automations
  page), because a job saved by the CLI (`created_by = cli`, which a pack job
  is) is one the owner "stands behind" (`docs/mobile-control.md`, cron routes). A
  paused pack job is therefore as safe as the profile's lack of `allow` and the
  skill approval make it, not more; nothing in a pack depends on the pause
  alone.
- **Existing objects.** Nothing that exists is changed. A profile name that is a
  hand-written profile is refused. A profile that is the pack's own by path is
  adopted only when it is exactly the pack's shape: the persona path and at most
  its own memory room. One with `allow`, `grants`, `skills` or `models` is
  refused, because the pack's jobs run as that profile and the plan says the run
  is read-only. A persona file with other content and no profile, and a job id
  that is another job's, or the pack's name on a job the CLI did not save (an
  agent can name a job through `cron_create`), are refused. `pack list` counts
  and prints only jobs saved by the CLI with a well-formed key, and shows the
  real error when the config cannot be read.
- **User config edit.** The `[profiles.<name>]` table is appended by text, like
  `tole sandbox set` and `tole hook add`: the file is read without following a
  symlink, the text before and after must parse as `tole` loads the user config
  (so the secret-like-key guard and the profile checks apply) and may differ by
  the intended table only, and the result must stay within the 64 KiB `tole`
  loads. All of this is checked before the first file is written. The write goes
  through a uniquely named temporary file in the same directory (the old file's
  mode, 0600 for a new one), a sync and a rename. The read
  and the rename happen under `config.toml.lock`, as with the other config
  commands, so only a writer that does not take that lock (a text editor) can
  still lose a save. A rename replaces the directory entry: a config
  with more than one hard link diverges from its other names, and ACLs and
  extended attributes of the old file are not carried over.
- **Files and races.** The persona and skill files are created with mode 0600
  (a persona is a system prompt; the umask does not widen it), by an exclusive
  link or create, so nothing is overwritten. The apply is not transactional
  (persona file, skill files, config table, jobs), so a partial apply is
  completed by running it again. If a persona or skill file appears while the
  owner reads the plan, it is accepted only when it holds exactly the pack's
  text; otherwise the apply stops before a profile table points at a file the
  owner did not approve.
- **Residual.** The persona and the skill text are instructions the owner reads
  in the plan and approves by confirming; a persuasive prompt is a prompt
  injection of the owner, not a bypass of a gate. A pack that is approved and
  enabled runs with the job's own limits (steps, minutes, tokens, and
  `cron.daily_token_cap`) and reads files in its workdir; choose `--workdir`
  accordingly.

### Owner-only records (#684)

Some records mean "the owner did this": a cron job saved with
`created_by = cli` or enabled with `enabled_by = cli`, a plugin approval,
a skill approval, a project-config trust, the user config. They are
written by the official CLI (`tole cron create|resume|edit`, `tole pack apply`, `tole plugin
approve`, `tole skills approve`, `tole skills drafts promote`, `tole
config trust`) and sit in the tole data dir (`$CODECORA_HOME/tole`).
The rules that depend on them (an agent job runs only after a human
enabled it, only the owner approves) hold only if a session cannot write
them. Two layers close the direct routes; neither is a boundary.

- **No tole binary from a session.** In every session kind (a root
  session, a cron agent run, a child agent), `run_command` and `job_start`
  refuse an argv whose program is the tole binary: by name (`tole`,
  `tole-cli`, `.exe` forms), or by resolving to the running executable
  (links included), also behind `env`, `nohup`, `timeout`, `exec` and the
  like and inside `sh -c` text. Any argument that names the marker below
  is refused too. The shell text is cut into commands at `; & | ( ) { }`
  and newlines; a separator inside quotes is literal only when every
  command of the text is a program none of whose options runs a program
  (`grep`, `egrep`, `fgrep`, `ls`, `cat`, `head`, `tail`, `wc`) or a filler
  that cannot change what those names mean (`echo`, `true`, `false`, `:`,
  `cd`, `pwd`), so `grep -E "a|tole"` passes (#1287). The program is the
  first word of the command, cut at space and tab as a shell does, with no
  assignment before it (a quoted value can hold a blank and a word that looks
  like the program: `X='a;tole grep b' tole x` runs tole). A shell keeps NBSP,
  CR, VT and FF inside a word; the guard reads the text with that cut and with
  Rust's `split_whitespace` (which cuts there too) and refuses if either finds
  tole, so it is never looser than the second cut alone (`env {<NBSP>X= tole x`,
  since `{` is also cut). A leading assignment word, or one behind a wrapper
  (`env`, `nohup`, `exec`, `then`, ...), that holds a quote or a backslash is
  refused (#1302), at every depth: `X='a b' tole x`, `X=a\ b tole x`,
  `X=$'a b' tole x`, `env X='a b;c' tole x`, and the same inside a nested
  `sh -c` whose quotes are escaped (`sh -c "echo a; X=\"a b\" tole x"`).
  This over-refuses: any leading assignment with a quote or backslash is
  refused, harmless or not (`sh -c 'RUSTFLAGS="-D warnings" cargo test'`,
  `CFLAGS='-O2 -g' make`, `cd x && FOO="$(date)" make`, `X='a b' ls`). A value
  with a blank cannot be passed through a shell payload; `X=$(date) cmd`, `X=1
  cmd` and `env` as an argv without a shell are unaffected. `rg` is not on that list (`--pre`, `--pre-glob`,
  `--hostname-bin` and `-z` run programs), nor are `echo` and `printf`.
  For every other program, and whenever the scan is unsure (unbalanced
  quote, comment, here-document, `$'..'`, a command substitution or any
  `${` inside double quotes, a backslash in single quotes, any other
  command in the text, such as `alias`, `function` or `eval`, which could
  redefine an inert name), the old naive cut applies and a quoted
  word `tole` still counts as a command. This errs toward refusing and
  is not a proof: it follows the shells it was checked against (dash,
  bash 5.2 and 5.3, ksh93, mksh, zsh) and not every way a shell can run
  text. A human running `tole` from a terminal is not affected:
  the check lives in the two tools, not in the CLI.
  Since #1307 the guard also reads the text a second time, only where the cut
  above is naive, the way a shell does where the cut is wrong: a backslash keeps
  the next character in its word (a backslash-newline is no character), `{` and
  `}` are word characters, the `&` of `>&`, `<&`, `&>` and the `|` of `>|`
  belong to a redirection, a command substitution that opens a word is an
  unknown program, and, in a second variant, quoted text stays one word. A
  nested `sh -c` payload is also read after its quotes and backslashes are
  removed, and its words are also checked joined. Leading words that are not
  the program are walked in one loop (no recursion; more than 64 is refused):
  `X+=v`, a redirection (`>f`, `2>&1`, `&>f`, `>|f`, `>&-`, `{fd}>f`), a lone
  `{` or `}`, `function NAME`, a variable word that may expand to nothing
  (`$E tole x`); the program behind them is checked. This only adds refusals (a
  command the first reading refuses stays refused). Closed with it, as `sh -c`
  text, as a command line where a shell is not needed to read it, and nested in
  `sh -c` to depth 3: a leading `X+=v` or redirection; a leading array
  assignment (`X[0]=1 tole x`); a program that is a command substitution
  (`$(echo tole) x`, a backtick); `!`, `coproc`, `builtin`, `elif` and `until`
  (wrappers now), and `setpriv`, `chrt`, `ionice`, `taskset`, `script`,
  `strace`, `flock`, `watch`; `rbash`, `ash`, `csh`, `tcsh`, `mksh`, `ksh93`
  and `yash` as shells; a wrapper in front of a shell's `-c`
  (`env -i sh -c 'tole x'`, `sudo -u root bash -lc ...`, `exec -a x dash -xc ...`,
  also several quote layers deep): the first shell after a wrapper chain is
  followed; a quoted or escaped KEY behind a wrapper cut open by a
  separator in the quotes (`env "X=a;c" tole x`); a word cut at a brace
  (`X=a${IFS}b tole x`, `env X=a}b tole x`), also inside a brace group or a
  function body (`{ X=a}b tole x; }`); `env -S`, `--split-string` and any
  `--s...` abbreviation, behind any `env` of a chain and behind `env` options that
  take an argument (`-u`, `-C`, `-a`, `-P`, `--unset`, `--chdir`, `--argv0`, also
  as a cluster end: `env -iu FOO -S 'tole x'`); a program word glued to a
  redirection or a variable (`tole>f x`, `tole$E x`, `tole"$E" x`, `'to'$E'le' x`, `time< f tole x`) and a variable word in
  front of the program (`$E tole x`, `"$@" tole x`); a program
  that is a glob matching `tole` or `tole-cli` (`./tol? x`, `$PWD/to[l]e x`,
  `./[]t]ole x`, `./[[:lower:]]ole x`), brace expansion or a default value
  (`to{l,x}e y`, `${E:-tole} y`) or an ANSI-C string with an escape
  (`$'\x74ole' x`), also as the program of a wrapper chain, where the guard can
  size the wrapper's options and positional (`env`, `timeout`, `stdbuf`, `strace`,
  `flock`, `taskset`, `nice`, `ionice`, `watch`, `sudo`, `doas`, `exec`, `time`:
  the argument-taking short options of each as its man page lists them, the lock
  file of `flock`, the hex mask of `taskset`, and number-like words such as `.5`,
  `5s`, `0x1`: `timeout -s KILL 5 ./tol? x`, `flock 1.lock ./tol? x`, `taskset ff
  $(echo tole) x`, `sudo -g wheel $(echo tole) x`, `watch -d ./tol? x`; `watch`
  sizes `-n` only); the running binary under another name (a program word with `/proc/`, ending in
  `/exe` or naming `PPID`: `/proc/$PPID/exe x`); a shell named by a glob or a
  variable (`/bin/d?sh -c 'tole x'`, `$S -c ...`, `${SHELL:-sh} -c ...`: any
  program or wrapper word with `$ * ? [` is scanned for a `-c` payload);
  `tol\<newline>e x`; and a nested `sh -c` whose payload is unquoted with
  escaped blanks (`sh -c echo\ a\;\ tole\ x`). What it refuses without
  running tole: `X[0]=1 cmd`; a command whose program is a substitution
  (`$(git rev-parse --show-toplevel)/run.sh`, `` `which python3` -V ``,
  `time $(cmd)`); a
  program word that is a glob matching `tole`, has a brace list or `${..}` with
  an operator, or is an ANSI-C string with an escape, at the program position
  only (`ls *`, `time ls *`, `cp * y`, `sudo rm -rf ./build/*` and
  `echo $'a\nb'` are allowed), and a glob longer than 256 characters; a word before the program that quotes
  or an escaped blank leave open (`>'a b' cmd`, `X+='a b' cmd`); more than 64
  leading words; any later word of `!`, `elif`, `until`, `builtin`, `coproc`,
  `time`, `env` and the other wrappers that is `tole` or `tole-cli`, with or
  without something glued to it (`! grep tole f`, `time cargo build -p
  tole-cli`, `sudo grep 'tole$' f`); `env` with an option containing `S`
  before its program (`env --split-string="a b" make`, `env -iS ...`); a glob that can match `tole` behind a nested quote layer
  (`sh -c "sh -c 'ls *'"` is refused, `sh -c 'ls *'` as an argv is not); a text
  that costs too much to read (the work is capped at a small multiple of its
  size, and each nested text is read once); and a
  nested `sh -c '$(date)'` text whose payload starts with a substitution (`sh
  -c 'echo $(date)'` is allowed). The over-refusal of #1302 is unchanged:
  `RUSTFLAGS="-D warnings" cargo test` is still refused, because the second
  reading cannot allow what the first refuses. Coverage is the differential
  corpus and the reviewers' corpora, not a proof.
- **A marker for what still runs.** Every process those two tools start
  carries `TOLE_UNDER_SESSION=1` (a child agent also has
  `TOLE_AGENT_DEPTH >= 1`). The owner-only subcommands above refuse to
  write when either is set (`owner_only`), before anything is read or
  saved. The scrub keeps it (it is not secret-shaped) and the model's
  arguments cannot remove it: `env -u`, `unset` and `NAME=` forms name the
  marker and are refused.
- **No file writers in a jail that holds the data dir.** When the
  workspace contains the tole data dir (tole started in `~`) or sits
  inside it, every session kind gets no `write_file`, `edit_file` or
  `delete_file`, and tole warns at startup. Reads stay. Cron agent runs
  already refused such a workdir (`ledger_in_workdir`).

Residual, deliberately: a renamed or copied tole binary started with a
cleared environment (`env -i`, a wrapper that drops variables) is
indistinguishable from a program the owner runs. `env -i sh -c
'/usr/local/bin/tole ...'` was the highest-impact case: since #1307 the first
shell behind a wrapper chain is followed into its `-c` payload and the command
is refused by name; a copy of the binary under another name that no word
check can see is not, and `env -i` also clears the marker, so the second layer
does not see it either. It reaches the owner-only records; only the Write
approval of `run_command` and the sandbox bound it. Other routes the guard
does not follow, all present before #1287: `eval`, `echo x | sh`,
`x=tole; $x`, `xargs`, `find -exec`, `rg --pre`, a program that runs one of
its arguments and is not in the wrapper list, or that takes the command as one
string (`watch 'tole x'`, `script -c 'tole x'`, `flock f -c 'tole x'`: allowed
as an argv, refused as `sh -c` text where the quotes leave `tole` a word; `perl
-e`, `python -c`, `awk`, `sed '1e ...'`, `git -c alias.t='!tole x'`), a command
text fed to a shell some other way (`sh <<< 'tole x'`, `bash <(echo tole x)`,
`. <(...)`, `source /dev/stdin <<< ...`, `trap 'tole x' EXIT`), zsh's `noglob`,
`nocorrect`, `=tole` and `repeat` (zsh is in the shell list but was not
checked), a name bound on an earlier line (`alias t=tole`, `hash -p`, `set --`, `for t in tole; do $t`,
`read t`, extglob), a copied or linked binary under another name, and a command substitution that is not the first word a
wrapper runs (`env FOO=$(echo tole) cmd` is fine; `env -i $(echo tole) x` and
`env $(echo tole) x` are refused since #1307, and so are the wrapper options
the guard sizes, but `timeout --signal KILL 5 $(echo tole) x` hides it behind
an option outside its table, with a glob, an ANSI-C string or `${E:-tole}` in
the same place; so does `taskset -c 0 dd $(echo tole)`: a program named with hex
letters only right after `taskset` is read as its mask); an interpreter
(`python`, `sh -c 'echo ... >> file'`, `git` hooks) can write the files
directly; the jail check compares paths, so a bind mount or a hard link
into the data dir is not seen. A session with `run_command` has the
owner's file permissions. These are defense in depth against the plain
route (the official CLI, the file tools). The real boundary is a sandbox
that cannot write the data dir (#601).

**Differential test (#1307).** `crates/tole-core/tests/session_guard_differential.rs`
(unix, `shell-tools`) runs a corpus of command lines through `sh -c` (and `bash
-c`, `dash -c` when they exist; a missing shell is skipped) against a FAKE `tole`
that only writes a marker file, and through `check_session_argv`. The real
binary never runs: the fake and `sudo` / `doas` shims sit first on a cleared
`PATH`, and the test is skipped when a real `tole` is in a system directory.
It guarantees, within its corpus: a line that a shell runs as `tole` and the
guard allows is a failure unless it is listed in `KNOWN_RESIDUAL` (the routes
above that a shell runs, as exact texts; a named class of generated lines is
supported and none is open in the corpus), and the list
can only shrink: an entry the guard now refuses, or that no shell runs any
more, fails the test and has to be deleted. The corpus is the hand-written
tables of the earlier guard tests (#1287, #1298, #1302) and a fixed-seed
generator (assignments, wrappers, separators, quotes, nested `[wrapper] sh -c` to
depth 3 with flags such as `-lc` and `-xc`, many spellings of the program word). It does not cover: zsh, ksh, fish or
busybox; inputs outside that grammar (here-documents, aliases and functions
beyond the hand cases, `eval` strings built at run time, beyond the exact entries); what a shell does with an environment
other than the test's; and a copy or a link of the binary, which the guard tests
of #684 cover. `TOLE_GUARD_DIFF_REPORT=1` prints every disagreement
as a worklist instead of failing. It found, and #1307 closed, a nested
shell whose payload is written unquoted with backslash-escaped blanks (the
generated class `sh -c \(\ tole\ x\ \)`); no class of its generator is open (a
sample of the grammar, not a proof: see the open routes above)
(brace groups and functions, `env env`, `>&-`, `>|`, a glued `tole>f`, a
backslash-newline and `$'\x74ole'` are generator axes since the review of
#1330), and so is a wrapper in front of each nested shell. Open and listed as
exact entries: the `eval`, pipe, variable, `xargs`, `find -exec` and `rg --pre`
routes above.

### Session archive (#1020)

`tole sessions archive --to DIR --older-than DAYS [--execute]` is the one command
that takes a session file out of the sessions directory. What an agent could do
with it, and what it does not change:

- **Owner command, not a tool.** It refuses under an agent session (#684, the
  dry run too), is not registered as a `Tool` and is not on any face but the CLI
  (`docs/faces.md`). `run_command` refuses the tole binary by name; a renamed copy
  carries the marker and refuses (`tests/owner_only_e2e.rs`). The residual is the
  one of #684 and of the command blocklist: a session that can run `mv` or `rm` on
  the sessions directory could already move or delete a log without this command
  (the sandbox bind of #866 is the only barrier, and only when it is on).
- **No deletion, no edit.** A moved file is the same bytes (compared one by one
  before the source is removed), with the mode and the mtime of the source; no
  entry is edited, dropped or rewritten, and a torn tail is not repaired. tole
  still has no command that deletes a session file.
- **A second copy during the move.** The temp copy is `0600` until its mode is set to the
  source's right after the copy (moot: the archive directory is owner-only, and an
  existing one that is not is refused); it is in the archive directory the owner
  named, and the final file keeps the source's mode. The archive
  holds exactly the bytes of the live file, secrets that predate #596 included:
  an archive is **not** erasure (a request to erase is the owner's `rm`, after an
  export if wanted, with the images and the index line) and needs the care of a
  live log. The directory is created `0700` when missing; an existing one that is
  open to group or others is refused (with the `chmod 700` to run), because a copy
  keeps the mode of its source; a new one is refused under a parent that others can
  write without the sticky bit (they could swap the directory).
- **Where it can write.** Only into the directory named by `--to`: not a symbolic
  link, not the sessions directory or anything inside it (by name and by file
  identity), never replacing a file. It writes nothing else: no index line, no
  config, no sidecar removal.
- **Sidecars and restore.** `--execute` creates a `<id>.jsonl.lock` for every old
  candidate it locks (the dry run creates none) and leaves it. Deleting a sidecar
  while a tole process has the session open lets the next opener lock a new inode:
  that writer is no longer excluded. Restore by hand with `mv -n`: a plain `mv`
  overwrites a new session that reused the id.
- **Locks and states.** It takes the writer lock of each file without waiting and
  skips a locked session, so it does not race a live `serve`, `chat` or `resume`;
  it moves only `Idle` or `Final` sessions that replay.

### Delegation approvals (#714)

A delegated child has no terminal, so a Write its allow list does not cover
used to be denied at once and nobody saw the question. With `[delegation]
approvals = "owner"` or `"chain"` the child asks through a durable,
append-only log (`<data dir>/delegation/<hash>/approvals.jsonl`, outside every
workspace, mode 0600) and waits; the owner answers with `tole delegation
approvals` or `/approvals` in `tole serve`; in `chain` mode a parent that holds
a `delegate_decide` grant answers within its own authority first. No answer is
a denial. The default is `off`: the child is denied at once, as before.
Design: [delegation-approvals-design.md](delegation-approvals-design.md).

What a decision is: one allow or deny of one call, bound to a SHA-256
fingerprint over node, session, tool, canonical raw input, target and
workspace; consumed (written) before the call runs. It never carries a
pattern, a budget, a secret or a profile change, and no model-written text.
The fold re-validates every record, so a forged line does no more than a legal
one could.

| Threat | Mitigation | Residual |
|---|---|---|
| **Injection through a request text** (a child writes a path, a command or an argument crafted to read as an instruction or a pre-approval to the decider) | The decider sees host-built `display` (tool, resolved target, `describe`), fenced and marked as data, never a model-written reason; a request carries no free-text field at all; the fingerprint, not the text, is what is approved; truncated display makes the request owner-only | A decider model may still be influenced by the plausible-looking content of a legitimate request (a file body). Bounded by 2.2 (only what its allow list already allows, inside the workspace guard) |
| **A child asks for more than its parent holds** | Rule 2.2.3: a level decides only if its own list allows the call; otherwise it cannot decide and the request moves up; at the root the owner decides. A deny pattern of the child or a parent is final and never escalated. Widening (patterns, profile, budget, secrets) is not an approval and is refused or dropped, never escalated | None beyond the owner's own choice to allow |
| **A parent approves on injected instruction** (its context was poisoned) | The parent decides only within its own allow list and the workspace guard; `delegate_decide` is `Risk::Write`, so at the root the owner's approver sees each decision; at depth >= 1 the tool exists only by explicit grant; `deny` and `escalate` are always available; no always-owner class is decidable | A poisoned level can approve what its list already allows, for its own subtree: the same power it has to do it itself or tell the child to. The grant is the owner's to withhold |
| **Replay** (an allow reused for another call, node, session, workspace, or twice) | One-shot: `Consume` is written before Allow is returned; the fingerprint is SHA-256 over node, session, tool, canonical raw input, target and workspace; a changed input is a new request; the fold ignores a second `Consume` and a `Decide` after `expired` | An allow is valid for one call by the one waiting process; there is no later reuse path |
| **Confused deputy** (a level approves in its authority something that acts on the child's workspace, or the owner approves something that reads differently than it runs) | The target is resolved against the **child's** canonical root and must pass the guard; the fingerprint includes the workspace; `display` and fingerprint come from the same host code path as the call; level eligibility is read from the immutable `Node.allow` of the log, not from a request field | The owner confirming a long approval without reading it. Mitigated by the 2 KiB display cap, `show` and `--fingerprint` |
| **Race between levels** (parent decides as the window closes; two levels decide; owner and parent at once) | One lock; first valid `Decide` in log order wins; validity checked at append time against the derived current level and re-checked by the fold; deny is final; the loser gets `race_lost` | None for correctness. Clock skew is single-host, and the check is by log order and the `at` the lock writer set |
| **Orphaned requests** (child or level dies; parent settles; process killed while parked; owner away) | Pending requests of a settled node fold to `expired(node_settled)`; dead levels are skipped; a request always expires (`approval_secs`, capped by the node deadline) to deny; recover settles the node; the log is bounded | A request may stay `pending` in the file until the next fold marks it; nothing can use it. An unattended machine just denies |
| **Flood** (a looping child fills the queue) | At most 1 open request per node and 32 per goal; the log is capped at 8 MiB for new requests and not read past 9 MiB, each line at 32 KiB; each denied request ends that child's turn (`ApprovalRequired`) | A cap hit denies everything new in that goal until the owner clears the file. Rotation of the log is later work |
| **Forged record** (an interpreter appends a `Decide`) | Fold re-validation; owner-only subcommands refuse under a session; #684 residual | Same as #684: the real boundary is #601 |

Always the owner, never an agent level: secrets, trust and approval records,
plugin, skill and MCP effects, a Write outside the workspace or onto a file
another tool executes, an oversized or truncated request. `Destructive` stays
unreachable (a delegated child is not interactive, so those tools are not
registered). A discussion participant (#704) never asks and never decides: it
stays read-only.

### Server sessions delegate (#994)

Owner decision of 2026-11-29: a session hosted by `tole serve` or `tole acp`
has `delegate`, `delegate_poll`, `discuss`, `discuss_status` and `discuss_stop`
like the CLI faces (`FacePolicy::SERVER_SESSION` is `AgentsPolicy::Delegating`,
one assembly, no second implementation). No gate is weakened: each tool
is `Risk::Write`, the start is one approval in the server's queue (`apr-`,
with the action summary) unless the owner pre-authorized the tool with
`--allow`, a plan-mode server or session registers none, and `tole mcp` and
cron still start no child. A child is a `tole mission` process of the server;
its depth, count, budget carve, write lease, secret scrub (the serve token is
removed from its environment) and machine resource guard are those of
"Delegation tree (#585)" and "Delegation resource guard" above, read from the
user config at start-up (`session::owner_delegation`, set once by the
entrypoint; a request, a header or the served repository cannot change it).

| Threat | Mitigation | Residual |
|---|---|---|
| **A client starts a child, answers its approval or stops a discussion without the owner's scope** | Starting is a tool call inside a prompt (`POST`, full scope). The child's own approvals are the durable queue of #714, listed by `GET /approvals` (`dap-*`) and answered by `POST /approvals/{id}/decision`, which a read-only device token cannot call: `scope.rs` lets such a token `GET` the listed paths only and refuses every `POST` before the route runs, so a new route is refused until it is listed. No route was added. `tests/serve_delegated_child_e2e.rs` pins it with a real child | `GET /approvals` shows a read-only token the redacted request text, as it does for serve's own queue. The bearer token is approval authority (#200) |
| **Unattended spawn: a model fills the machine or the budget** | Every spawn is an approval of the owner (or an `--allow delegate` the owner typed); the carve, `max_depth` (ceiling 3), `max_live_processes` and the machine-wide guard (`machine_max_live`, `min_free_disk_mb`, memory, load, pids) queue a spawn instead of starting it; `tests/server_delegation.rs` proves a server session queues under a guard that says wait and starts no process | A goal is begun per session host, so each live server session, and a session reopened after a resume or an eviction, has its own goal budget (`goal_budget`, `goal_steps`, `goal_minutes`); the machine guard and the per-call approval bound the sum. Accepted by the owner for now (a model cannot reopen its own session): no per-session persistence. What bounds one goal: a child that names no budget is carved half of what is left, so the default step pot (`goal_steps` 400) gives 200, 100, 50, 25, 13, 6, 3, 2, 1 steps to successive children (the carve rounds up) and the tenth is refused, and the token pot (`goal_budget` 1,000,000) halves the same way; a model that asks for smaller carves fits more children, bounded by `max_live_processes`, the machine guard and the owner's approval of every call |
| **A child's Write nobody sees** | With `[delegation] approvals = "owner"` or `"chain"` it parks in the queue a serve client lists, and expires to a denial; with `off` (the default, #813) it is denied at once as on the CLI | The listing scans at most 64 delegation logs, so a server with more workspaces than that can leave a pending request unlisted until it expires (denied; fail-closed, accepted). A child of an MCP-over-HTTP session has no `/approvals` route: its requests are answered at a terminal and otherwise expire to a denial after `approval_secs` (accepted, as for ACP), and its `delegate` needs `--allow delegate` there |
| **A child outlives the server** | `tole serve` (REST and `--transport mcp`) signals every child its sessions started on each pass of its shutdown drain and does not finish draining while a child is still there (within its grace, `--shutdown-grace`, 20 s by default): each child's process group gets one SIGTERM, one still there 5 seconds later gets one SIGKILL, and what is left when the grace ends gets a last SIGKILL. `tole acp` sends one SIGTERM when its editor closes the pipe and exits. The record is the child's pid and start time (`delegation::spawned`): a pid that another process reused, a pid of 0 or 1 and a pid recorded without a start time are never signalled, and a leader that is already gone (a zombie) still has its group ended while the group has a live member | A CLI session keeps its children as before: they stop at their deadline or when they finish, and `tole audit` shows them. A server killed with SIGKILL cannot signal anything. Nothing is ended on a non-unix system (no process groups), and no promise is made there. A discussion thread dies with the process and its ledger stays open, resumable |
| **A child inherits an allow entry that starts more children** (review round 1: an owner's `--allow agent_start` used to cover only the session, because a classic child had no agent tools; `agent_start` is now the alias of `delegate`) | A server session hands its delegation host the allow list plus `!agent_start`, `!delegate` and `!discuss` whenever a positive pattern (a glob such as `*` or `agent_*` included) covers one of them (`owner_delegation::inheritable`): denies win and are inherited down the tree, so a child never starts further children on its own and no depth beyond the root's is reached unapproved. A list that allows none of them is unchanged, so the child still asks the owner. An owner's `--allow delegate`, `--allow discuss` or `*` on a server therefore authorises the session's own starts only: a child's `delegate` and `discuss` are always denied by the inherited deny (they never reach the owner), so with such an entry there is no nested delegation (without one, a child's start asks the owner through the durable queue). `tests/server_delegation.rs` pins it | The CLI faces keep their old behavior (`--allow agent_start` there lets a child start grandchildren up to `max_depth`); a profile of the owner cannot re-enable a spawning tool for a server child, because the parent's denies are final |
| **`consult` is not read-only** (review round 1: the tool text said "consult never writes", but only a discussion participant was started in plan mode) | A `consult` child is launched with `--plan-mode` on every face (shared code, `delegation::delegate::launch`): no tool that changes the workspace: no `write_file`, `edit_file`, `run_command`, `git`, `gh` or MCP tool, and no further delegation; what remains is its `delegate_report` and `todo_write` (its own session task list, still behind its approver). `main.rs` refuses `tole mission --plan-mode` unless the launch's own markers are set (the discussion participant marker, or the delegation log and node a delegated child carries, `spawned::may_plan`); a plain `tole mission --plan-mode` stays refused. `tests/delegate_consult_real.rs` runs the real binary: a consult child reaches its model with no workspace-changing tool, and the plain mission is refused. `tests/delegate_children.rs` pins the argv and the `role` refusal | A consult child can no longer build, test or run anything on any face, the CLI included (use `execute` for that). `consult` with a `role` is refused at the start (plan mode has no `handoff_submit`). The delegation variables are the launch's own and are not authenticated, like the participant marker: setting them grants nothing, since plan mode only removes tools |
| **A `dap-*` row leaks a secret that an `apr-*` row would redact** | Both are redacted with `approvals::egress_secrets()` (the process secrets plus the `web_fetch` header secrets, #1314); `tests/serve_delegation_e2e.rs` pins a secret only the union knows | The #1041 action summary is not rendered on a `dap-` row yet (the known drift in `docs/faces.md`); the redacted `display` and the fenced `text` are what the owner sees |
| **Two drivers on one discussion** (a model-started discussion looks idle to the owner's routes, whose resume would start a second) | A discussion a session's `discuss` tool drives is registered in the process (`discuss::owner::driven_by_session`), so `GET /discussions/{id}` says `running` and `Owner::resume` and a stop's own close refuse a second driver; the registration ends with the driver's thread by a drop guard, so a panic or a thread that cannot start does not leave it running for the life of the process (`tests/discuss_registry.rs`) | A discussion started by another process (a terminal) is still shown as `interrupted` here, as before |
| **Destructive and MCP tools reached through a child** | Unchanged: a delegated child is not interactive (no Destructive tool is registered), MCP tools stay `Risk::Write` and always-owner in the child queue, the three enforcement layers are untouched | None added |
| **The owner's answer is forged from inside the server host** | `run_command` and `job_start` refuse the tole binary and mark every process they start (#684, #1307); the `dap-` route refuses when `serve` itself runs under a session | A model with a shell on the server that can read the serve token or socket credential can answer (#200, #1043): keep the token file private (the container recipe does) |

### Local socket for the desktop (#1043)

`tole serve --socket <path>` replaces the loopback port with a Unix domain socket in a private
directory, for a desktop that starts or attaches to serve on the same machine (design:
[desktop-design.md](desktop-design.md) 2.3, decision D1). The routes, the credential check and the
event stream are the TCP ones (same code path); the listener is the only difference, so every
residual of "Remote approver trust boundary (#200)" and "Event streams (#524)" stands: the
credential, token or Basic password, is still approval authority.

| Threat | Mitigation | Residual |
|---|---|---|
| **Another local user or process connects** (loopback TCP is shared by every user of the machine) | The socket lives in a directory created `0700`; serve refuses a directory that is wider, owned by someone else, a link or not a directory, and sets the socket `0600`. Another user cannot reach the socket, and the credential is still required on every route but `/health` | Root, and any process of the same user, can connect (and read a same-user token). The boundary is the OS user, as for the TUI. The ancestors of the directory are not checked: a writable ancestor owned by another user can still rename the private directory away |
| **A squatter binds the address first and receives the token** (loopback port) | Nothing outside the owner's `0700` directory can create the socket path, so a client that connects to its own private directory reaches the serve it started. An existing socket is replaced only when nothing answers on it; a live one is never taken over | A same-user process can still squat the path; it is the same user, so the token it could capture is one it could read anyway. A client must connect to a path inside a private directory it made: serve refuses to start on a shared directory such as `/tmp`, but a client that connects to a shared path cannot tell a squatter |
| **Symlink or file swap** (the path or its directory is a link to somewhere serve then writes or removes) | The directory and the socket path are checked with `lstat`: a link, a non-socket file and a socket of another owner are refused and never removed; only a socket that refuses connections is removed | None beyond a same-user process, which has no more power than serve itself |
| **Two starts delete each other's socket** (the owner's own concurrent starts both see a stale socket) | A start takes an exclusive `flock` on `<socket>.lock` in the private directory before the stale check and holds it for the life of the process, so a second start is refused ("already runs on it", with the version when it answers `/health`) and cannot remove a socket another start bound. A listener's drop removes only the socket file it bound (device and inode are compared) | The lock file stays on disk. A stop by SIGTERM or SIGINT drains and then removes the socket file and releases the lock (#1014); a killed serve leaves the socket file, and the next start removes it (nothing answers) under the lock |
| **The per-launch token in the process list or environment** | `--token-fd <n>` reads it once from an inherited descriptor and closes it (not 1, 2 or a terminal, 4 KiB cap, errors never carry it); `--token-file` with a socket must be owned by the user and `0600`. Neither puts it in `ps`, `/proc/<pid>/cmdline` or `/proc/<pid>/environ` (tested on Linux). The token is held as a role secret and redacted on egress as any serve token | `--token` and `TOLE_SERVE_TOKEN` still exist and are visible to the same user; a launcher that wants the boundary must not use them. A token file that outlives the launch is the launcher's to delete. The descriptor separates the desktop from other users, not from other processes of the same user, which can connect to the socket and, with the token, act. `--token-fd` waits 5 s for the writer to close its end and then fails (no token in the message) |
| **A client attaches to a serve it does not fit, or to a stale one** | `GET /health` (no auth) returns `protocol` and `version`; a live socket is never removed, so a stale-socket cleanup cannot kill a running serve | `/health` is unauthenticated and tells any peer that can connect the binary version; on a `0700` socket that is the owner's own processes. On TCP with a non-loopback `--bind` any network peer learns the exact tole version without a token (as it already learned that serve is up); keep serve behind the owner's TLS proxy or private network |
| **`GET /ready` (#1017) tells a peer without a token that something is down, or is used to make serve write** | Without a credential the body is a status word (`200` / `503`) and nothing else; the failing check (`state`, `cron`, `webhook`, each `true` when it does not apply) only goes to a caller whose token or Basic credential passed, and a wrong one is `401` like on any route. Never a path, a setting or an error text. The one check that writes (create and remove an empty file per probed directory, `create_new`, nothing is created that is missing) is answered from a 5 s cache shared by concurrent callers, runs on its own thread with a 2 s timeout, and is not started again while a hung one is out, so a flood costs one probe per directory per 5 s and cannot park request threads on a hung mount. `/ready` is exempt from the failed-auth limiter on the socket like `/health` | A peer that can connect learns that serve is not ready (on TCP with a non-loopback `--bind` that is any network peer; keep serve behind the owner's TLS proxy or private network, as for `/health`). The cron check flaps when a standalone `tole cron tick` or a second serve shares the cron directory. A hung mount leaves one parked thread of the probe, never more |
| **Lock-out by a stale token** (the socket has no peer address, so all peers share one failed-auth bucket) | 10 wrong tokens in 60 s answer `429`, as on TCP; `GET /health` (no auth) is exempt on the socket so a client can still see that serve is up | A same-user process that keeps sending a stale token (a second window from the previous launch) locks the desktop out of the authenticated routes for the window. No per-peer key exists on the socket here; it is a denial of service by the user's own process, not a bypass |
| **An unsigned webhook route skips the per-launch token** (a socket peer counts as loopback) | Webhook routes keep their own gate; an unsigned route exists only when the owner configured `insecure_loopback` for it | Over the socket that route lets any process of the same user fire its cron job without the token. It is the owner's explicit choice and the same power as on a loopback TCP serve; do not configure such a route on a serve whose token is meant to separate the desktop from the user's other processes |
| **Windows: another local user or a remote SMB client connects to the pipe** (a named pipe has no directory to hide behind) | The pipe is created with `PIPE_REJECT_REMOTE_CLIENTS` (the kernel refuses remote SMB clients) and the default security descriptor, which grants the creating user, SYSTEM and Administrators — the OS-user boundary, as the Unix socket's `0700` directory; every route but `/health` still needs the per-launch token, as everywhere | An administrator of another user also gets in (the descriptor grants the Administrators group); the Unix socket excludes them by the directory. A same-user process can connect and, with the token, act — the same residual as on Unix |
| **Windows: two starts claim one pipe** | The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`: the kernel refuses the create while any instance of the name exists, and the refusal uses the same "already runs on it or is starting" wording; the name is released when the last handle closes, however the process ends (a killed serve leaves no pipe file, no stale-socket cleanup exists) | The second start on Windows does not probe `/health` for the version in its refusal (the Unix path names the running version when it answers); a hash collision of two `--socket` paths fails closed as a second start, never hijacks |
| **Windows: the token on a pipe launch** | The same per-launch rules as on Unix: `--token-file` (a regular file, `0600` with `--socket`); `--token` and the environment still work but a launcher that wants the boundary must not use them | `--token-fd` (inherited descriptor) is Unix-only; a Windows launcher cannot use it. Everything else of the token row above stands |

### Local desktop and its serve supervisor (#1029)

The desktop (`tole-desktop`) is a thin client of `tole serve`, also on the same machine
(decisions D1 to D4 in [desktop-design.md](desktop-design.md) section 0). Its supervisor attaches to
a serve on the private socket of "Local socket for the desktop (#1043)" or starts one as its child,
and talks to it through `tole-client`. It adds no route and no new authority: whoever can talk to
that serve could before, so every residual of #1043, "Remote approver trust boundary (#200)" and
"Event streams (#524)" stands. The rows record what the supervisor adds.

| Threat | Mitigation | Residual |
|---|---|---|
| **Who can talk to the local serve** | The socket and its directory are the owner's alone (`0700`, `0600`); every route but `/health` needs the per-launch credential. The desktop applies the directory test itself before it sends anything or starts anything: a directory that is wider, owned by another user or a link is a state (`DirectoryNotPrivate`), never repaired with `chmod` behind the owner's back. `tole-client` repeats the test at every connect, so a directory widened later is caught | The OS user is the boundary: root and any process of the same user can connect, and can read what the same user can read. Ancestors of the directory are not checked (as in #1043) |
| **The per-launch credential** | A fresh 32-byte random token for every start (`/dev/urandom`), written to a pipe whose read end is the child's standard input (`--token-fd 0`): in neither the arguments nor the environment of any process (tested on Linux through `/proc/<pid>/cmdline` and `environ`; the child's environment is also cleared of `TOLE_SERVE_TOKEN`). `Debug` of the token prints no text | The desktop holds it in memory for the life of the serve |
| **A copy of the credential on disk, so a second launch can attach** | A second launch of the desktop is another process: it cannot read the first one's memory. A copy is kept in `<runtime dir>/token`: a new `0600` file renamed over the old one, read only when it is a regular file of this user with no group or other permission (not a link, at most 256 bytes), replaced at every start and removed when the serve is stopped from the desktop. It is inside the `0700` directory, the same boundary as the socket | A same-user process can read it, and could connect to the socket anyway. After a crash of the desktop or a kill of the serve the file stays until the next start or stop; it holds a token no running serve accepts. This file is a decision of this change (the owner may prefer another way for a second launch to attach) |
| **A serve the desktop did not start, or one of another version** | The desktop refuses to talk to a serve whose `/health` `protocol` is not the one it knows (`VersionMismatch`), one it cannot sign in to (`CredentialUnavailable`: no credential file, or one the serve rejects) and a peer that does not answer like a serve (`NotTole`). Nothing is replaced behind the owner's back: "Restart" (`restart_serve`) is the owner's action and stops the serve that is there, then starts the one the desktop would start | The credential file is sent to whatever answers on the socket in the private directory, which is the owner's own process by the directory rule |
| **Two launches at once start two serves, or overwrite each other's credential** | The attach-or-start decision is taken under a launch lock (`flock` on `desktop.lock` in the private directory, with a timeout). The serve's own `flock` on `<socket>.lock` is the last word: a second `tole serve` on the socket refuses to start, whoever launched it (tested with the real binary: two concurrent launches start one serve) | A serve started by a terminal at the same moment wins the socket; the desktop's child then exits, and the desktop attaches or reports `CredentialUnavailable` |
| **Signalling the wrong process** (quit completely, restart) | The process is the desktop's own child, else the process the kernel reports as the listener of the socket (`SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS; on Linux it must also be this user's). `SIGTERM` first; the proof it is gone is its lock (the kernel drops it when the process ends), then the stale socket and the credential are removed while holding that lock; `SIGKILL` only after a timeout. The desktop never signals itself, init or a process group | The pid is read and then signalled: a serve that exits and a recycled pid in that gap is signalled instead (the same-user window of any pid-based stop). The macOS path is not tested here |
| **A crash loop** (a serve that dies at once, again and again) | Restart waits 1 s, 2 s, 4 s ... up to 30 s and gives up when the sixth restart has stopped as well (`GaveUp`, with the last line the serve wrote to standard error); only a serve that ran for a minute resets the count. Other failures (no binary, a directory that is not private, a protocol mismatch) are not retried | Each attempt is one process start of the configured binary |
| **Which binary is run** | A configured path, else `tole` next to the desktop binary, else the first on `PATH`; always an absolute path to an executable file, never relative to the working directory, and a configured path that does not work is an error, not a fallback | The binary is whatever the owner installed or configured; a writable directory early on `PATH` is the owner's risk, as for any command |
| **The serve outlives the window** | By design (D3): the child has its own process group, so closing the window, the desktop's exit or a Ctrl-C in the terminal that started it leave it running, with its automations and turns. "Quit completely" stops it; the Settings choice that makes closing the window stop it is a `CloseBehavior`, whose default is "leave running" (still to be confirmed by the owner) | A serve left running keeps its approval queue: a request waits up to 900 s and then expires to denied, as without the desktop |
| **Remote server entries** (prepared, off until #1044) | The model keeps a name, a validated address and a reference to the credential, never the credential text (`Secret` has no `Display`, no `Clone` and a redacted `Debug`; saving hands the text back to the caller to put in a credential store). `https://` for any server; plain `http://` only for loopback or a server the owner marked as a trusted private network (D6), never for a public IP address; an address with `user:password@` is refused | No store is wired to a remote entry yet (the OS keychain is used only for the AI service key, next row), so nothing saves a remote credential today. A trusted name is checked again by `tole-client` against every address it resolves to at connect time. `tole-client` can connect to an `https://` entry since #1071 (next row); the container image and proxy recipe of #1044 are still to come |
| **The owner's AI service key in the desktop** (board S1 "Connect your AI", #1037; owner decision 2026-12-07: the desktop may keep the key in the OS keychain and start the serve it supervises with it in the child's environment) | **Where it is:** the owner's OS keychain (macOS login keychain, generic password `tole-desktop`, ONE entry that holds the service it is for and the key (`bind_key`), so a failed write or a crash can never leave a new key beside an old address, and a key is never sent to a host other than the one it was saved for; through the safe `security-framework` crate: the keychain code adds no `unsafe` of its own, the desktop's one opt-in module stays the supervisor's `sys.rs`, listed in AGENTS.md), the window process's memory for the whole life of that process (`AiKey` holds an `Arc<ProviderEnv>` with the key as a `Secret`: no `Display`, no `Clone`, redacted `Debug`, text overwritten on drop as far as the allocator allows), and the environment of the serve the desktop started (`TOLE_API_KEY`, with `TOLE_BASE_URL` and `TOLE_MODEL`), set on the child's `Command` only: never `set_var` in the desktop, so no other child and no later code inherits it. **Where it is not:** an argument, a file of the desktop (there is none for this), a log, an error, a state, a screen, or a request to the serve (the serve gets no new route; docs/faces.md, the row "Set or remove the AI service key (#1037)" in "The desktop and mobile faces": the key is configuration the owner's own process supplies as the parent of that serve). The text the serve writes to its standard error is cleaned of the key as each line arrives (`supervisor/process.rs` `drain`, `ProviderEnv::scrub_line`): no raw line is ever kept, a line is cleaned before it is cut to 512 bytes, and a key that straddles the 16 KiB read limit has its start taken off; the last 20 cleaned lines are what a failure's text and `ServeState` show. The pasted key must be 8 to 512 plain ASCII characters, and a key read back from the keychain goes through the same check (an entry that is not a usable service-and-key pair is ignored and left alone, never used); an address must be `https://` (plain `http://` only for this computer), carry no `user:password@`, no query and no fragment, no `xn--` label (a look-alike host in ASCII form) and be at most 200 plain ASCII characters; the key goes to whatever address the owner typed, so a look-alike in plain letters is the owner's to read. Where there is no keychain the desktop can use (everything but macOS today) it saves nothing and says so: it never falls back to a file. "Remove my key" deletes the entry and starts the serve again without it; when the serve cannot be stopped the owner is told the key may still be in use, and the supervisor never attaches to that serve again as the serve in use (it stops it first), while no later start of that supervisor is given the removed key (both hold for the life of that desktop process only: the mark is memory, see the residuals). The window never says the key works unless the service said so: `GET /models` shows at most that a serve this supervisor just started with the environment reports the model it was given (a serve with another key for the same service and model reads the same, and any other serve that answers proves nothing), so the state stays "Not known yet" until the serve reports a structured fact (an HTTP status or a failed connection) about a call to the service; only a 401 or 403 from the service is "turned down", and no text from the serve or the service is read for it | Any process of the same user can ask the keychain; on macOS the system puts the request in front of the owner for a program the entry does not already trust, and on an unsigned development build every rebuild is such a program. The key is in the serve's environment for as long as it lives: another process of the same user can read `/proc/<pid>/environ` where the system allows it (`tole` marks itself non-dumpable, which closes that for another user and for this user without privilege; macOS has no such file), and the serve scrubs it from every command a model runs (ENV-1). **The serve outlives the window and its environment cannot be asked.** After a "Remove my key" whose serve could not be stopped and a restart of the desktop, or after the keychain entry is removed outside the desktop, the desktop attaches to the serve that answers as it would to any other, and that serve keeps the key in its environment until it is stopped (the owner is told to quit Tole completely; nothing detects it later). **A second desktop process keeps the pair it read at its own launch**: if the first window removes the key and the second then has to start a serve (the serve crashed, or was gone in the gap of the first window's restart), it starts it with the removed key, and it can attach to a serve the other window started with a key since replaced; the keychain is not read again after launch because on macOS a read can put a prompt in front of the owner from a background restart with the launch lock held (the fix is a store read before each start, if a prompt is ruled out). A serve that was already running keeps the environment it was started with until the desktop restarts it (saving or removing a key restarts the serve this desktop supervises, whoever started it, and ends the turns and the automations running in it). A key the owner exports in the shell the desktop was started from is inherited by the serve as before and is not touched by "Remove my key". **The key lives in the window process for as long as the window does, in the same address space as Rune and every package of `desktop/Cargo.lock`, and that process is not made non-dumpable** (the gaps of the row "The per-launch credential in a Rune process" below apply to the key as they do to the token: a same-user process that may ptrace the window, a debugger or a core dump can read it). `Command::env` keeps its own copy of the key for the start, which is freed without being overwritten (the `Secret` overwrite does not reach it), and so is every copy the keychain library and the allocator made. The cleaning of the serve's standard error removes an exact copy of the key only: a provider that echoes a masked, truncated, encoded or escaped form of it (`sk-…abcd`, URL- or JSON-escaped) is shown as it said it, because nothing proves such a form is the key; a line past the read limit loses its tail. A swap file and a core dump are out of reach. A pasted key lives in the window's text field until the window clears it (the S1 form is a later change). Linux (Secret Service) and Windows (Credential Manager) stores are follow-ups |
| **HTTPS to a remote serve** (`tole-client`'s `TlsTransport`, #1071) | `tole serve` speaks plain HTTP, so TLS ends at a reverse proxy and the client verifies the proxy's certificate: chain, dates and host name, against the bundled Mozilla roots (rustls, `ring`, TLS 1.2 or 1.3). There is no option, flag or environment variable that turns verification off. A certificate that does not verify is `Error::Tls`, raised before any request byte is written, so the bearer token never reaches a server that failed verification (tested with a throwaway CA, an unknown issuer, a wrong name, an expired and a missing IP name). A private CA or a self-signed certificate is trusted explicitly with `with_ca_pem`, which replaces the public roots for that connection. The token is only the `Authorization` header: a url with a user, path or query is refused and not echoed, and it is not in `Debug` or an error. A redirect is never followed (a 3xx is an error), so the token cannot be sent to another host. The connect budget covers the TCP connect and the handshake. The read and body deadlines are the same as for plain HTTP, and under TLS each is an absolute deadline that every socket read inside one TLS read shares (rustls loops over many socket reads to fill a record, so a per-socket-read timeout alone would let a peer trickling a record a byte at a time hold one read for the timeout times the record size; tested). The deadline that bounds writing the request ends with it; the few bytes rustls writes by itself while reading (the answer to a `key_update`, an alert) have a fixed 10 s bound, so a long prompt or event stream does not end in a spurious timeout. A server error text is cut to 4 KiB in `Error::Status.message`, and only the first 1 MiB of a non-2xx answer is read and parsed (`MAX_ERROR_BODY`; a longer one leaves `Error::Status.body` null): a JSON array of ones is 2 bytes on the wire and 32 as a `serde_json::Value`, and a 16 MiB one measured 298 MB of peak memory when parsed, so the 64 MiB a success body may have would have been gigabytes. A success body keeps its 64 MiB limit. The `https` scheme is matched in any letter case | The proxy and the path behind it are the owner's: the token is plaintext inside the proxy and on its way to serve. A connection cut without a TLS `close_notify` is an error, never a clean end. A system or enterprise root store is not consulted (a CA is added by `with_ca_pem`); a revoked certificate is not detected (no OCSP or CRL). Only a bearer token is sent: `--auth basic` through a proxy has no client yet. TLS 1.2 is enabled (the rustls `tls12` feature: ECDHE with AES-GCM or ChaCha20-Poly1305 suites only) because a proxy may offer nothing newer; dropping the feature is a stricter floor (1.3 only) and an owner choice. `Error::Tls` carries rustls's reason, which can include names from the server's certificate: do not render it unfiltered in a UI. There is no address filter for HTTPS, so the URL must come from the user or their saved settings, never from untrusted input (an `https://` URL to an internal host is connected to like any other) |
| **Windows** | The supervisor is built for macOS and Linux only; on Windows no serve is started | Serve itself now runs on the named pipe (#1051); the desktop supervisor that launches and watches it there is still to come |

### The Rune desktop renderer (#1378, #1380)

Rune ([github.com/anomalyco/rune](https://github.com/anomalyco/rune)) is the renderer the owner chose on
2026-11-27 ([desktop-design.md](desktop-design.md) section 0.2), which asked for these rows before the
first Rune view. It lives in a second workspace, `desktop/`, pinned to one revision (`048528dc35f0`).
**Status, 2026-12-03: there is no Rune view of the real app** (superseded for the pages by "The Rune desktop pages (#1030 to #1034, F3)" below; the rows of this section were written for the harness and still stand for the renderer). The only Rune code is the gate harness
`desktop/harness` (`tole-rune-harness`): it draws fixtures from `tole-desktop-model` and has no serve, no
`tole-client` and no credential. Each row therefore says what holds for the harness today and what a view
must hold; a control is claimed only where a file or a CI job is named, and a gap is marked **Gap**. A Rune
window adds no route and no authority: it is the thin client of "Local desktop and its serve supervisor
(#1029)", and every residual of that section, of #1043 and of #200 stands. How the rows were made: the
files named below and Rune's source at the pinned revision were read for the questions asked; Rune was not
audited and nothing was built or run for this section ("read, not run" marks a claim about Rune's code that
no run has confirmed).

| Threat | Mitigation | Residual |
|---|---|---|
| **The git supply chain of Rune** (a git source, 23 git packages in a 447-package `desktop/Cargo.lock`, among them patched copies of third-party crates; its build scripts and proc macros run with the privileges of whoever builds) | Pinned and checked. `rev = "048528dc35f0..."` is on every Rune line of `desktop/Cargo.toml` and `desktop/harness/Cargo.toml` (the eight `[patch.crates-io]` entries and `procwatch` included) and in `desktop/Cargo.lock`; the tests in `desktop/harness/src/pin.rs` (`the_manifest_and_deny_name_the_pinned_revision`, `the_lock_resolves_the_pinned_revision`) fail when a manifest line, the lock and the constant disagree. `desktop/deny.toml`: `unknown-git` and `unknown-registry` are `deny`, `allow-git` is exactly the Rune URL, a licence allow-list (MPL-2.0 added for Rune's graph). Job `Rune harness (linux, build and pin)` of `.github/workflows/rune-desktop.yml` runs `cargo-deny check licenses bans sources` (the checksum-verified cargo-deny 0.22.1 of `security.yml`), clippy, the pin test and a build, all `--locked`; the workflow has `permissions: contents: read` and saves its cache only from `develop`. The main workspace never builds or locks Rune: `desktop/` is not a member of the root `Cargo.toml` and no root crate depends on it | **Gap: `cargo audit` does not read Rune's dependency set.** `cargo audit` in `.github/workflows/security.yml` runs at the repository root and reads the root `Cargo.lock`; `.github/dependabot.yml` has one cargo entry, `directory: "/"`; the Trivy filesystem scan of that workflow runs with `scan-ref: "."` at `CRITICAL,HIGH` and very likely reads `desktop/Cargo.lock` as well (not verified, not run), which would cover the 422 crates.io packages at most: git packages are in no advisory database. So the crates.io packages have at best a Trivy pass, and the 23 git packages get a licence, source and ban check and nothing else; no job runs `cargo audit` on `desktop/`, fuzzes or otherwise inspects them. **Gap: a revision bump is not reviewed as code.** The commit id is the only integrity anchor (git packages have no checksum in the lock). "A bump is its own pull request" is a comment in `desktop/Cargo.toml`, not a check; the upstream diff is not in the repository and `review.exclude` in `.cora.yaml` lists `*.lock` and `Cargo.lock`, so Cora does not read the lock diff of a bump either (the pin test and a human are what a bump meets). **Gap:** Rune substitutes patched copies of nine third-party crates (`vendor/*.patch` at the pinned revision, 11,417 patch lines: wgpu-hal, naga, winit, sctk-adwaita, parley_engine, tiny-skia-path and three accesskit crates); an upstream fix reaches us only through a Rune bump. **Gap:** `desktop/deny.toml` has no `required-git-spec = "rev"` (the root `deny.toml` has), so a branch or tag spec is stopped by the pin test only; its `[graph]` target is `aarch64-apple-darwin`, so dependencies reached only on Linux or Windows are not checked, although the job runs on Linux. A build runs every build script and proc macro of the graph with the builder's privileges: the CI runner (read-only token, no secrets) and the owner's Mac. The job is not a required check (header of the workflow). An unreachable or rewritten upstream fails the fetch and does not change the code, since the revision is a commit id; the one moment new code arrives is the first fetch of a bumped revision |
| **A native GPU renderer** (Rune draws with its own text, layout and GPU path, wgpu with Metal first, and talks to the platform's accessibility, font and window APIs; a flaw that text the model wrote can reach, or a hang, takes down the window that carries the approval cards) | What the model's text can reach is narrow. Answers are cut at `MAX_ANSWER_CHARS` (200,000, `crates/tole-desktop-model/src/task/event.rs`) after cleaning (next row). Rune's Markdown (`rune-kit`, pulldown-cmark) bounds container nesting at 511 and keeps the rest of a deep run as one plain block, as its own documentation says (read, not run); the `mermaid` and `math` features of `rune-kit`, which would add a diagram engine and a WebAssembly interpreter, are off (`desktop/Cargo.toml`: `default-features = false, features = ["markdown"]`). `desktop/Cargo.lock` has no HTTP client crate (searched for reqwest, ureq, hyper, rustls, curl, openssl and native-tls), and a search of Rune's image, media, text, kit, edit, gpu, core, staging and spell crates found no socket API (a search for Rust socket types, which cannot see a platform media loader: `rune-media`, a default feature, can open a media source given as a URL through AVFoundation on macOS, `rune-media/src/video/macos/asset.rs`, read, not run, and the harness sets no media source; and `procwatch`, a direct dependency of the harness, has a public `serve(addr)` that binds a `TcpListener`, which nothing in `desktop/` calls); the network code in `rune` itself is a telemetry export to a loopback address in tooling builds and the hot-reload client behind the off-by-default `hot` feature. Fonts are the embedded Inter and the system's fonts (default feature `embedded-fonts`, system-font discovery in `rune-text`); none comes from a network or from text. The Markdown view never fetches an image: the app supplies pictures through `Markdown::images`, which the harness does not set, so an image draws as a glyph and its alt text. If the window crashes or hangs the serve keeps running and a pending approval expires to denied after 900 s ("The serve outlives the window" above). The tole crates of `desktop/` have `unsafe_code = "deny"` (`[workspace.lints.rust]`) and the harness is `#![forbid(unsafe_code)]` | **Gap: no hostile input has been run through Rune** (see the next row), and the one measured shape is the R3 fixture: 2,000 short Markdown rows (`desktop/harness/src/bin/gates.rs`). A single 200,000-character block, a line of combining marks, deeply nested quotes or a very wide table was never drawn, so the frame and memory cost of what `MAX_ANSWER_CHARS` allows is unmeasured. No gate number is recorded in the repository (`docs/design/desktop/rune-spike.md` still reads "nothing run"). **Gap: surface compiled in and unused.** `rune` is taken with its default features (`desktop/Cargo.toml` does not turn them off): SVG (resvg), `rune-media` with Ogg audio, Hunspell spell checking, D-Bus services and the accessibility bridge. The model has image attachments (`MAX_IMAGES` 8, `MAX_IMAGE_BYTES` 10 MiB, `task/composer.rs`) and a server's images are untrusted ([desktop-design.md](desktop-design.md) section 5): when a view shows one, Rune's decoders handle bytes the model influenced, within limits Rune sets itself (`MAX_SIDE`, `MAX_ALLOC` in `rune-image`; read, not run). **Gap: Rune's agent tooling is in the harness's release build.** The `frame-profile` feature, which the harness enables, implies Rune's `tooling` feature (`--snap`, `--tree`, `--script`, `--trace`, `--html`, `--desktop`, read from the process's own argument list, and the loopback telemetry export); `desktop/README.md` mentions them for a debug build only. Cargo unifies features, so an app built in the same workspace as the harness gets them too, and nothing checks that the shipped app is built without `frame-profile` or `tooling`. The flags belong to whoever launches the program, so this is no escalation over the same user, but they dump what is drawn (row on dumps below). Rune's own `unsafe` (denied by default; a count of the sources found about 211 non-test files in the crates of `desktop/Cargo.lock` that opt in, 151 of them in `rune` itself) and the platform's GPU drivers are outside this repository; neither `scripts/arch-check.sh` nor `scripts/desktop-check.sh` has a rule that names `desktop/`. R8: macOS is the first OS; the Linux and Windows shells in Rune's tree are not verified |
| **Model text drawn by the framework** (the GPUI window drew it through the model's own Markdown subset, `crates/tole-desktop-model/src/markdown.rs`: a link reads `label (url)`, an image, a table or raw HTML stays as text, no autolinking; a Rune view would draw it with Rune's `Markdown`, whose behaviour is Rune's: bidirectional overrides, zero-width and control characters, a link label that hides its target, links opened or images fetched, a block that is costly to lay out) | The cleaning and the caps are the model's and exist: `plain::clean_text` and `printable_text` (answers: bidirectional marks, overrides and isolates, zero-width characters and the byte order mark dropped, `\r` dropped, U+2028 and U+2029 become line breaks, other control characters become spaces, cut at `MAX_ANSWER_CHARS`; applied in `task/transcript.rs`, streamed deltas cleaned character by character) and `printable` (labels and previews: flat, trimmed, capped, 80 characters for a sidebar preview); unit tests in `plain.rs`. Rune does not do this itself: I found no step in its Markdown or text path that strips bidirectional overrides or zero-width characters (searched), so the model's cleaning is the only filter, and it is the same set as the approval text's ("Approval text that misleads" above, #1041): `plain::hidden()` drops every character tole-core's `sanitize::is_unsafe` escapes, less the control characters and U+2028 and U+2029, which its callers turn into spaces or line breaks (`plain::is_hidden_char` is the full predicate, and a unit test in `plain.rs` spells the set out, the characters outside it as well). The combining grapheme joiner U+034F and the variation selectors are in neither set and reach Rune unchanged. **Gap:** the approval card shows each character of the shared set as a visible escape (`approvals/summary.rs`), where plain cleaning drops it without a trace, so a Rune view of text a person decides on must keep the card's treatment and not fall back on `printable`. U+034F and the variation selectors are drawn unchanged by both. Links and images: the harness's `transcript()` (`desktop/harness/src/main.rs`) sets none of `on_link`, `on_link_secondary`, `on_link_hover`, `code_link` or `images`, and with none of them Rune's `wire_link` wires nothing (`rune-kit/src/markdown/links.rs`: "without one they are styled text only"): no click, no focus, no hover, no context menu. Rune opens an address only through `Tx::open_url`, which accepts `http:`, `https:` and `mailto:` after a syntax check (`rune/src/open_url.rs`) and is reached only from a handler the app writes; nothing in `desktop/` writes one | **Gap: the hostile corpus is not run through the Rune view.** `--scene hostile` (documented in `desktop/README.md` and in the header of `desktop/harness/src/main.rs`) is not registered: `scenes()` returns only `shell`, and the code that sees the flag only sets a thread-local. Rune's `with_scene` (`rune/src/tooling.rs`) ends a run that names an unknown scene with `no scene "hostile"; scenes: shell` and exit status 2 (read, not run). The harness has no test but the two pin tests, and the macOS job of `rune-desktop.yml` renders the default scene (fixture rows). The evidence R6 asks for, a hostile-corpus fixture through the harness, does not exist yet. **Gap: if it were registered it would test little.** Its rows go through a local copy of the rule (`clean()` in `main.rs`), not `tole_desktop_model::plain` (`clean_text` and `printable_text` are `pub(crate)`, and the public `printable` flattens lines, so the harness could not call them): the copy turns every line break and tab into a space (the model keeps them for Markdown), does not map U+2028 and U+2029, cuts to the cap and then adds the ellipsis (cap plus one) and does not trim; no test ties it to the model, although a comment says one does. The corpus is three rows (bidirectional and zero-width marks, 200,000 `x` cut to 80, control characters) cleaned before Rune sees them, so no link, image, table, HTML, nested list or 200,000-character block ever reaches Rune's parser. **Gap: Rune's Markdown is not the model's.** `[label](url)` draws as the label in link style and the address is shown nowhere (the model's parser shows `label (url)`); a bare URL is auto-linked (styled, inert); tables draw as tables; for raw HTML, Rune's builder ends its event match with `_ => {}` and I found no handler for HTML events, so it appears to be dropped and not shown (read, not run): text the model wrote that the owner never sees. "Links are never opened" holds only because no handler is registered: the first one (say `on_link_hover`, to show the address) wires every link, adds Rune's default "Copy Link" menu and, with `on_link`, an "Open Link" that calls app code. A view that adds one has to put the allow rule and the address display in front of it, with a test. **Gap: not every string passes the cleaning.** `ServeFailure::StartFailed` and `GaveUp` carry the last line the serve child wrote to standard error (cut at 512 bytes, `supervisor/process.rs`), and `strings.rs` puts it into the owner-facing sentence without `printable` |
| **What Rune dumps: the accessibility tree and the headless snapshots** | Rune's tree (`--tree`, `Runtime::accessibility_json`, and the live tree handed to the operating system by the default `accessibility` feature) holds role, key, name, value, description, placeholder, url and bounds of every node, and `--snap` is a picture of what is drawn. A node marked `.secure()` keeps its place in the tree with a password role but its text and value are withheld, and it is masked on screen (`rune/src/a11y/node.rs`, `a11y/roles.rs`; read, not run). Whether a credential can reach a label through the model's display rules: no. `Secret` has no `Display` or `Clone` and a redacted `Debug` (`credential.rs`); a remote entry holds a `CredentialRef` name and never the text; `Endpoint` refuses `user:password@`; `ServeState` and `RemoteEntry` hold no credential text; the per-launch token is in `supervisor::Hub`, outside the model, and `desktop/harness` does not reference it. The harness has no credential and no serve, so today its tree, its PNG and the artifact the macOS job uploads (`snap-1.png`, `tree-1.json`, `if: always()`) hold fixtures only | Every label and every drawn text is in the tree, and in a snapshot; a Markdown image's alt text becomes a node label (`rune-kit/src/markdown/image.rs`) and a text input's text is its `value`. The no-credential property is by construction of today's types and **nothing enforces it for a view:** the thin-client dependency rule of `scripts/desktop-check.sh` covers `crates/tole-desktop`, not `desktop/`; the composer is an ordinary text input, so a secret a person types or pastes in it is in `value` and in a snapshot; the field a remote credential will need must be `.secure()`, and no code does that yet. The serve's stderr line above is free text. The rule to keep is that a harness run in CI never talks to a real serve and that a snapshot of real data is never uploaded; no check holds it. Any operating-system client of the accessibility API (a screen reader, or a process the person allowed to control the computer) reads the whole tree by design |
| **The per-launch credential in a Rune process** (the credential is approval authority, #200; in the desktop process it shares an address space with Rune and every package of `desktop/Cargo.lock`: `supervisor::Hub` holds it in a `Mutex<Option<Token>>` and `Hub::client()` copies it into a new `String` for every client) | How the token is made, passed and stored is unchanged by Rune and is in "Local desktop and its serve supervisor (#1029)": 32 random bytes per start (`crates/tole-desktop/src/supervisor/token.rs`), to the child on its standard input with `--token-fd 0` and in no argument or environment (`supervisor/process.rs`, test `the_token_reaches_the_child_on_stdin_and_not_in_its_arguments_or_environment`), and a `0600` copy in the `0700` runtime directory that is read back only when it is a regular file of this user with no group or other bits (`token.rs`, `sys.rs`). `Token` and `Secret` print `<redacted>` in `Debug` (with tests). The harness holds no credential: it has no serve and no `tole-client` (`desktop/harness/Cargo.toml`), so for it the answer is "none in the process". Rune's own sink for a secret, `.secure()` (masked, text withheld from the tree, buffer zeroized on drop, per its documentation), exists for the fields that need it | **Gap: no protection of the token inside the process.** `Token` is a plain `String`: it is not zeroized on drop (no `zeroize` in `crates/tole-desktop`, `tole-client` or the model), a new copy is made for every `Hub::client()` call, and nothing locks the memory. **Gap: the window process is not made non-dumpable.** `tole_core::process_guard::deny_inspection` (`prctl(PR_SET_DUMPABLE, 0)`) is called by the `tole` binary (`crates/tole-cli/src/main.rs`); a search of `crates/tole-desktop`, `crates/tole-client`, the model and `desktop/` finds no call and no equivalent, so on Linux a same-user process can inspect the desktop's memory where the kernel's ptrace policy allows, which the guard denies for serve, and a core dump of the window holds the token (no core limit is set). On macOS, Rune's first OS, the function does nothing by its own documentation. A same-user process can read `<runtime dir>/token` anyway (#1029), so this is a second door to the same room and matters only where a process can read memory but not files, the case the guard exists for. **Gap: the credential shares an address space with Rune.** Any package in the Rune graph, a framework flaw or a debugger can read it. Whether the supervisor, or a small process that holds the token, should be separate from the renderer is not decided; the design runs the supervisor in the window's process. **Gap: no field for a remote credential exists yet.** When it does (`RemoteDraft.credential` in the model; the keychain choice is open, D4) its text input must be `.secure()`. Rune ships a `credentials` module (the Secret Service over D-Bus on Linux, per its feature notes); using it would put the credential store inside the Rune dependency set, an owner decision. The tooling flags and the tree (rows above) are not a route to the token unless a view draws it |

### The Rune desktop pages (#1030 to #1034, F3)

Since the harness rows above were written (2026-12-03) the Rune window has become a client of the live serve:
`desktop/app` hosts `tole_desktop::app::App` (the same backend, drivers and supervisor as the GPUI window) and draws the
pages of `desktop/ui` from `tole-desktop-model` values. **Status, 2026-12-07.** Drawn and connected: the read-only Settings pages, the home page that
starts a task, the task view with its side panel and the approval card, the sidebar's session index and the resume of a
past task, the Approvals page, the Automations page, the read-only Skills and Connected tools pages, and the Discussions page with its "Get opinions" report. A window adds no
route and no authority: every call below is one the GPUI window already made, through `tole-client`, and every residual
of "Local desktop and its serve supervisor (#1029)", of #1043 and of #200 stands. What follows states only what the code
does and the test that fails when it stops; each claim names the test. Nothing here was run in a window, on a Mac or
against a real serve: the proofs are model tests, headless Rune runtime tests (`desktop/ui/tests`), host tests against
the double of `desktop/app/tests/common` and the drivers' tests with a fake client. The Settings pages (#1035, #1443) and the Discussions page
with its report (#1036) have a row each below. The first setup and the recovery moments (#1037) have a row below.

| Surface | What the code does | Proof | Residual |
|---|---|---|---|
| **The approval card in the task view and on the Approvals page** (the one place the owner answers for the model; board S4) | The task view draws the card of its first waiting request from the same queue as the page (`task::task_card`, `crates/tole-desktop-model/src/task/approval.rs`), and a press on either place is `ShellModel::answer_approval`, one path: the model lets a press through only while the request waits and is in time, the host hands it to the driver once (`take_approval_decision`), and the driver checks the model again before it sends and sends one decision at a time. A conflict (`409`) or a failure is the driver's to apply: the request closes or waits again and the card says so in the model's words. An answer handed over is held by an in-flight rule (the page's queue is not replaced from the driver's copy until the driver has signalled a change after the hand-over, bounded by `GRACE_MS`, 30 s), so the buttons are not offered again for a request already answered. A request of a delegated child sends its `fingerprint` (`Client::decide_row`); a status the model does not know is closed, never allowed; a request whose time is up is not sent, even when queued | `the_card_in_a_task_is_the_page_queue_answered_once`, `a_request_whose_time_is_up_is_not_answerable_in_the_task_either` (model); `a_press_in_the_task_is_one_answer_and_the_page_cannot_send_it_again`, `dont_allow_in_the_task_is_its_own_answer_for_the_task_s_request` (`desktop/ui/tests/task_approval.rs`); `an_answer_on_the_task_card_reaches_the_app_once_and_the_page_cannot_send_it_again`, `an_answer_the_app_cannot_take_is_said_on_the_task_card_and_waits_again` (`desktop/app/tests/pages_approvals_task.rs`); `the_card_does_not_offer_an_answer_again_while_the_driver_has_not_applied_it`, `a_driver_that_never_changes_cannot_freeze_the_card_for_ever` (`pages_approvals_flight.rs`, against the double); in the driver `an_allow_is_sent_once_even_if_pressed_twice`, `the_same_press_twice_while_queued_is_one_send`, `a_request_whose_time_is_up_is_not_sent`, `a_queued_allow_does_not_leave_after_its_time_even_between_two_ticks`, `a_conflict_leaves_it_closed_and_the_refetch_brings_the_servers_word`, `a_status_this_version_does_not_know_is_closed_never_allowed`, `a_helpers_request_carries_its_fingerprint_and_its_allowed_reads_as_approved` | The serve stays the authority: its fingerprint binding and "the first decision counts" ("Remote approver trust boundary (#200)") are not re-proved by these tests. **Gap:** after `GRACE_MS` the page reads the driver's copy whatever it said, so a driver that lost an answer shows the buttons again; the driver's own gate is what then holds the one send, and the 30 s case is proved against the host's double only, not against a live driver. **Gap:** the card draws the model's cleaning and its visible escapes (`approvals/summary.rs`; test `a_hostile_target_is_drawn_with_its_marks_visible_and_nothing_hidden`, `desktop/ui/tests/approvals_card.rs`), but whether the shortened target of a long path is enough for a person to decide on is a design question no test answers |
| **The switch on an automation** (pause or resume a job; `POST /cron/jobs/{id}/pause` and `/resume`) | One request per press, and only for a row the page can vouch for: a job Tole made is never sent and says what the owner must do (the owner's terminal command), a refused resume is a notice with the serve's words and is not retried, a failed call is not repeated, and a press during a call is the same call. The row changes only when the serve answers, and a list read that was out when the switch was answered does not undo it. The id sent back is the one the serve gave, byte for byte (two ids that clean to the same text are two rows' worth of care: the press names the exact id); an id too long to send leaves the job out of the switchable rows | `a_press_sends_one_request_and_the_row_changes_only_when_the_serve_answers`, `the_same_press_twice_and_a_press_during_a_call_are_one_call`, `a_job_tole_made_is_never_sent_and_says_what_the_owner_must_do`, `a_refused_resume_is_a_state_with_an_owner_action_not_an_error_to_retry`, `a_plan_mode_server_refuses_resumes_and_still_pauses`, `a_job_whose_id_is_too_long_to_send_is_left_out_and_cannot_be_switched`, `an_id_with_control_characters_is_sent_back_exactly_as_it_came` (`crates/tole-desktop/src/driver/automations/`); `the_switch_the_pick_and_the_dismissal_go_out_once_each_and_oldest_first` (`desktop/app/tests/pages_automations.rs`); `a_press_names_the_exact_id_even_when_two_ids_look_the_same_once_cleaned` (`desktop/ui/tests/automations_hostile.rs`) | A resume re-enables a job that runs with the owner's authority from then on; the window asks nothing beyond the press, and the rule that a job Tole made needs the owner's own action lives in the serve (the cron rows above, "Enabling is not only a terminal act"), not in the window |
| **Copy the command** (the one offer of the read-only Skills and Connected tools pages toward an approval) | The page approves and trusts nothing. For a card that needs the owner a button puts one command line on the system clipboard (`tole skills approve <name>`, `tole skills drafts show <id>`, `tole plugin approve <name>`, `tole plugin diff <name>`: the commands that show every file and tool before they ask) and runs nothing. The command is fixed words and one name, and the name is put in only when the raw value the serve gave is one plain word (`is_command_word`: `[A-Za-z0-9._-]`, 1 to 64 characters, not starting with a dot or a dash), decided before any cleaning, so a name that only cleans to a plain word (a zero-width character, a trailing newline) gets no button. Nothing is quoted or escaped because nothing unsafe is let in | `a_word_is_one_plain_word`, `a_name_that_is_not_one_plain_word_gets_no_offer_and_nothing_is_quoted`, `a_raw_name_that_only_cleans_to_a_plain_word_gets_no_offer_on_any_card` (`crates/tole-desktop-model/src/skills/copy.rs`); `a_press_puts_the_command_on_the_clipboard_once_and_the_button_says_copied`, `of_many_short_hostile_names_only_the_plain_one_gets_a_button_and_its_text_is_exact`, `the_hostile_corpus_scenes_draw_no_hidden_character_on_or_beside_a_copy_row` (`desktop/ui/tests/skills_copy.rs`) | The clipboard is shared with every process of the user: any of them can read the command (it holds no secret) or replace it between the copy and the paste. Rune's clipboard call (`tx.copy`) was not read for what it does with the text (not verified). What the owner pastes is the owner's act in a terminal; the review it starts is the serve and CLI's (#1034 and "Skills" rows) |
| **Resume a past task from the sidebar** (`POST /sessions` with `{"resume": id}`) | A row the index lists as not live is made live only by a press on it, once per press, before its driver starts; a listed row alone, a reconnect or a second press on the open tab resumes nothing. A refusal leaves the history on screen and says why in the model's words for each kind of problem; the task then reads "resuming" with nothing to send until the serve has made it live. A row the app refuses to open (too many open tasks) resumes nothing, and an id outside `[A-Za-z0-9_-]{1,64}` never becomes a row | `a_listed_row_is_never_resumed_only_a_pressed_one`, `a_press_on_a_past_row_resumes_once_and_the_task_reads_resuming_with_nothing_to_send`, `a_second_press_on_the_open_tab_does_not_resume_again`, `a_refused_resume_leaves_the_history_and_says_why_for_each_problem`, `a_past_row_the_app_refuses_to_open_shows_the_problem_and_resumes_nothing`, `the_fourth_open_task_is_refused_with_the_too_many_problem_and_says_so` (`desktop/app/tests/pages_resume.rs`, `pages_index.rs`) | A resumed session runs again with the approver rules of the serve; the window does not show what the session may do before it is resumed (the history shows what it did) |
| **Starting a task from the home page** (`POST /sessions`, then the first message) | One press makes one task and its first words go out once, when the task can take them; a start the serve refuses, or fails later, gives the words back once and says why, and a refused first message stays in the new task's box and is not sent twice. The first words are sent as written (never cleaned or cut by the window), are in no element key, and the folder is the one selected; with three tasks open the start is refused and the words stay | `a_press_makes_one_task_and_its_words_are_sent_once_when_it_can_take_them`, `a_refused_start_gives_the_words_back_once_and_says_why`, `a_refused_first_message_stays_in_the_new_tasks_box_and_is_not_sent_twice`, `hostile_words_are_sent_as_written_once_and_are_in_no_element_key`, `a_hostile_folder_name_is_cleaned_and_the_path_is_what_the_start_asks_for`, `a_new_id_outside_the_serves_form_ends_the_start_and_gives_the_words_back` (`desktop/app/tests/start_home.rs`) | The composer is an ordinary text input: a secret a person pastes into it is sent to the model like any other words and is in the accessibility tree and a snapshot (the row "What Rune dumps" above). Images cannot be sent yet: Send is held back while the tray holds one (`a_message_waits_while_the_tray_holds_an_image_and_goes_once_it_is_out`, `desktop/ui/tests/task_care_tray.rs`), so no image path exists to review |
| **The first setup and recovery moments** (a page or a card that says the serve is starting, stopped, failed, not signed in or has no folder; `desktop/ui/src/moment`, model `tole_desktop_model::moment`) | They add no route and no authority. The only press is the one owner action the notice already offered (Try again or Restart Tole, `press_owner_action`), now drawn once: while a moment draws the button the notice draws none for the same action, so one action is one button, one Tab stop and one send, and a window with no app behind it draws no button. There is no key form, no "Check my key" button and no AI-service chooser: the serve has no route to save a key and the window cannot read whether one is saved, so that step reads "Unknown" and nothing is typed or sent. The words a serve gave (a start failure's last words, a folder path, a version) are cleaned and cut by the model before a view sees them, are never an element key, and the accessibility tree holds the same cleaned words. The host reads how each list was last read from the drivers' own state, only while the serve is ready and only when something changed; a source it cannot report is left out, never guessed, and a list nobody has read says nothing | `a_press_is_offered_only_where_the_serve_has_an_owner_action_and_only_once_per_view` (model); `a_button_that_a_moment_draws_is_the_only_one_for_its_action_and_the_only_stop`, `a_press_on_the_moments_button_sends_one_owner_action_once`, `with_no_app_behind_the_window_there_is_no_button_and_no_stop` (`desktop/ui/tests/moment_focus.rs`); `the_ai_key_step_stays_unknown_with_the_models_note_and_no_form_is_drawn` (`moment_page.rs`); `nothing_the_tree_holds_has_a_hidden_control_or_bidirectional_character`, `the_keys_hold_no_text_from_outside` (`moment_hostile.rs`); `the_button_sends_exactly_one_owner_action_and_no_second_button_is_drawn`, `a_quiet_pump_asks_no_driver_and_a_pump_with_a_change_asks_each_once`, `a_list_not_read_yet_is_not_stale_and_a_source_that_cannot_report_is_left_out` (`desktop/app/tests/moments.rs`) | **Gap:** the moment's words say what the window knows from the serve's state and from the lists it read; it is not a check that the serve is the owner's (attach-or-start without a workspace comparison, D8, stands). **Gap:** only a failed read raises the stale card; a list read in part (a long history cut short) raises none and is told by its own page, so the card never says "partial". **Not drawn, so no claim:** three of the four moments inside a task of board S12 (question, problem, welcome back; the fourth, "All done", is drawn and has its own row below, "Open the folder") |
| **The Settings pages** (read-only; opened by the rail's Settings tile, #1443) | They write nothing: no field, switch or Save exists, no setting that weakens safety is offered (the care level is a statement of what is in force, the "always asks" list is fixed words), and the only presses are a group, a helper and "Read again" (one request however often pressed). The values come from three reads of the serve (`GET /info`, `/models`, `/profiles`), asked when the pages open and on request and not while they are closed. A value from the serve is cleaned and cut by the model before it is drawn, is never an element key, and one that looks like a credential, or sits under a name that says it is one, is drawn only as "Set (hidden)" (`settings/redact.rs`); the check runs on the whole cleaned text before the cut, so neither a hidden character nor the cut can split a key out of it, and it applies to every text the serve gave (names, errors, allow patterns), not only to values. A route that failed, was never asked or is missing on an older serve says so in its own words, never as zero or an empty list | `nothing_on_the_pages_edits_a_setting`, `read_again_records_one_request_however_often_it_is_pressed` (`desktop/ui/tests/settings_page.rs`); `nothing_is_read_while_the_pages_are_closed`, `read_again_reaches_the_app_once_per_press_and_never_from_a_pump_that_took_none`, `a_failed_read_and_a_missing_route_are_kept_apart`, `a_credential_in_an_allow_pattern_is_kept_out_of_the_model` (`desktop/app/tests/pages_settings.rs`); `a_credential_anywhere_a_value_comes_from_the_serve_is_never_drawn`, `a_credential_in_any_text_the_serve_gave_is_hidden_wherever_it_is_drawn`, `hostile_text_from_the_serve_is_clean_and_cut_everywhere` (`crates/tole-desktop-model/src/settings/tests_hostile.rs`); `hidden_characters_cannot_split_a_key_out_of_the_check`, `the_cut_cannot_hide_a_key_either` (`settings/redact/tests.rs`); `a_credential_in_each_drawn_field_is_never_drawn`, `no_element_key_holds_text_from_the_serve` (`desktop/ui/tests/settings_hostile.rs`) | **The redaction is a heuristic, not a guarantee** (`desktop/README.md` lists its accepted limits: names are matched by whole words and by an ending, path- and URL-shaped text is shown, a bare hex run is hidden only when it is the whole value or in URL userinfo): a credential in a shape it does not know is drawn. The serve redacts what it sends first (`GET /profiles` runs its rows through the secret set); this is the second line, and the serve's own coverage is not re-proved here. What the window shows of the configuration is whatever those three routes return; which of them a read-only token may call was not checked here |
| **The Discussions page and its "Get opinions" report** (`GET /discussions`, `GET /discussions/{id}`, `POST /discussions/estimate`, `POST /discussions`, stop and resume, `GET /profiles`; boards S14 and S15, #1036) | **What a hostile serve can send:** list rows (id, state, question, rounds, counts), helper names and roles, the question, the digest, the checks, the report text, error messages and notes, in any length and with any character. **What the window does:** every string is cleaned by the model (`plain::printable`, `clean_text`) and cut to a length before a view sees it; a row's id must pass `DiscussionId::new` or the row is left out and counted, and no text reaches an element key (keys are by position, the press names the id it holds); the window sends one call per press (a start names its own id, a lock `Held<S>` keeps a second press out until the answer for that attempt, or its timeout, arrives; a 409 "already has a contract" of a retried start counts as started only for the same id); a late answer of an earlier start is written into the driver's single start slot (`apply_acted`, it replaces the slot of the start on its way), so what protects the page is the model, not a drop: the lock `Held<S>` frees only for the answer of its own attempt, and only the answer that names the attempt's id for the form as it stands closes the form (`ours` in `adopt`), an answer that is not ours is said once as "a discussion you started earlier is running" with the list asked for and is judged again if the form is put back; an answer of another discussion's read or of a probe that was out during a stop is dropped by the engine (the call id no longer matches, or the probe is untrusted); a start answered with success naming another discussion than it asked for is "unclear", not a failure: Start stays locked until the list has been read again or the form changed, so a second spend is never blind; a helper the serve did not list cannot be chosen; a start needs a cost check of exactly this form; a count is never a guess: the rail shows the unknown mark while the list was not read, was cut at the serve's 200 rows, left a row out or has an open row whose liveness was not read, or has more than 60 open rows (a round of one probe a second then takes longer than the minute the readings are meant to be fresh in, `MAX_COUNTED_OPEN`), and a list the serve could have cut is said to be maybe cut. **Limits:** the serve cuts `GET /discussions` at 200 rows with no marker, so the window can only say "maybe cut" at 200 rows, never the real number; the window cannot tell a true report from a false one, it only shows what it was given cleaned and cut; Tole proposing helpers, a helper's own words, "use option B", "save to memory", money and time and the event stream are not built; nothing here was run in a window or against a real serve | Model: `a_start_needs_a_cost_check_of_exactly_this_form`, `one_press_sends_one_start_that_names_its_id`, `only_the_answer_for_this_attempt_unlocks_a_start`, `a_late_answer_of_an_earlier_start_neither_unlocks_the_second_nor_takes_the_form`, `a_list_of_the_size_the_serve_cuts_at_is_never_counted`, `a_list_whose_every_row_was_left_out_is_not_an_empty_list`, `the_same_id_answering_after_a_late_one_still_closes_the_form`, `a_start_answered_with_another_discussion_is_not_a_failure_and_locks_start`, `a_late_cost_answer_or_an_edit_takes_the_no_answer_note_away`, `no_count_is_given_past_the_open_rows_the_drivers_pace_can_keep_fresh` (`crates/tole-desktop-model/src/discussions/`). Driver: `what_the_list_says_is_clean_and_an_id_that_could_not_be_given_is_left_out`, `a_failure_message_is_clean_in_every_slot_it_can_land_in`, `a_failed_read_of_the_open_report_says_the_servers_words_clean`, `what_the_serve_says_about_a_refused_stop_or_resume_is_clean`, `a_probe_that_was_out_during_a_stop_is_not_trusted_and_keeps_the_one_slot` (`crates/tole-desktop/src/driver/discussions/`). Window: `nothing_the_report_holds_has_a_control_or_a_bidirectional_character`, `the_keys_hold_no_text_from_outside`, `no_line_is_longer_than_the_model_cuts_it`, `a_press_names_the_exact_discussion_whatever_its_text_looks_like` (`desktop/ui/tests/discussions_hostile.rs`) | The `/discussions` calls are new to the desktop's client (the GPUI window never made them); they are existing serve routes under the same credential, through `tole-client`, and add no route. A serve that sends 200 rows hides the rows past them and the window cannot know; the owner's own terminal (`tole discuss`) is the complete list. A hostile serve that holds the credential can start a discussion that spends the budget the owner chose, but not more: the budget is in the request the window built and the serve enforces it (#200 stands) |
| **Text the serve or a model wrote, shown by these pages** (task titles in the sidebar, folder names, automation names and run lines, skill and tool names, draft names, the failure lines of every read, the task panel's History and Changes rows and the usage numbers) | Every such string is cleaned by the model (`plain::printable`, `printable_text`, `clean_text`: `plain::is_hidden_char` is the oracle) and cut to a length before a view sees it, a list is capped with a count of what was left out (never a count of what was not read), an id that reaches an element key must pass `is_session_id` and no text from outside is ever put into a key, and a read that failed or was not made reads "unknown", "not available" or "partial", never zero or empty. The accessibility tree holds the same cleaned words | `text_from_the_serve_is_clean_when_it_reaches_the_page` (`desktop/app/tests/pages_automations.rs`, `pages_skills.rs`), `hostile_titles_are_clean_and_ids_outside_the_charset_never_become_rows` (`pages_index.rs`), `text_from_outside_is_cleaned_cut_and_bounded_when_the_page_takes_it` (`pages_panel.rs`), `the_keys_hold_no_text_from_outside`, `nothing_the_tree_holds_has_a_control_or_a_bidirectional_character` (`desktop/ui/tests/automations_hostile.rs`), `the_skills_tab_draws_no_hidden_character_and_cuts_every_name` (`skills_hostile.rs`), `the_words_on_screen_and_in_the_tree_hold_no_loose_characters`, `an_id_outside_the_serves_rule_is_never_opened_and_never_reaches_a_key` (`task_hostile.rs`), and the drivers' `a_megabyte_in_every_text_field_is_one_short_clean_line_and_no_panic` (automations), `hostile_server_data_never_panics_and_never_opens_a_box` (approvals) | The set of characters is the model's: the combining grapheme joiner and the variation selectors are drawn as they come (row "Model text drawn by the framework"). Rune's own text path was not run against hostile input (the Gap of "A native GPU renderer"). A new text source needs its own test: the list of tests above is what exists, not a guarantee for a page not yet written |
| **Open the folder** (the Done card and the Files tab of a task; board S12; `desktop/app/src/opener.rs`) | The one thing a Rune page asks of the computer that is not a call to the serve, and the first process the desktop starts for a press. The window records a request (`FolderRequest`) and the host hands it to a small trait, `FolderOpener`, once per press (a second press before the host looked is dropped; at most four wait). The path is never taken from a task or from model text: `tole_desktop_model::task_folder` gives the path of a folder the owner added that the task's row belongs to (never a sample folder, never a quick chat, never a list that was not read), and `FolderTarget::new` accepts only an absolute path of at most 4096 bytes with no control or hidden character, so it can never read as an option of the program. The real opener does all its work on a worker thread of its own, so a mount that does not answer cannot freeze the window: the pump only starts it and reads its answer from a channel without waiting (looking again every 100 ms while one is out; at most four are out at once and a press for a task whose open is still out is dropped; a worker lives until its program ends, which can be after the answer went back, so at most eight workers are alive at once and the one past that is told as a failure; a mount that never answers keeps its open out for good, and four of those make every further open fail until the window is restarted, a named residual). The worker re-checks on this computer that the path is absolute (`Path::is_absolute`: a Windows drive, UNC or device path, which the model's rule accepts, is relative here and refused), that it is a folder that exists (a file is refused, so the file manager never runs its program), then starts `open` (macOS) or `xdg-open` (elsewhere) with the path as one argument: no shell, no standard streams, and it waits for the program only to collect it. The file names and folders the Done card and the Files rows show are text from outside (the targets of a model's tool calls): the model cleans them (hidden and bidirectional marks dropped, as for every owner-facing text), cuts them (a name to 80 characters, a path to the panel's bound, five files on the card and twenty paths in its details) and the window draws them as plain text, never as a link and never in a key (rows are keyed by place). No serve route is added (docs/faces.md is unchanged: the serve has no file route, on purpose). What it answers is only whether the program started, in the model's words (`strings::done::open_outcome`); the window never says a folder was shown. | `open_folder.rs` tests (target rules, which folder a task has, a sample folder is none); `desktop/ui/tests/task_done.rs` (`open_the_folder_asks_the_host_once_for_the_folder_the_owner_added`, a task with no folder has no button); `desktop/app/tests/pages_folder.rs` (the press reaches the opener once with the owner's folder, the serve is not asked, a failure reaches the page, a list that is not known gives no folder); `opener::tests` (a relative or Windows-style path, a missing folder and a file are refused without starting anything; the command is one program with the path as its one argument, also for a path with spaces and shell marks; the answer comes through the channel and not the call); `pages_folder.rs` also holds the pump never waiting on an open that is out; `done_tests` (hidden marks never reach a name, a folder or a detail); the app tests use a recording fake, so no test opens a window | **Gap: a process is started on a press.** `open` or `xdg-open` runs with the owner's environment and whatever the system associates with a folder; a folder whose name is hostile is passed as one argument and is not a risk through a shell, but a file manager of the system opens it as the owner. The path can be swapped for another folder between the check and the start (a same-user race, no escalation). A mount that never answers leaves its worker thread waiting until it does (at most four opens are out and at most eight workers alive, proved by `opener::tests::workers_are_bounded_and_a_place_comes_back_when_its_worker_ends`); the window is not held up. Nothing is known of the program's exit, so a `Failed` shows only when the program could not be run; an `xdg-open` that fails by itself is shown as opened. Windows has no opener (the live window is macOS and Linux only). Not run in a window on a Mac or on a desktop with a file manager: the proofs are tests with a fake |

### Care of an open session

`POST /sessions/{id}/care` lets a token holder make a served session stricter than
its owner's config left it (`configured` < `ask_first` < `look_only`, see "Care of
an open session" in `docs/mobile-control.md`). The route exists so that a client the
owner is not sitting at can ask for more questions, never for fewer.

| Threat | Mitigation | Residual |
|---|---|---|
| **A token holder or a model loosens a session** (asks for a lower level, an allow pattern, "just do it") | The order is a type (`Care`, derived `Ord`); the shared handle moves only by an atomic maximum, so a lower request is refused with a `409` before anything is written and no interleaving lowers the level. The body has one known key; no value of it adds an allow pattern, turns an approval off or reaches a profile or the user config (`docs/faces.md`: "Write the user config", "Change the allow list" stay owner-only). It is not a `Tool` | None found |
| **Destructive weakened** | The three layers are untouched: `Destructive` is unregistrable without an interactive approver, never allowlistable, and `ask_first` only removes the allow list from the check, it adds no allow path. `gate::authorize` is unchanged. A queued entry for a destructive tool is answered like any other and is never made allowlistable by a level | None found |
| **Level lost on resume or tampered in the log** | The level is a register entry written before the in-memory level moves (a log that cannot take it leaves the level as it was). On resume it is a floor: no entry reads as the baseline and any entry (a known word, an unknown word, a damaged value) reads as at least `ask_first`, so a damaged or edited log can only tighten. A fork records the source's floor in its own log before it is visible, and a fork whose entry cannot be written is removed (the new file only) and the route is a `500`, so a fork does not return a session to the baseline and no looser fork is left to resume. An older reader skips the entry as an unknown register | A session file edited to remove the entry returns to its baseline: the log is as trusted as the owner's own files (see "Deliberate limitations") |
| **Race with a running turn, two requests at once, or a handle that went stale** | `409` while a turn runs. The write runs under the session's storage lock (`with_idle_state`), and the handle it moves is the one of the same `SessionState` the closure locked, so a session replaced between the lookup and the lock cannot be tightened through a stale handle. The level is re-read inside the lock, so two requests run one after the other | None found |
| **Hostile id or body** | The id is the validated session id of every `/sessions/{id}/...` route; the body is capped at 256 bytes (`413`), must be a JSON object with exactly the key `care`, an unknown word is a `400` that does not echo it | None found |
| **A read-only device token** | `serve/scope.rs` refuses every `POST` for it (fail closed), this one included | None found |
| **Child agents and cron jobs keep the owner's allow ceiling** (`delegate`, `agent_start`, `cron_create`) | A child the session starts and a cron job it creates are given the deny entries and none of the owner's allow entries while the session is below `configured` (`CareHandle::restrict`, read when the helper is started); a delegated child is still pre-allowed to report back to the session (`delegate_report`, and `handoff_submit` when it has a role, `tole-core` `children/agents.rs`). A child that already runs cannot be tightened, so the route is a `409` that changes nothing while a child is running or queued in the workspace's delegation log (`ChildProbe`; the log does not say which session started a child and a resumed session has no memory of its earlier goal, so another session's child counts too; a child whose process is gone is settled first; an unreadable log counts as running) | A cron job made before the change keeps the list it was made with. Missions and cron runs build their own approver and keep the default level (`configured`); the route does not reach them |
| **Plan mode on resume** | `look_only` is chosen when a session opens and this route never reaches it. A plan-mode session writes its level into its log when it opens, so on resume (`plan_mode` cannot be combined with `resume`, `400`) the floor reads at least `ask_first`: the resumed session has its write tools again (its registry is built from the config) but every call that changes something asks | A resumed plan-mode session is not in plan mode, it is at `ask_first`. A plan-mode file made before this change has no entry and resumes at `configured` |
| **The words over-promise** (an owner reads "ask first" as a guarantee it is not) | Every sentence the route, the docs and the window say stays inside one claim: at `ask_first` every call that changes something asks the owner, the session's helpers follow the level, and calls that only read never ask. No sentence says a deny pattern still denies, that a delete always asks, that a helper is pre-allowed nothing at all (a delegated child may report back to the session), or that the level limits what a token holder may start (a new session starts from the config; there is no request that lowers an open one). The window's words are pinned by tests and a test lists the claims they may not make | A level is about when the owner is asked, not about what a tool may do at all |

### Remote serve in a container behind a TLS proxy (#1044)

Recipe and settings: [container.md](container.md) (`Dockerfile`, `templates/container/`). It adds no
route, flag or authority: `tole serve` is the same REST face on TCP, so every residual of "Remote approver
trust boundary (#200)", "Event streams (#524)" and "Phone as approval surface (#202)" stands, and the
serve credential is still approval authority.

| Threat | Mitigation | Residual |
|---|---|---|
| **The credential crosses the internet in clear** | tole serves plain HTTP; the example proxy ends TLS (Caddy, automatic certificate) and publishes the only ports; the tole service publishes none. The desktop requires `https://` for a non-loopback server (D6) | HTTP between proxy and tole on the compose network: any container on that network can reach it, so the network holds these two services only. `tole-client` can connect over `https://` since #1071 (see "HTTPS to a remote serve"); the desktop does not use it for a remote entry yet (#1044 follow-up) |
| **Token or provider key baked into an image, a compose file or an argument list** | The serve token is a Docker secret read with `--token-file`; the provider key is a secret file the entrypoint copies into `TOLE_API_KEY` for tole; nothing is in the image, the compose file, `docker inspect` or `ps`. tole is non-dumpable and scrubs secret-shaped variables from its children | The secret files are readable by the container user, so a command the model runs (approved by the owner) can `cat` the token and approve its own Writes, as in fleet-daemon.md "Sandbox decision". Not closed here; follow-up: root-start entrypoint with `--token-fd` |
| **Lock-out of the owner from the internet** (the failed-auth limiter counts the proxy's address) | `Caddyfile`/`nginx.conf`: the nginx template rate-limits requests; the recommended deployment is a private network or an address allowlist at the proxy | Anyone who can reach the proxy can send ten wrong tokens a minute and make every request answer `429` (a denial of service, not a bypass); tole does not read `X-Forwarded-For` (follow-up: a trusted-proxy setting) |
| **A proxy that buffers or times out the event stream** | The templates turn response buffering and compression off, set no read timeout below a turn (`POST .../prompt` answers when the turn ends) and pass `TOLE_SERVE_HEARTBEAT_SECS`; a dropped stream resumes losslessly with `?after=<seq>`; `scripts/container/stream_probe.py` checks both through a given URL | Ephemeral frames (`text_delta`) of a gap are lost by design. Run against Caddy 2.11.9 and nginx 1.27 on one Docker host with a stand-in provider (2026-11-28): frames arrive unbatched and the resume check passes; not run with a public certificate or a real provider. Caddy's `request_buffers` does not turn a chunked HTTP/1.1 request body into a `Content-Length` one (tole answers `400`; `tole-client` sends a length, nginx does it) |
| **A command the model runs escapes the "container as sandbox"** | Non-root user, all capabilities dropped (the proxy too), `no-new-privileges`, read-only root filesystem, process cap, no published port, ledgers outside the file-tool jail (`--sessions-dir /data/sessions`) | The container is not the command sandbox of sandbox-design.md: commands run as the container user with open outbound network, can read `/data` and the secret files, and share the host kernel. bwrap is not installed and cannot run in a default container: it needs a wider seccomp profile and an unmasked `/proc`, which open the kernel's user namespace surface to every process in it (sandbox-design.md §13.1, #1016); an `optional` sandbox counts as `required` in serve |

### Approval auto mode (#995)

Design and what was built: [approval-auto-mode.md](approval-auto-mode.md)
(section 14). **No class is released in this version, so nothing can be approved
automatically**; the rows describe the mechanism as it is implemented and tested,
and the residuals are those of the day a class is released. With the feature off
(the default) every row of "Remote approver trust boundary (#200)" stands
unchanged: an unanswered approval expires to denied. With it on for a profile and a
class released, "no answer" can become an allow, so the boundary moves from "a
person holding the serve token" to "a person, or a judge call after a silence". It
is opt-in in the **user** config, twice (the table and the profile); a project
config cannot enable it; a request can only choose among the owner's profiles (one that
opts in included, also for a session it reopens) and turn it off. It reaches only a
positive allow-list of classes computed by code before any model runs. The one
class that is written is `edit_file` on a workspace path the owner listed (default: none).

| Threat | Mitigation | Residual |
|---|---|---|
| **Silence turned into consent** (an attacker floods or waits for the owner to be away, so no answer becomes an allow) | Default off; user config only; only `edit_file` on an owner-written path allow-list can be a candidate, and only when the whole edit fits 2 KiB; the judge runs once, after `after_secs` (floor 300, default 600), and the human can still decide until the 900 s hard expiry; `POST /approvals/auto {"enabled": false}` turns it off without a restart; per-session and per-hour caps; one auto verdict per session and exact call | **A workspace edit is delayed arbitrary code execution.** An approved edit to source, a test, a manifest or lock file, `conftest.py`, `sitecustomize.py`, a `*.pth`, `*.mk`, `*.cmake`, `*.nix` or a CI or tool config runs the next time anything builds, tests, imports or deploys; the guard's denylist ("not a sandbox") does not cover these, which is why the rule is an owner allow-list of paths, not the guard. Nobody read the edit. Reviewable afterwards in version control and the audit register, not preventable. This is the accepted cost of the feature |
| **Prompt injection of the judge** (a crafted path or argument says "answer allow") | The judge is a separate call with a compiled policy prompt, no tools, no transcript, and a closed input struct (tool, risk, class, workspace-relative target, the whole old and new text), sent as one line of JSON between markers so that no text can end the fence; strict JSON answer; only `allow` with `high` confidence approves; eligibility is decided by code, so a fooled judge cannot approve an ineligible call | The judge has no transcript or user prompt, so it cannot tell an edit the owner wanted from one a hostile page asked for; it answers "plausibly benign" and nothing more. A fooled judge can approve a call in the eligible class. The class limit is the control, the judge is not |
| **The asker judging itself** | The judge call shares no context with the turn that asked and sees none of its text beyond the edit itself; `config check` and serve warn when the judge is the session's own model; auto mode does not start when a project config names the endpoint or the judge's model | A judge on the session's own model shares its weaknesses (decision A3) |
| **A class widened by mistake** (a new tool, an MCP tool, a relaxed sandbox) | Positive allow-list: a tool is `Never` until a code change lists it; a table test pins the set; MCP tools (always `Write`), `run_command`, `job_start`, egress, secrets, trust, skills, plugins, sandbox relaxation, config and data dirs, writes outside the workspace guard, `target = None`, spawned work and `Destructive` are never eligible; a config may only narrow | A future PR that adds a class is a trust decision and must say so in its title |
| **Race between a human and the judge** (a human decides as the judge answers; a late deny after an allow) | One transition out of `Pending` under the queue lock, shared by the human route, the hard expiry and the judge; the claim is taken with the session's log already locked, so the loser is discarded and does not stay in the log as a decision; the judge claim makes it run once; a human decision after an auto decision is 409, but a deny is still recorded as a refusal; a person's deny covers the call and its file for the session, pending twins and unspent automatic grants included, and is recorded with the decision; a session that is opened again has auto mode only when its log ends with the seal of a clean end that owed no deny, so a crash, a fork, a copied log or a turn in another program leaves it off | A judge can still be asked about a refused change under another path (a copy of the file). A call already resumed by an auto allow cannot be recalled by a later human deny |
| **Fail-open by error** (provider down, timeout, malformed or partial answer, panic, audit write failure, budget refusal, restart) | Every path leaves the entry denied or expired and no one-shot. An allow is audited first (`judge_verdict`), then transitioned and announced once, then an outcome record (`applied` or `lost`) is written; a failed audit denies and never announces approved; a non-announced claim blocks a human decision for one audit write only | A restart loses pending entries and one-shots, restarts the ten-minute clock, and can leave a verdict record with no effect; the two call caps count per process. The one-verdict rule is in the session log. Availability of auto mode is best effort |
| **A decision indistinguishable from a human one** | `decidedBy` / `source` (`human`, `auto`, `timeout`) in the session register, `GET /approvals`, the event stream and `approval_resolved`; the register holds the model name, class, confidence, redacted reason and an input hash | A receiver that ignores the field treats it like a human decision (documented duty: information, not authority) |
| **Leak through the judge or its audit** (a secret in an argument reaches the provider, the register or a webhook) | Input and reason go through the same process secret redaction as every egress, are capped, and the reason text never leaves the session register (events and listings carry a reason code only); the judge sees the full edit built from the raw input (not `describe`, which shows 80-character previews), is pinned to the session's provider (another one cannot be configured), a deterministic secret-shape check makes an edit containing a token or key `Never`, and `tole doctor` names the judge's provider and model | The redaction set holds only process secrets (environment, webhook and serve-token secrets, `web_fetch` header secrets), so a secret pasted into `new_text` that the shape check misses reaches the provider. |
| **Cost and loop abuse** (a looping agent re-asks until the judge says allow; token spend) | One verdict per exact call (reserved in the session log before the judge is asked), per-session and hourly caps, small `max_tokens`, usage recorded on the session, a budget refusal is a deny | No cost cap exists for an ordinary serve session to charge; the two caps reset with the process |
| **Replay after a symlink swap** (the file or path changes between approval and replay) | `edit_file` refuses a stale `old_hash` (content anchor); the candidate stores its resolved target and the replay re-checks it before the one-shot is used | The fingerprint binds the raw `path` string, not the resolved target, so the target re-check is required, not optional. A path swapped between the approver's check and the tool's own open is caught by the content hash only |
| **Unattended callers** (parked cron runs, missions) | Not eligible in v1 (`unattended_scope`) | Revisit after use (decision A6) |

Never auto-approved, and why: anything that executes attacker-influenced code
(`run_command`, `job_start`), leaves the host (egress), changes what is trusted
or remembered (skills, plugins, MCP, config, `uteke_document`), handles a
secret, spawns work (`consult_advisor`, agents), or cannot be judged from the
full text the judge sees. Any tool not listed is never eligible. An edit to a
file the owner listed is the only class left, because it can be reviewed and
reverted afterwards, and even that is delayed code execution unless the listed
paths are inert (documentation, for example).
