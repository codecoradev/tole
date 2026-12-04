# Rune, F1 validation gates: gate document (#1380)

Status: **F1.3 RECORDED, GO WITH CONDITIONS PROPOSED, PENDING THE OWNER'S
CONFIRMATION; the owner directed F3 to start** (2026-12-03; see "Results
(F1.3)" at the end). This file started as step F1.1 of the Rune track
(#1378): it defines the gates R1 to R9, how each is measured, and against
what. It runs nothing itself. Step F1.2 built the harness that produces the
numbers; step F1.3 records the verdicts and the owner's decision. The
layout and the discipline follow
[react-gpuix-spike.md](react-gpuix-spike.md), the previous renderer's gate
document: every gate gets a number or a documented gap with a cost, and the
tripwires stop the track before a rewrite is paid for twice.

## Why gates again

The 2026-11-27 decision (#1372) moved the desktop to full native Rune and
froze the GPUI renderer (fixes only). The React on GPUIX decision before it
had its own gates (#1240) and its spike ended PARTIAL — the macOS half never
ran before the direction changed again. The lesson recorded there applies
twice over: a renderer is adopted on measured numbers from the machines the
product ships on, not on faith, and the hardest views (the streaming
transcript, the composer) are gated **before** any parity view is built.

## What exists already

- Rune is an allowed git source: `deny.toml` lists
  `https://github.com/anomalyco/rune` in `allow-git` (#1379); every other git
  URL stays denied. The exact revision is pinned with `rev` in the manifest
  that uses it — F1.2 decides the pin.
- A GPUI baseline instrument exists:
  `scrolling_a_2000_row_task_...` in `crates/tole-desktop/tests/render_task.rs`
  writes its per-frame cost to `render-harness/scroll-cost/scroll-cost.txt` —
  a median of 11 ms and a 95th percentile of 23 ms for 2,000 rows, in a
  **debug build with software rendering** on a 4-core virtual machine
  (docs/design/desktop/README.md). Those numbers are a smoke reference, not
  the R3 baseline: R3 requires a release build on the real Mac, both
  renderers.
- External Rune experience from this machine is recorded in the internal
  uteke doc `meldframe-rune-web-spike-continuation` (a Rune web target ran
  here: `runtime_for` with `setup`/`poll` on the host, `Instant`/`SystemTime`
  panicking on wasm32, a dev-proxy WebSocket forwarding fix). It informs
  F1.2's harness design; it is not gate evidence for the desktop target.
- The model the harness draws already exists: `tole-desktop-model` (view
  state, reducers, string table) with the sidebar slices (#1374, #1375,
  #1376, #1400), the task panel (#1401) and the task view state (#1031).

## Environment to record with every gate

| Field | Value at run time |
|---|---|
| Machine | the owner's Mac (the only target of F1; the model of the machine is recorded with the numbers) |
| OS | macOS version at run time |
| GPU path | Metal (Rune) and Metal (GPUI baseline); software rendering invalidates a run for R3/R4 |
| Rune revision | the exact `rev` pin of the harness build |
| GPUI revision | the workspace's pinned GPUI stack |
| Date | when the run happened |

## The gates

### R1 — No further fork

Nothing beyond the accepted pins; no private patch. Evidence: the harness's
`Cargo.toml` carries exactly one Rune git source with an exact `rev`, and
`deny.toml` carries exactly the one `allow-git` entry (#1379). A change to
either during F1 is itself recorded here.

### R2 — Input method on macOS (tripwire)

In the composer: Japanese kana→kanji, Chinese pinyin, Korean, the emoji
picker and dead keys; composition inline; Enter while composing belongs to
the input method; the commit arrives once; the draft survives a refused
send. Evidence: a scripted run through the harness's composer **and** a hand
check with each real input method, both recorded. The scripted half alone is
not a pass — the GPUI harness marks text through the toolkit's input handler,
which is exactly the layer a real input method bypasses.

### R3 — Frame cost of a streaming transcript (tripwire)

A real window (1200×780 logical), 2,000 rows of real Markdown and diffs,
20 seconds of streaming, then 100 scrolls of 400 px. Record p50, p95 and max
frame time for the Rune build and for the GPUI baseline on the same Mac,
same session, same events. **Bar: no frame over 20 ms at p95 on the GPU
path, and not worse than the GPUI baseline.** A software-rendered run is
invalid for R3 (the reference numbers above are software-rendered debug
numbers and prove only that the harness works).

### R4 — Idle

Zero frames in 60 seconds at rest; at most 1% CPU; memory flat over 180
seconds. Evidence: the harness at rest with a loaded transcript, sampled.

### R5 — Accessibility

The accessibility tree names and roles the sidebar, the approvals queue, the
transcript and the composer; VoiceOver reads the Approvals page. Evidence:
the harness dumps its tree (the same dump mechanism the headless mode uses
for the PNG verification), and the VoiceOver walk is a hand check recorded
as notes.

### R6 — Model text is safe before it reaches the view

Markdown renders headings, lists, tables, code and diffs; links are never
opened by the view; a hostile corpus (bidirectional and zero-width
characters, a 200,000-character row, control characters) is cleaned and
capped in `tole-desktop-model` before it reaches the view, and the
transcript shows the cap. Most of this is already model property
(`plain::printable`/`clean_text`, the caps) — the gate proves the Rune view
draws what the model gives it and adds nothing of its own. Evidence: a
hostile-corpus fixture run through the harness, plus the model's own tests.

### R7 — Text input behaviour

The composer grows with its text; selection, copy and paste work with caps;
undo works; Enter sends; Shift+Enter breaks the line; a paste over the cap
is refused with the model's message. Evidence: scripted runs through the
harness composer; the refused-send and cap rules already exist in the model
and are exercised, not re-implemented.

### R8 — Platforms

What Rune's shells offer when F1.2 runs: macOS is the verified target of the
spike; Win32, X11 and Wayland exist in Rune's tree and are not verified by
us. F1.2 records what the pinned revision actually offers. The owner answers
which OS the first users run — the answer belongs in F1.3's decision record.

### R9 — Effort and size

Binary size of the harness (Rune) against the GPUI desktop binary; cold and
warm build time of both; an estimate of the remaining work to F3 (the six
parity boards and the shell) in the shape of the GPUIX spike's effort table
(lines of view code, one number, one unit).

## Stop rule

R2 or R3 failing, a fork needed beyond R1, or an effort the owner rejects:
the track stops at F1 and the GPUI renderer carries on — frozen, not
deleted, exactly as the 2026-11-27 decision left it.

## What F1.2 had to decide (recorded)

- Where the Rune crates live: a second workspace, `desktop/` (own manifest,
  lockfile and `deny.toml`), decided 2026-12-03 (desktop-design.md section
  0.3); the F1.3 verdict below is to ratify it, once the owner confirms the
  verdict.
- The exact `rev` pin: `048528dc35f0a7499887f334330fd9704cdd8e51`
  (`desktop/harness/src/pin.rs`). A bump is its own PR that re-runs the gates,
  never a floating branch.

## Results (F1.3)

Recorded 2026-12-03 from the repository at the merge of #1425 (F2) and from
the first perf run reported in the message of #1422. Rune revision
`048528dc35f0a7499887f334330fd9704cdd8e51`.

**How far to trust the numbers.** The only record of a run on the owner's Mac
(Metal) is the message of #1422; no file in the tree holds those numbers, and
the harness prints none of the environment fields this document requires
(machine, OS, GPU path, Rune revision, date). Until it does, every number
below is **reported, not reproducible**, and none of it settles a tripwire
alone.

| Gate | Verdict | Evidence | What is missing |
|---|---|---|---|
| R1 No further fork | **Pass** | `harness/src/pin.rs` tests: every Rune line in both manifests carries the pin, `deny.toml` allows exactly the one Rune URL, `Cargo.lock` resolves `rune` to the pin; green in `Rune harness (linux, build and pin)` with `--locked` | The line-count comments disagree: the README says twelve, `desktop/deny.toml` says eleven, and the manifests hold eleven Rune URL lines (ten in `desktop/Cargo.toml`, one in `harness/Cargo.toml`). Comment fix only. |
| R2 Input method | **Open (tripwire)** | Scripted timings, five composer cases at p50 about 1.9 ms (IME commit, Enter, Shift+Enter, 2 KB paste, undo), as reported in #1422 | The script times each input and asserts nothing: not that the commit arrives once, that Enter while composing is left to the input method, or that a refused send keeps the draft. The hand check with real Japanese, Chinese and Korean input, the emoji picker and dead keys is not done. A scripted run alone is not a pass (see R2 above). |
| R3 Frame cost | **Open (tripwire); the partial number is far under the bar** | 400 px scrolls p50 1.83, p95 2.81, max 4.73 ms (bar: p95 at most 20 ms), as reported in #1422 | **The streaming half is not measured at all:** `ROWS` in `gates.rs` is a `OnceLock` that the R2 case fills with 2,000 rows, so the later `set` with the 3,200 streamed rows fails silently, and the view takes only the first 2,000; the 1,200 streamed rows are never drawn, and the `eprintln` of the gates binary saying otherwise is wrong. `r3-scroll-400` therefore times a static 2,000-row transcript. The 100 wheel events alternate -400 and +400 (net zero), not 100 scrolls one way; the time is the wall time of `Runtime::frame` on a headless runtime, and whether that includes paint and GPU work is unverified; **there is no GPUI baseline on the same Mac**, so "not worse than the GPUI baseline" is unmeasured. |
| R4 Idle | **Partial** | `frames=0` over 60 s at rest and footprint flat at 124.6 MB over 180 s (#1422) | `frames` counts the return value of `Runtime::frame`, which is Rune's *animating* flag, not "a frame was drawn" (a headless runtime builds a frame on every call): zero means nothing was animating, not that no frame was drawn, so "zero frames in 60 s" needs the redraw count of a real window. The 1% CPU criterion is not evaluated: CPU is reported as thread CPU milliseconds, not a percentage of the process (it would be cpu_ms over 60,000), and no figure is recorded. |
| R5 Accessibility | **Partial** | `--tree` dumps roles and labels; the macOS CI job greps the dump for a button role, `Tasks`, `Transcript` and `Message tole` | The gate asks for the sidebar, the approvals queue, the transcript and the composer. The harness has no Approvals page or queue (only a rail button), so that part comes with the S5 board in F3; the `Tasks` grep matches the rail button as well as the sidebar, so the sidebar is not checked on its own. The VoiceOver walk is a hand check, not done. |
| R6 Model text | **Open** | The harness code builds a hostile corpus (a bidirectional row, a 200,000-character row cut to `MAX_PREVIEW_CHARS`, a control-character row); transcript links have no handler | **The corpus cannot be reached:** `main.rs` pre-scans `--scene hostile`, but `scenes()` registers only `shell`, so Rune's `with_scene` rejects the name (`no scene "hostile"`, exit 2) and no CI step runs it; `desktop/README.md` documents the command as working. The harness also cleans text with a local copy of the rule, not `tole_desktop_model::plain`; no automated check; no table in the fixture; the cap is not shown in the transcript. |
| R7 Text input | **Open** | Timings only (R2) | The composer is a plain `TextEdit` with `min_h(48)`, not the model's composer type; no test in the harness checks that it grows, the paste cap or the refused-send message, so none of them is shown to work. |
| R8 Platforms | **Decided, not recorded** | The owner's first OS is macOS (desktop-design.md section 0.3); CI builds Linux (build only) and macOS (build, snap, tree); `desktop/deny.toml` checks the `aarch64-apple-darwin` graph | What the pinned revision offers on Win32, X11 and Wayland is not recorded (F6). |
| R9 Effort and size | **Estimate only** | GPUI view code today, non-test lines, **not counting the render-harness scene files** (`ui/harness*.rs` and the `scenes*.rs` files, 2,232 more lines, which are not part of any committed build): home 149, task 1,523, approvals 1,127, automations 754, skills and tools 596, shell 1,147; total 5,296, plus 499 for the toolkit adapter that has no Rune counterpart. The state and reducers (`tole-desktop-model`, about 10,400 lines) are reused unchanged. | Binary size and cold and warm build time were not measured. The Rune side today is the rail, a static outline sidebar, a 2,000-row transcript and a composer (about 360 lines in `main.rs`): **none of the six boards exists, and the shell has no header, status line or notice.** The 5,296 lines are the GPUI count and the reference for the effort, not a measured Rune figure. |

**Verdict proposed by this record: go with conditions.** What the owner
decided on 2026-12-03 is narrower: to start F3 now (desktop-design.md
section 0.4). The verdict and the seven conditions below are this record's
proposal, pending the owner's confirmation on the pull request that carries
this text. The stop rule above is the gate
document's own and stays in force: if R2 or R3 fails on the owner's Mac, the
track stops and the GPUI renderer carries on. The conditions, each its own
piece of work:

1. **R3 on the Mac, both renderers:** the gates binary prints the
   environment fields, runs the streaming half frame by frame (this needs
   both the `OnceLock` and the `take(TRANSCRIPT_ROWS)` cap of the view
   fixed, or the streamed rows stay undrawn), counts real redraws for R4,
   scrolls 100 times one way, and the GPUI baseline runs the same session in
   a release build. The owner runs it.
2. **R2 on the Mac:** the scripted half asserts the three behaviours it only
   times today, and the owner records the hand check with each real input
   method.
3. **R5 VoiceOver walk** on the Approvals page, once S5 exists in Rune.
4. **R6 and R7:** the `hostile` scene is registered so the corpus runs, and
   a CI step runs it; the harness uses `tole_desktop_model::plain` and the
   model's composer type, with tests, before the composer of S3 is built on
   it.
5. **R4 CPU** as a percentage, **R8** per-platform record and **R9** sizes
   and build times, recorded with the next Mac run.
6. **A guard for `desktop/`:** `scripts/desktop-check.sh` reads only the two
   desktop crates of the main workspace and `scripts/arch-check.sh` reads the
   main workspace, so neither runs the 500-line file cap, the 50,000-line
   crate cap or the crate-kind check on `desktop/`. F3 adds many files, so
   the guard is extended before the first F3 module lands, or each F3 PR
   states the line counts by hand until it is. **Built:**
   `scripts/arch-check.sh desktop` (`scripts/arch-desktop.py`) runs the kind
   check, the toolkit placement (the Rune crates count as toolkit) and both
   caps on `desktop/` with no allow-list; the linux job of the Rune workflow
   calls it before the build.
7. **Threat-model rows before the first Rune view merges:** desktop-design.md
   section 0.2 requires four rows to be written before it: the git supply
   chain of Rune, a native GPU renderer, model text drawn by the framework,
   and the per-launch credential in a Rune process. `docs/threat-model.md`
   has no Rune row today, so the first F3 pull request (the shell) waits for
   them.

Housekeeping found while recording this, not blocking: the header of
`desktop/harness/src/main.rs` still names `--gate frame` and `--gate idle`,
which the `gates` binary replaced.

## Not in this document

No harness code (F1.2), no parity boards (F3), no platform plans beyond
R8's question (F6). The release-build Mac numbers of the GPUI baseline are
condition 1 above, not a given.
