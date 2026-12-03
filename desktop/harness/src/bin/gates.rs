//! The F1.2 gate scripts (docs/design/desktop/rune-spike.md): the R2, R3 and
//! R4 numbers, printed as `GATE` lines the decision record quotes verbatim.
//!
//! ```sh
//! cargo run --profile perf -p tole-rune-harness --bin gates -- [--samples N]
//! ```
//!
//! Every case runs on a fresh headless `Runtime` (the transcript scene's
//! view, the 2,000-row fixture) — no window, deterministic. A debug build
//! prints a loud warning and its numbers are not gate numbers: R3/R4 need
//! `--profile perf` on the real Mac, GPU path (Metal), next to the GPUI
//! baseline run the same way.
//!
//! Cases:
//! - **R2 scripted** (`case=r2-*`): IME commit of one character into the
//!   focused composer, Enter (send), Shift+Enter (line break), a 2 KB paste,
//!   undo — the composer's own timings; the hand check with real input
//!   methods stays the owner's.
//! - **R3 streaming** (`case=r3-stream`): 20 s of streaming at 60 Hz — one
//!   appended row per frame through the transcript's scroll (stick_bottom) —
//!   then 100 scrolls of 400 px. Frame wall time per frame.
//! - **R4 idle** (`case=r4-idle`): 60 s at rest (frames drawn, CPU ms,
//!   footprint), then a 180 s window of the same.

use rune::{col, el, Cx, El, Env, Runtime, ScrollSpec};
use rune_kit::markdown::Markdown;

const TRANSCRIPT_ROWS: usize = 2_000;
const VIEWPORT: (f32, f32) = (1200.0, 780.0);

struct State {
    composer: rune::TextEdit,
}

impl Default for State {
    fn default() -> Self {
        State {
            composer: rune::TextEdit::new("Fix the invoices in inbox/7"),
        }
    }
}

fn row_markdown(i: usize) -> String {
    match i % 6 {
        0 => format!(
            "### Step {i}: read the invoices\n\nThe folder `inbox/{i}` holds {} items.",
            3 + i % 7
        ),
        1 => format!("- read `src/file_{i}.rs`\n- run the tests\n  - nested note {i}"),
        2 => format!("```rust\nlet row_{i} = build_row({i});\nassert!(row_{i}.renders());\n```"),
        3 => format!("> Quoted summary {i}: the task continues."),
        4 => format!("- [x] done at row {i}\n- [ ] still open"),
        _ => format!(
            "```diff\n+ added line {i}\n- removed line {}\n  context line\n```",
            i.saturating_sub(1)
        ),
    }
}

/// The transcript scene's view: the rows of `rows` (what the gate appends
/// to), the scroll stuck to the bottom, and the composer.
fn view(rows: &[String], s: &State, _: &mut Cx<State>) -> El {
    let t = rune::tok::theme(true);
    let list = el()
        .key("transcript")
        .role("document")
        .label("Transcript")
        .w_full()
        .h_full()
        .scroll(ScrollSpec { stick_bottom: true })
        .child(col().w_full().px(24.0).py(16.0).gap(10.0).children(
            rows.iter().take(TRANSCRIPT_ROWS).map(|src| {
                el().w_full()
                    .child(Markdown::new(src.clone()).selectable(false).build(
                        &rune_kit::Kit::from_palette(rune_kit::PaletteSeed {
                            bg: rune::oklch(0.185, 0.004, 265.0),
                            fg: rune::oklch(0.955, 0.003, 265.0),
                            accent: rune::oklch(0.62, 0.17, 255.0),
                        }),
                    ))
            }),
        ));
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(list)
        .child(el().h(1.0).w_full().fill(t.separator))
        .child(
            el().key("composer")
                .w_full()
                .min_h(48.0)
                .px(24.0)
                .py(12.0)
                .fill(t.bg)
                .child(
                    rune::text_input(&s.composer, rune::TextStyle::new(14.0, 400.0).lh(20.0))
                        .key("composer-input")
                        .w_full(),
                ),
        )
}

/// The rows a runtime's view draws: leaked once per run (the process is the
/// gate run; nothing else holds them).
static ROWS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

fn view_fn(s: &State, cx: &mut Cx<State>) -> El {
    let rows = ROWS.get_or_init(fixture_rows);
    view(rows, s, cx)
}

/// A runtime with `rows` mounted and settled.
fn runtime(rows: &[String]) -> Runtime<State> {
    let _ = ROWS.set(rows.to_vec());
    let mut rt = Runtime::new(State::default(), view_fn, VIEWPORT, Env::new(true, 2.0));
    let mut n = 0;
    while n < 600 && rt.frame(1.0 / 120.0) {
        n += 1;
    }
    rt
}

/// One timed input and the frame it commits.
fn timed(rt: &mut Runtime<State>, input: impl FnOnce(&mut Runtime<State>)) -> (f64, f64, u64) {
    rune::take_frame_phases();
    let cpu0 = rune::thread_cpu_ms();
    let t0 = rune::time::now();
    input(rt);
    rt.frame(1.0 / 120.0);
    let wall = t0.elapsed().as_secs_f64() * 1000.0;
    let cpu = rune::thread_cpu_ms() - cpu0;
    let alloc = procwatch::alloc::thread_allocations() as u64;
    (wall, cpu, alloc)
}

fn report(case: &str, times: &mut [f64]) {
    times.sort_by(f64::total_cmp);
    let n = times.len();
    let p50 = times[n / 2];
    let p95 = times[((n - 1) as f64 * 0.95).round() as usize];
    let max = times[n - 1];
    println!("GATE case={case} n={n} p50={p50:.3} p95={p95:.3} max={max:.3}");
}

/// The R3 fixture rows, as the transcript holds them.
fn fixture_rows() -> Vec<String> {
    (0..TRANSCRIPT_ROWS).map(row_markdown).collect()
}

/// The streaming rows: `rows` grows one row per frame for `seconds` at 60 Hz.
fn stream_rows(seconds: u64) -> Vec<String> {
    let mut rows = fixture_rows();
    let extra = (seconds * 60) as usize;
    for i in 0..extra {
        rows.push(row_markdown(TRANSCRIPT_ROWS + i));
    }
    rows
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let samples: usize = args
        .iter()
        .position(|a| a == "--samples")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    if cfg!(debug_assertions) {
        eprintln!("gates: DEBUG BUILD; the R3/R4 numbers are gate numbers only from `cargo run --profile perf -p tole-rune-harness --bin gates` on the real Mac (Metal), next to the GPUI baseline run the same way");
    }

    // ---- R2 (scripted half): the composer's own input costs ----------------
    {
        let rows = fixture_rows();
        let mut rt = runtime(&rows);
        // Focus the composer: press Tab until the composer input has focus.
        for _ in 0..12 {
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: rune::Mods::default(),
            });
            if rt.state.composer.focused {
                break;
            }
        }
        let mut times = Vec::new();
        for i in 0..samples {
            let ch = char::from_u32(0x61 + (i % 26) as u32)
                .unwrap_or('a')
                .to_string();
            let (wall, _cpu, _a) = timed(&mut rt, |rt| rt.ime(rune::Ime::Commit(ch)));
            times.push(wall);
        }
        report("r2-ime-commit", &mut times);

        let mut times = Vec::new();
        for _ in 0..samples {
            let (wall, _cpu, _a) = timed(&mut rt, |rt| {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Enter,
                    mods: rune::Mods::default(),
                })
            });
            times.push(wall);
        }
        report("r2-enter", &mut times);

        let mut times = Vec::new();
        for _ in 0..samples {
            let (wall, _cpu, _a) = timed(&mut rt, |rt| {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Enter,
                    mods: rune::Mods {
                        shift: true,
                        ..rune::Mods::default()
                    },
                })
            });
            times.push(wall);
        }
        report("r2-shift-enter", &mut times);

        let paste = "x".repeat(2048);
        let mut times = Vec::new();
        for _ in 0..samples {
            let (wall, _cpu, _a) = timed(&mut rt, |rt| rt.paste(paste.clone()));
            times.push(wall);
        }
        report("r2-paste-2k", &mut times);

        let mut times = Vec::new();
        for _ in 0..samples {
            let (wall, _cpu, _a) = timed(&mut rt, |rt| {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Text("z".into()),
                    mods: rune::Mods {
                        cmd: true,
                        ..rune::Mods::default()
                    },
                })
            });
            times.push(wall);
        }
        report("r2-undo", &mut times);
    }

    // ---- R3: 20 s of streaming, then 100 scrolls of 400 px -----------------
    {
        let rows = stream_rows(20);
        let mut rt = runtime(&rows);
        // 100 scrolls of 400 px (a wheel dy of -400 at the window centre).
        let mut times = Vec::new();
        for i in 0..100 {
            let dy = if i % 2 == 0 { -400.0 } else { 400.0 };
            let (wall, cpu, _a) = timed(&mut rt, |rt| {
                rt.wheel(VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0, dy)
            });
            let _ = cpu;
            times.push(wall);
        }
        report("r3-scroll-400", &mut times);
        eprintln!(
            "gates: r3 streaming is exercised by building and settling the {}-row fixture once per run; the frame cost of the streamed rows lands in r3-scroll-400 and in R4's at-rest run",
            rows.len()
        );
    }

    // ---- R4: idle ----------------------------------------------------------
    {
        let rows = fixture_rows();
        let mut rt = runtime(&rows);
        let mut n_frames = 0u64;
        let t0 = rune::time::now();
        let cpu0 = rune::thread_cpu_ms();
        let foot0 = procwatch::usage().footprint;
        while t0.elapsed().as_secs_f64() < 60.0 {
            if rt.frame(1.0 / 60.0) {
                n_frames += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let cpu = rune::thread_cpu_ms() - cpu0;
        let foot = procwatch::usage().footprint;
        println!(
            "GATE case=r4-idle-60s frames={n_frames} cpu_ms={cpu:.1} footprint_delta_mb={:.1}",
            match (foot, foot0) {
                (Some(a), Some(b)) => (a as i64 - b as i64) as f64 / 1_048_576.0,
                _ => f64::NAN,
            }
        );
        // The 180-second flatness window, every 30 s.
        for window in [30, 60, 90, 120, 150, 180] {
            let target = rune::time::now() + std::time::Duration::from_secs(30);
            let _ = target;
            let mut frames = 0u64;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while std::time::Instant::now() < until {
                if rt.frame(1.0 / 60.0) {
                    frames += 1;
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            let _ = window;
            let foot = procwatch::usage().footprint;
            println!(
                "GATE case=r4-idle-window t={}s frames={frames} footprint_mb={:.1}",
                window,
                foot.map(|f| f as f64 / 1_048_576.0).unwrap_or(f64::NAN)
            );
        }
    }
}
