# tole — Performance Record (E9)

Threshold benchmarks, CI-enforced (`perf_threshold` and `perf_replay` test
binaries). These are **regression gates**, not microbenchmarks: generous
budgets that fail when the harness itself regresses. Provider latency is
excluded (MockProvider — no network); what is measured is the harness's own
durability tax.

## Budgets (2026-09-28, v0.3.0-era baseline)

| Scenario | Budget | What it covers |
|---|---|---|
| Text-only turn (1 prompt → 1 final) | < 2,000 ms | one full state-machine cycle + JSONL commits |
| 10-call tool chain | < 2,000 ms | 10 × the full intent→effect→settle sandwich, each with its own durable commit |
| Session replay (open, ~50+ entries) | < 2,000 ms | crash-resume replay cost — decides whether long sessions stay practical |
| Long-session replay (open of ~1,000 and ~3,000 entries, unoptimized) | < 5,000 ms | `perf_replay` (#1019): opening a log built by the real turn loop; the default run also checks that the cost grows linearly (see "Long-session replay") |

Observed headroom on the dev laptop (M-series, release mode): all three
scenarios complete in **< 50 ms** — the budgets are ~40× above observed,
so a failure means a real regression (e.g. an accidental O(n²) on the
transcript path), never machine noise.

## Automation ledger (#578, 2026-11-11)

| Scenario | Budget | What it covers |
|---|---|---|
| Fold of a 100k-record ledger (10k `job` + 30k × `fire`/`done`/`delivery`) | < 30,000 ms | opening the append-only automation log — the cost every `tole cron tick` pays |
| `ready(now)` over 10k jobs | < 2,000 ms | computing what is due, including the catch-up spans |

Observed on the dev container (Linux x86_64): fold **~1.2–1.4 s** in the
unoptimized test build that CI runs, **~220 ms** in release (≈2.2 µs per
record; 200k records ≈ 510 ms, so linear); `ready` over 10k jobs **~16 ms**
unoptimized, **~6–8 ms** release. The fold budget is ~20× the unoptimized
observation: it exists to catch complexity regressions (an O(n²) fold of
100k records would take minutes), not to race.

## Long-session replay (#1019, 2026-11-26)

Opening a session folds its whole JSONL log into memory
(`JsonlStorage::open`), and the first turn after a resume scans the entries
once more (taint seeding, the denial check). The question of #1019 is whether
that cost, which grows with the age of a session, needs a checkpoint entry.
`crates/tole-core/tests/perf_replay.rs` measures it: it builds sessions through
the real turn loop and JSONL writer (`MockProvider`, no network), then times the
writable `open`, the read-only `open_ro` (listings, status) and one text-only
turn on the reopened session (`first turn`, run with a `TaintTracker` set, as
real hosts do). The numbers below come from it.

Fixtures (deterministic; the same file every run):

- one fixture turn is 26 entries: a user message, 12 tool calls (an `intent`
  and a `tool_result` each) and a final answer; 20,000 entries are about 770
  such turns and 100,000 about 3,850;
- `small`: every tool result is about 200 bytes, so the cost per entry shows
  alone;
- `mixed`: 60% of the results about 200 B, 30% 4 KiB, 10% 32 KiB (a file read or
  a command log), 1.5 KiB final answers, and two image references on the user
  message of every fifth turn (a reference is a path, a size and a hash in the
  log, never the blob).

Machine: Intel Xeon @ 2.1 GHz, 4 cores (`nproc` 4), Linux 6.18 x86_64, rustc
1.97.0, `cargo test --release` (opt-level 3, thin LTO). The files are in the
page cache (a fixture is read right after it was written or used before), the
disk is a virtual `/dev/vda`. Another build ran on the same machine during the
runs (load average about 2), so the figures carry about +-30% noise. Each
`open` and `open_ro` cell is the range of ten runs, each the median of 3 to 5
opens. The `first turn` and `RSS` cells are three runs with one profile and one
size per process and the fixture built by an earlier process (the only way the
`RSS` column is valid: earlier builds and opens of the same process leave heap
behind that a later open reuses, and the test prints `n/a` for such rows).
`RSS` is the `VmRSS` growth of that process around one open, with the storage
kept alive. `first turn` is a single sample per run and includes an fdatasync,
so it has a floor of about 5 ms and a size dependence below that is not visible.

| Profile | Entries | Log | open | open_ro | first turn | RSS |
|---|---|---|---|---|---|---|
| small | 1,014 | 0.5 MiB | 3.9-5.7 ms | 3.3-5.3 ms | 5.5-6.1 ms | 2 MiB |
| small | 5,018 | 2.4 MiB | 19-32 ms | 17-30 ms | 5.6-6.2 ms | 10 MiB |
| small | 20,020 | 9.6 MiB | 73-136 ms | 71-109 ms | 8.9-12.5 ms | 36-37 MiB |
| small | 100,022 | 48.6 MiB | 368-525 ms | 367-556 ms | 18.9-19.6 ms | 179 MiB |
| mixed | 1,014 | 2.8 MiB | 7.0-11.2 ms | 6.2-10.3 ms | 4.9-6.5 ms | 5 MiB |
| mixed | 5,018 | 13.2 MiB | 34-53 ms | 33-50 ms | 5.7-6.2 ms | 20 MiB |
| mixed | 20,020 | 51.1 MiB | 129-159 ms | 122-203 ms | 8.2-17.2 ms | 76 MiB |
| mixed | 100,022 | 261.7 MiB | 662-859 ms | 632-778 ms | 19.6-20.5 ms | 381 MiB |

Reading the table:

- Replay is linear. From 5k to 100k entries (20 times) the median `open` grows
  19 to 20 times. It costs 3.7 to 6.8 us per entry for `small` entries and 6.4
  to 11 us per entry for `mixed` (at 100k: 3.7 to 5.3 and 6.6 to 8.6 us; the
  spread is mostly the +-30% noise, the small sizes carry the highest per-entry
  figures), which is about 3 ns per byte of log at 100k `mixed` (roughly 350
  MB/s of JSON parsed). A log line is parsed once into `serde_json::Value`s;
  nothing in `open` is quadratic. `open_ro` costs the same as `open` (the lock
  and the torn-tail check are not the cost).
- The first turn (on a copy of the log, flushed first) sits on a floor of about
  5 to 6 ms, its own durable commits, up to 5,000 entries. Above that a growth
  shows: 8 to 17 ms at 20,000 entries and 19 to 20 ms at 100,000 (about 0.14 us
  per entry over the floor), the same for both profiles. It appeared when the `TaintTracker` was
  set (without one `seed_taint` returns at once and the column was flat), so it
  is consistent with the scan of the transcript before the first provider call.
  It is not broken down further. The stop-gate scan and the host's assemble
  work (config, tool roster, MCP servers) are not part of this column.
- Memory grows with the log: about 1.8 KiB per `small` entry (the entry, its
  `Value` tree, the id index) and about 3.9 KiB per `mixed` entry, which is
  about 1.5 times the size of the log file (it holds the strings and the
  tree). 100,000 entries hold 180 MiB (`small`) to 380 MiB (`mixed`) in the
  process.
- The unoptimized build that CI runs is about 6 times slower (`small`: 1,014
  entries 24 to 30 ms, 3,016 entries 71 to 83 ms, about 24 us per entry), which
  is the default run of the test: it builds the two `small` sizes in about 4 s,
  asserts `open` under 5,000 ms (60 times the observation) and, when the
  smaller open takes 20 ms or more, that the cost grows by at most 3 times the
  growth of the log in bytes. An O(n^2) replay fails it; machine noise does not.

Run it yourself. The large sizes are opt-in. Building 100k entries takes one
to two minutes per profile, so `TOLE_REPLAY_DIR` keeps the fixtures and reuses
them (a fixture is trusted by its name, which carries a generator version).
Build them once, then run one profile and one size per process for a valid
`RSS` column:

```text
export TOLE_REPLAY_DIR=/path/to/scratch
TOLE_REPLAY_SIZES=1000,5000,20000,100000 TOLE_REPLAY_PROFILES=small,mixed \
  cargo test -p tole-core --release --test perf_replay -- --nocapture   # builds
TOLE_REPLAY_SIZES=100000 TOLE_REPLAY_PROFILES=mixed \
  cargo test -p tole-core --release --test perf_replay -- --nocapture   # measures
```

Re-measure (2026-11-28, `develop` at 9dc6caf, same test, same machine class
and method as above; 4-core Linux x86_64 container, rustc 1.97.0,
`cargo test --release`, load average 2 to 3 from other work on the host). The
fixtures were built once, then each cell is three separate processes (one
profile and one size each, so `RSS` is valid): the range of the three medians
of 3 opens. Since the first recorded run nothing changed under `session/` or in
`JsonlStorage::open`; the secrets redaction on the commit path did change, so
read the `first turn` column (which commits) with that in mind.

| Profile | Entries | open | open_ro | first turn | RSS |
|---|---|---|---|---|---|
| small | 1,014 | 3.6-5.7 ms | 3.1-5.2 ms | 5.0-5.2 ms | 2 MiB |
| small | 5,018 | 19-22 ms | 16-18 ms | 4.6-5.3 ms | 10 MiB |
| small | 20,020 | 77-83 ms | 69-80 ms | 7.3-7.4 ms (one 67 ms outlier) | 36-37 MiB |
| small | 100,022 | 379-442 ms | 361-383 ms | 17.7-18.7 ms | 179 MiB |
| mixed | 1,014 | 6.5-7.6 ms | 5.6-6.7 ms | 5.4-5.7 ms | 5 MiB |
| mixed | 5,018 | 33-42 ms | 27-36 ms | 5.2-6.3 ms | 20 MiB |
| mixed | 20,020 | 139-152 ms | 132-152 ms | 9.0-13.9 ms | 76 MiB |
| mixed | 100,022 | 625-687 ms | 640-696 ms | 19.2-23.8 ms | 381 MiB |

Every cell sits inside, or within 20% of, the table above (two runs are
recorded here), and `RSS` is identical. The `first turn` cells are single
samples that include an fdatasync, with a floor of about 5 ms, so their spread
says little. The growth stays linear: from 5k to 100k entries (19.9 times) `open`
grows 16 to 20 times (`small` about 20, `mixed` about 17).

Cold page cache (one size, one disk): the
page cache was dropped (`echo 3 > /proc/sys/vm/drop_caches`) before each of two
runs on the 262 MiB `mixed` fixture of 100,022 entries, with
`TOLE_REPLAY_REPS=1` (the test reports the median of `TOLE_REPLAY_REPS` opens,
default 3, which would hide a cold first open; with 1 the reported `open` is the
cold one); the first `open` took
**1,064 and 1,210 ms** against about 650 ms warm, so reading the file from
this virtual disk adds about 0.4 to 0.5 s (roughly 500 to 600 MB/s); `open_ro`, run
right after, was warm again (701 and 711 ms).

**Decision (2026-11-28, delegated by the owner: "confirm no checkpoint if the
measurements support it"). No checkpoint is built, and none is designed.** The
measurements support it. A 20,000-entry session (about 770 twelve-call turns)
opens in about 0.1 to 0.15 s with 36 to 76 MiB of memory. 100,000 entries (a
262 MiB log with large tool outputs, about 3,850 turns) open in under 0.9 s
warm in both runs (0.63 to 0.69 s in the latest) and about 1.1 to 1.2 s from a
cold cache, linearly, with a first turn of 18 to 24 ms at 100k entries (about 13
to 19 ms over the 5 ms floor). The 2 s budget of the first table was set
for 50 entries and is met by 2,000 times as many entries, warm or cold. If a session grows
without bound the first limit is memory (about
2 to 4 KiB per entry, 380 MiB at 100k `mixed` entries), not time; a checkpoint
that only saved the parse would not lower it, because the provider is still fed
from the entries, so a checkpoint is the wrong tool for that limit too. A
checkpoint would also add a second source of truth to a log whose rule is that
the entries are the truth.

**Reopen this decision on a measurement or a report with numbers that meets any
of these** (a bare impression of slowness is not one; ask for the figures):

1. `JsonlStorage::open` takes **over 1 s with a warm cache** on a supported
   host (here, extrapolated linearly because sizes above 100k were not measured:
   about 125,000 `mixed` entries, about 330 MiB, or about 220,000 `small`
   entries, about 107 MiB), or **over 2 s from a cold cache** (the 2 s budget
   above; here about 165,000 to 190,000 `mixed` entries, same extrapolation), or
   a user reports a slow resume with the session's entry count and file size.
2. The process that holds the sessions (a `tole serve` with several long
   sessions open at once, or one very long session) grows **past 1 GiB RSS**
   because of replayed entries (here: about 270,000 `mixed` entries in one
   session). That is a memory question first; the answer may be a lazy or
   bounded fold, not a checkpoint.
3. Real sessions turn out to have a very different entry mix from the fixtures
   (for instance a mean entry, file bytes over entries, above 8 KiB, about 3 times
   the 2.7 KiB of the `mixed` fixture). Re-run `perf_replay` with a
   profile that matches before deciding.

If a trigger fires, write the design note #1019 describes: an append-only
checkpoint entry that carries the folded state (the rule "never mutate or delete
entries" holds; `ledger_checkpoint` of the skill ledger is an existing precedent
for a checkpoint record), with a verifier that refolds from the full log. The
size report of #1020 (`tole sessions` and `tole doctor`, step 2 of the retention
note; it is built in its own change and this decision does not depend on it)
shows the number of files, the total, the largest and the oldest, so it is the
way to see the size of the largest session on a host before any of this is
needed; it prints no entry count.

Not measured: a slow disk other than this virtual one (the cold figure above is one
size on one disk); macOS, ARM and Android hosts; sizes over 100,000 entries;
real sessions' usage rows (one more line per provider step, the mock provider
reports none; same parse path); compaction entries (they do not shorten the
replay, entries are never dropped); the stop-gate scan and the host's assemble
work before a resumed turn; the per-request cost of building and redacting the
provider body from a long history (#908), which a real provider pays at every
step and `MockProvider` does not; `tole serve` holding many long sessions at
once; the `compact` and `fork` paths.

## Secret redaction (#681, 2026-11-14)

`SecretSet::redact` is a byte scan over every needle form of every known
value. #681 added the embedded-base64, hex and `\/` / `\uXXXX` forms (up to 24
needles per value, was 8) and a second scan for text that holds an invisible
character. Measured with `cargo test -p tole-core --release --lib
secrets::tests::throughput -- --ignored --nocapture` (5 secrets, mixed
source-like text, Linux x86_64):

| Text | Before | After |
|---|---|---|
| 4 KiB | 480 MB/s | 350 MB/s |
| 64 KiB | 659 MB/s | 346 MB/s |
| 1 MiB | 664 MB/s | 346 MB/s |

A set with no secrets stays a borrowed no-op, and text without invisible
characters is scanned once (ASCII text is not decoded for the check). The
unit test `a_large_text_with_invisible_characters_is_still_linear` redacts
4 MiB that carries one in every line, as a guard against a quadratic path.

## Release perf budget (#921)

A CI gate on the release binary, separate from the threshold tests above:
cold start, idle RSS, active-session RSS, per-turn overhead and binary size
(#991), measured with
the real `tole` and a mock provider, against the ceilings in
`bench/budget.toml` (ratchet-only-downward). See `bench/README.md`.

### Cold start distribution (#1515, 2026-12-23)

Read from the job logs of the last 200 Perf budget runs (2026-12-09 to
2026-12-23); each value is one run's median of 15 spawns:

| Platform | Runs | Min | Median | p90 | Second highest | Highest | Ceiling |
|---|---:|---:|---:|---:|---:|---:|---:|
| x86_64 | 200 | 2.29 ms | 2.38 ms | 3.54 ms | 3.70 ms | 3.70 ms | 14 ms |
| aarch64 | 200 | 2.27 ms | 2.49 ms | 3.63 ms | 3.70 ms | 11.00 ms | 11 ms |

The 11.00 ms run (50183707605) is the only outlier: a re-run of the same commit
gave 3.64 ms, and the per-turn and RSS figures of the failed job were normal. It
was a short slowdown of the runner during the one burst of spawns, not a
regression; its origin on the runner is not known. Since #1515 the metric is
the median of three burst medians spread over the job; the ceilings are
unchanged. Details in `bench/README.md`, "Cold start: three bursts".

First local runs of the new harness (`develop` at 6be7544e, tole 0.14.0
release build, 4-core Intel Xeon @ 2.1 GHz container, load average 2.2 to 2.6
from other work): 4.10, 4.14 and 4.10 ms. In the second run one burst read
6.94 ms between two of 4.09 and 4.14 ms and did not move the result.

## Request size (#1555, 2026-12-27)

What tole itself puts into the first request of a default `tole run`, read from
the request a loopback provider received (`tests/assemble_golden.rs`, the
`MEASURED` lines with `--nocapture`). Tokens are bytes divided by 4, an estimate:
no tokenizer was run.

| Part | Bytes | About |
|---|---:|---:|
| Tool definitions, 25 tools | 15,811 | 3,950 tokens |
| Default prompt (the rules), without the line naming folder and date | 562 | 140 tokens |
| Skill list: head, only when a skill is found | 71 | 18 tokens |
| Skill list: each skill | 8 + name + description | 34 tokens at a 120-byte description |
| `load_skill` definition, only when a skill is found | 277 | 69 tokens |

- The definitions are the largest part, so they have the ceiling (16,000 bytes,
  same test file). The five largest are `discuss` 1,469, `delegate` 1,212,
  `cron_create` 1,136, `read_file` 1,089 and `search_history` 966.
- A skill costs its line, never its body, until `load_skill` reads it. Ten
  skills with 120-byte descriptions add 1,350 bytes for the lines. A long
  description is paid on every request, so keep it to one sentence;
  `TOLE_SKILL_INDEX=uteke` lists only the pinned and recalled skills.
- Not in the table: `gh`, `uteke_*` and `cora_search`, which exist only on some
  machines, connected MCP servers, a profile's persona and the message itself.
- The "about 10k tokens" of the owner's benchmark in #1555 was not reproduced;
  its skill list and tokenizer are not known.

## Install and first run (#921 B, 2026-12-23)

`scripts/first_run_timing.py` times two phases apart: `install` (first install
command to `tole --version` answering) and `first turn` (from there to the end
of one successful `tole run` with the three README variables, no config file,
one `read_file` call, against the local mock provider of `bench/run.py`; it also
sets `TOLE_STREAM=0`, because the mock does not stream).

| Channel | Runs | Install | First turn | Total |
|---|---:|---:|---:|---:|
| `cargo install tole-cli --locked` (crates.io) | 1 | 585.0 s | 0.09 s | 585.1 s |
| GitHub release archive, checksum verified | 3 | 1.6 to 1.9 s | 0.05 to 0.09 s | 1.7 to 2.0 s |

Conditions: tole 0.14.0; a new Ubuntu 24.04 container per run (x86_64, 4 vCPU
Intel Xeon @ 2.1 GHz, 16 GB RAM) with an empty `HOME` and `CARGO_HOME`. The
machine was shared: load average about 3 at the start of every run and about 5
at the end of the cargo run, which was also held to two build jobs
(`CARGO_BUILD_JOBS=2`). Read 585 s as a slow case; an idle machine with
four jobs was not measured. The network is a data-centre link behind a proxy.

Not in these numbers: installing the prerequisites (curl, tar and CA
certificates; for `cargo` a Rust 1.97.0 toolchain and a C linker, already in the
image), a person reading and typing, getting a provider key, and a real model's
latency. The target of #921 is 10 minutes including provider setup: the archive
leaves almost all of it to the person, the cargo run above leaves 15 seconds, so
on a machine like this one that channel does not meet it once a person sets up
the provider.

Acceptance criteria of #921:

| Criterion | State |
|---|---|
| AC1 budget file, AC2 harness on both architectures, AC3 gate, AC6 report template | in place (`bench/`, `perf-budget.yml`); attaching the table to a release is still a manual step |
| AC4 single-command install on a clean environment | met on x86_64 Linux for `cargo install` (README, "Install"). The release archive installs cleanly too but takes several commands (`docs/vps-without-docker.md`), so it does not meet it. Not run on aarch64 |
| AC5 time to first success recorded | partly: x86_64 with a mock provider, above. Not run: aarch64, a real provider, and the provider setup by a person |

Repeat it in a fresh container (Python 3.11+, curl, tar; it runs in no CI job):

```bash
python3 scripts/first_run_timing.py --channel release --version 0.14.0
python3 scripts/first_run_timing.py --channel cargo
```

## Method

- `crates/tole-core/tests/perf_threshold.rs` — deterministic, no timing
  flakiness mitigation needed at the 40× margin (the ledger fold gate keeps
  ~20× over the unoptimized build; see above).
- `crates/tole-core/tests/perf_replay.rs` — long-session replay (#1019): the
  fixtures come from the real turn loop, the default run is small and the large
  sizes are opt-in through `TOLE_REPLAY_*` (see "Long-session replay").
- If a budget must move, change it HERE and in the test in the same PR,
  with the measurement that justifies it.

## Fuzz-lite (E9: "panic-free on bad input")

`crates/tole-core/tests/fuzz_lite.rs` — deterministic LCG-seeded corpus
(no rand dep; same corpus every CI run):

- **400 hostile inputs × 5 tools** (read/edit/delete/git/run_command):
  path traversals, control chars, bidi/zero-width, flag-injection
  (`--upload-pack`, `--exec`), shell metacharacters, 300-char blobs —
  every call must settle Ok/Err, never panic.
- **600 fuzzed argv shapes** through `check_destructive_argv`: teardown
  payloads (`dd`, `mkfs`, `shutdown`, …) must never pass.
- **Truncation invariants**: a 40 MiB child stream comes back capped at
  32 MiB **with the marked suffix** — a bounded view is always visibly
  bounded.

## Cross-build CI

`aarch64-linux-android` (ubuntu + NDK) compile-checks per PR (`cross-compile`
job) since #82. The `aarch64-apple-ios` (macos-14) check is commented out in
`ci.yml` until an Apple runner is available to this repository.

## Binary size and dependencies

Reported, not gated. Release build of `tole` (`cargo build --release -p
tole-cli`, Linux x86_64), unique crates from `cargo tree -e normal --prefix
none | sort -u | wc -l`.

| Build (2026-11-13) | `tole` bytes | tole-cli crates | tole-core crates (`--no-default-features`) |
|---|---|---|---|
| develop before #625 | 18,184,632 | 264 | 58 |
| #625, without `web-builtin` | 18,185,208 | 264 | 58 |
| #625, default (`web-builtin`) | 19,482,712 (+1,297,504, +7.1%) | 299 (30 distinct new crates; 4 build-time proc-macros) | 58 |

The crate counts were measured again after develop moved on (the #588
discussion ledger landed) and did not change. The `web-builtin` delta is
nginjen-lite and its `scraper` HTML stack
(html5ever, cssparser, selectors, phf, string_cache, tendril and helpers).
A slim build turns it off with `--no-default-features --features
shell-tools,mcp,mcp-http,tui`.

Container image (#1015): the nightly index of `ghcr.io/codecoradev/tole` measured
through the registry API on 2026-12-02 — 68.8 MB (amd64) and 68.4 MB (arm64)
compressed layer bytes; a local arm64 build of the committed `Dockerfile` the
same day was 216 MB unpacked.

Re-measured on 2026-11-19 at 70cffd7 with the exact release command (`cargo
build --release -p tole-cli`, profile `strip = true`, thin LTO, 1 codegen
unit), on one machine (x86_64 Linux, 4 cores): 23,776,128 bytes stripped
(34,482,104 unstripped; the `strip` step in `release.yml` is a no-op after
cargo's own). The table above lists 19,482,712 bytes for the same command six
days earlier, so the binary grew about 4.3 MB (+22%); the cause is
attributed in [binary-size.md](perf/binary-size.md): not one regression but
three separable steps (the HTTP MCP client +3.3 MB, the secret detector's
`regex` stack +1.6 MB, the built-in web tools +1.3 MB) and first-party code
spread over hundreds of commits. The old "~9 MB" in the `Cargo.toml` comment
(#482) was stale and is replaced.
`--no-default-features`: 10,180,024 bytes. Compressed, the local default build
is 9.8 MB as tar.gz, while the published v0.11.0 Linux x86_64 asset is
8,398,403 bytes; the difference is explained in
[binary-size.md](perf/binary-size.md) (the published asset is the 2026-11-14
code). Variants tried: `lto = "fat"` 21,543,544 bytes (-9.4%,
build 3m52s to 8m32s); `opt-level = "s"` 18,276,776 bytes (-23%), whose
runtime cost was measured on 2026-11-28 and is not small, see below. `cargo
bloat --crates`
figures cover the `.text` section only (17.1 MiB of the 22.7 MiB binary; the
rest is rodata and other sections): std 2.9 MiB, tole_cli 2.6, rmcp 2.2,
tole_core 2.1, serde_core 1.0, tole 0.9, tokio 0.5, serde_json 0.4, rustls 0.4.

**Decision (2026-11-28, delegated by the owner on #991).** The size is now
gated and the profile is unchanged.

- Gate: `bench/budget.toml` has `binary_size_mib` per platform (see "Release
  perf budget (#921)"): ceiling 26 MiB on x86_64 (baseline 23.49 MiB = 24,628,832
  bytes at 9dc6caf, x1.11) and 22.5 MiB on aarch64 (an estimate, see the file).
  That leaves 2.5 MiB, about 5 to 12 weeks of first-party growth at the November
  rate (0.2 to 0.5 MiB a week): a step like the HTTP MCP client (3.2 MiB) fails
  the job in one go, the regex stack (1.5 MiB) and the web tools (1.25 MiB) would
  pass alone and trip it together. Ordinary growth will reach the ceiling too, so
  it is re-baselined on purpose at each release by the maintainer who cuts it
  (lowered to measured x1.11, or raised with the `perf-budget-raise` label after
  reading what the growth bought); it is not raised by reflex.
- Profile: `opt-level = 3`, thin LTO, `panic = "unwind"` stay. `opt-level =
  "s"` is -5.5 MB (-22.7%) but costs on the paths that are CPU-bound rather
  than provider-bound (release build, same machine, interleaved, three runs per
  variant, one process per cell): opening a 20,020-entry `mixed` session
  (`perf_replay`) 135 to 151 ms with `opt-level = 3` against 179 to 182 ms with
  `"s"` (+25 to +30%), the 100,022-entry one 653 to 887 against 741 to 941 ms
  (+10 to +15%, within the noise of the shared machine), and `SecretSet::redact`
  of a 4 KiB text 2,756 to 3,150 MB/s against 1,389 to 2,376 MB/s (25 to 55%
  slower); 64 KiB and 1 MiB texts did not differ beyond the noise. A size win of
  23% bought with up to 30% on session open and on every redaction of a short
  tool result is not taken. `lto = "fat"` is the one lever that does not cost
  runtime (the mock harness reads per-turn 4.65 against 4.84 ms and 1.6 MB less
  idle RSS) and saves 2.2 MB (-9%), but it doubles to triples the release build
  (3m52s to 8m32s) in the release matrix, the `Perf budget` jobs and the CI
  release job, so it is left to the owner as the first lever if distribution
  size starts to matter; `panic = "abort"` stays off (see the `Cargo.toml`
  comment).
- Not done here: the `regex` stack of `uteke-privacy` (-1.46 MB with
  `regex-lite`, -0.78 MB with trimmed features) cannot be changed from this
  repository; it is a request to the `uteke-privacy` owner, who has to judge the
  ASCII-only classes of a secret detector.

Growth attributed with measured sizes (2026-11-26): see [binary-size.md](perf/binary-size.md).
