# Rune, F1 validation gates: gate document (#1380)

Status: **GATES DEFINED, NOTHING RUN.** This file is step F1.1 of the Rune
track (#1378): it defines the gates R1 to R9, how each is measured, and
against what. It runs nothing itself. Step F1.2 builds the harness that
produces the numbers; step F1.3 records the verdicts and the owner's
decision. The layout and the discipline follow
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

## What F1.2 must decide (recorded here when it does)

- Where the Rune crates live: a second workspace (`desktop/`) or this one.
  The decision belongs to F1.2 because the harness manifest is the first
  Rune manifest; the owner ratifies it with the F1.3 go.
- The exact `rev` pin and how it is bumped (a manual bump in the same PR
  that re-runs the gates, never a floating branch).

## Not in this document

No verdicts (F1.3 records them), no harness code (F1.2), no parity boards
(F3), no platform plans beyond R8's question (F6). The GPUI baseline
instrument exists; its release-build Mac numbers are an F1.2 run, not a
given.
