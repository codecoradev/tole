//! R3 for the real task page (WP-S3): the cost of a 2,000-row transcript that
//! is streaming, drawn by `tole-rune-ui`'s task page and not by a stand-in
//! view, measured the way `gates` measures its R3 case.
//!
//! ```sh
//! cargo run --profile perf -p tole-rune-harness --bin task_r3 -- [--seconds N]
//! ```
//!
//! A running task of 2,000 rows (1,000 prompts and answers) is shown; for
//! `--seconds` (20 by default) one row is appended per frame at 60 Hz, the list
//! following the end as it grows; then 100 scrolls of 400 px, back and forth.
//! Printed as `GATE` lines in the format of `gates`: wall time of the input and
//! its frame in milliseconds (p50, p95, max) and the thread's CPU time for the
//! same frames. No window and no GPU: it is the cost of the view, the layout and
//! the page's own rules, deterministic. A debug build prints a loud warning and
//! its numbers are not gate numbers: the gate is the owner's, on the real Mac
//! with `--profile perf`, next to the GPUI baseline run the same way.

use rune::{Env, Runtime};
use tole_desktop_model::task::{TaskEvent, UserKind};
use tole_desktop_model::ShellState;
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::task::fixtures::long;
use tole_rune_ui::{shell, Host, ShellModel};

const ID: &str = "r3";
const VIEWPORT: (f32, f32) = (1200.0, 780.0);
const PAIRS: usize = 1_000;

struct App {
    shell: ShellModel,
}

impl Host for App {
    fn shell(&self) -> &ShellModel {
        &self.shell
    }

    fn shell_mut(&mut self) -> &mut ShellModel {
        &mut self.shell
    }
}

fn view(app: &App, _: &mut rune::Cx<App>) -> rune::El {
    shell::shell::<App>(&app.shell)
}

/// The task page of a running 2,000-row task, settled.
fn runtime() -> Runtime<App> {
    let mut shell = sampled(ShellState::placeholder());
    let sim = long(PAIRS).busy(true).sim(false);
    shell.task.preview(vec![(ID.to_owned(), sim)], Some(ID));
    let mut rt = Runtime::new(App { shell }, view, VIEWPORT, Env::new(true, 2.0));
    let mut n = 0;
    while n < 600 && rt.frame(1.0 / 120.0) {
        n += 1;
    }
    rt
}

/// The row that streaming appends at step `i`: prompts and answers by turns.
fn next_row(i: u64) -> TaskEvent {
    let seq = 1_000_000 + i;
    if i.is_multiple_of(2) {
        TaskEvent::UserMessage {
            seq,
            text: format!("Streamed question {i}: what is in file {i}?"),
            images: 0,
            kind: UserKind::Prompt,
        }
    } else {
        TaskEvent::AnswerEntry {
            seq,
            text: format!("File {i} says **hello**.\n\n- first point\n- second point"),
        }
    }
}

/// One timed input and the frame it commits: wall and thread CPU, milliseconds.
fn timed(rt: &mut Runtime<App>, input: impl FnOnce(&mut Runtime<App>)) -> (f64, f64) {
    rune::take_frame_phases();
    let cpu0 = rune::thread_cpu_ms();
    let t0 = rune::time::now();
    input(rt);
    rt.frame(1.0 / 60.0);
    let wall = t0.elapsed().as_secs_f64() * 1000.0;
    let cpu = rune::thread_cpu_ms() - cpu0;
    (wall, cpu)
}

/// The `GATE` line of a case. No samples (`--seconds 0` streams nothing) is
/// said as such, never a percentile of nothing.
fn summary(case: &str, times: &mut [f64]) -> String {
    let n = times.len();
    if n == 0 {
        return format!("GATE case={case} n=0 no samples");
    }
    times.sort_by(f64::total_cmp);
    let p50 = times[n / 2];
    let p95 = times[((n - 1) as f64 * 0.95).round() as usize];
    let max = times[n - 1];
    format!("GATE case={case} n={n} p50={p50:.3} p95={p95:.3} max={max:.3}")
}

fn report(case: &str, times: &mut [f64]) {
    println!("{}", summary(case, times));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seconds: u64 = args
        .iter()
        .position(|a| a == "--seconds")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    if cfg!(debug_assertions) {
        eprintln!("task_r3: DEBUG BUILD; these numbers are not gate numbers. The gate is `cargo run --profile perf -p tole-rune-harness --bin task_r3` on the real Mac (Metal), next to the GPUI baseline run the same way");
    }
    let mut rt = runtime();
    let rows = rt.elements().len();
    println!(
        "task_r3: settled, {rows} elements for a task of {} rows",
        PAIRS * 2
    );

    let (mut wall, mut cpu) = (Vec::new(), Vec::new());
    for i in 0..seconds * 60 {
        let (w, c) = timed(&mut rt, |rt| {
            let task = &mut rt.state.shell.task;
            if let Some(sim) = task.sim_mut(ID) {
                sim.feed([next_row(i)]);
            }
            task.refresh(ID);
            rt.invalidate();
        });
        wall.push(w);
        cpu.push(c);
    }
    let view = rt.state.shell.task.view(ID).map(|v| v.total_rows);
    println!(
        "task_r3: {} rows after streaming, list following the end: {}",
        view.unwrap_or(0),
        rt.state.shell.task.following(ID)
    );
    report("task-r3-stream-wall", &mut wall);
    report("task-r3-stream-cpu", &mut cpu);

    let (mut wall, mut cpu) = (Vec::new(), Vec::new());
    for i in 0..100 {
        let dy = if i % 2 == 0 { -400.0 } else { 400.0 };
        let (w, c) = timed(&mut rt, |rt| {
            rt.wheel(VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0, dy);
        });
        wall.push(w);
        cpu.push(c);
    }
    report("task-r3-scroll-400-wall", &mut wall);
    report("task-r3-scroll-400-cpu", &mut cpu);
}

#[cfg(test)]
mod tests {
    use super::summary;

    #[test]
    fn no_samples_are_said_so_and_samples_are_ranked() {
        assert_eq!(
            summary("none", &mut []),
            "GATE case=none n=0 no samples",
            "`--seconds 0` must not index an empty list"
        );
        let mut times = [3.0, 1.0, 2.0];
        assert_eq!(
            summary("three", &mut times),
            "GATE case=three n=3 p50=2.000 p95=3.000 max=3.000"
        );
    }
}
