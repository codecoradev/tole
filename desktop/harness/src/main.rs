//! The F1.2 gate harness of the Rune track (#1378, #1380): a minimal Rune
//! app that draws what a Rune tole desktop would draw — the shell (rail,
//! sidebar with groups, header, status line: the `tole-rune-ui` crate), a
//! transcript of 2,000 Markdown rows, and a composer — over
//! `tole-desktop-model` fixtures, no serve.
//!
//! Gates served (docs/design/desktop/rune-spike.md):
//! - R2 (scripted half): the composer is a real Rune text input; headless
//!   scripts drive IME commits, Enter and Shift+Enter, paste and undo
//!   through the runtime.
//! - R3: the `gates` binary (`src/bin/gates.rs`; `cargo run --profile perf -p
//!   tole-rune-harness --bin gates -- [--samples N]`; this binary takes no
//!   `--gate` flag) prints `GATE` lines with the frame times of a 2,000-row
//!   transcript, streaming, then 100 scrolls of 400 px.
//! - R4: the same binary prints frames, CPU and footprint over a 60-second
//!   rest and a 180-second window.
//! - R5: the shell's controls carry roles and labels; the headless tree
//!   dump (`--tree`, Rune's own tooling) is the evidence.
//! - R6: transcript rows go through `rune-kit`'s `Markdown`, with no
//!   `on_link` handler — a link is drawn and never opened. The hostile
//!   corpus is cleaned and capped by the model (`plain::printable`) before
//!   it is drawn; the view adds nothing.
//! - R7: the composer grows; Enter sends (the text is taken), Shift+Enter
//!   breaks the line (the text input's own `on_submit` boundary); a paste
//!   over the cap is refused with the model's message (the cap is the
//!   model's, exercised, not re-implemented here).
//!
//! Headless (no window): `--snap FILE` renders one PNG, `--tree` dumps the
//! element tree, `--list-scenes` lists the scenes — all Rune's own tooling,
//! included in debug builds of any `rune::run` app. The app keeps its
//! rendering deterministic (no system clock, no network, fixed fixtures), so
//! two runs with the same arguments are byte-identical.

#![forbid(unsafe_code)]

mod pin;
mod scene_table;

use rune::tok;
use rune::{col, el, AppSpec, Cx, El, TextEdit};
use rune_kit::{markdown::Markdown, Kit};
use tole_desktop_model::{printable, ShellState};
use tole_rune_ui::{fixtures, pages, shell, Host, ShellModel};

/// The transcript length the gates need (R3).
const TRANSCRIPT_ROWS: usize = 2_000;
/// The window the spike's R3 names (logical points).
const WINDOW: (f32, f32) = (1200.0, 780.0);
/// Longest preview/row text the model lets through (`plain::printable`),
/// the same cap the sidebar rows use.
const MAX_ROW_CHARS: usize = tole_desktop_model::MAX_PREVIEW_CHARS;

/// What the harness shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Scene {
    /// The shell around the page its model picks.
    #[default]
    Shell,
    /// The 2,000-row transcript with the composer.
    Transcript,
}

/// The harness state.
struct State {
    scene: Scene,
    composer: TextEdit,
    kit: Kit,
    /// The shell's model values; the shell crate draws them.
    shell: ShellModel,
    /// The key of the element a scene gives keyboard focus (a capture that
    /// presses Tab first).
    focus: Option<String>,
    /// The transcript draws the hostile corpus instead of the fixture rows
    /// (`--scene hostile`).
    hostile: bool,
}

impl Host for State {
    fn shell(&self) -> &ShellModel {
        &self.shell
    }

    fn shell_mut(&mut self) -> &mut ShellModel {
        &mut self.shell
    }
}

impl Default for State {
    fn default() -> Self {
        State {
            scene: Scene::Transcript,
            composer: TextEdit::new("Fix the invoices in inbox/7"),
            kit: Kit::from_palette(rune_kit::PaletteSeed {
                bg: rune::oklch(0.185, 0.004, 265.0),
                fg: rune::oklch(0.955, 0.003, 265.0),
                accent: rune::oklch(0.62, 0.17, 255.0),
            }),
            shell: fixtures::sampled(ShellState::placeholder()),
            focus: None,
            hostile: false,
        }
    }
}

/// One transcript row: real Markdown shapes cycling — headings, lists, code,
/// quotes, checklists, a diff — all drawn by `Markdown`.
fn row_markdown(i: usize) -> String {
    match i % 6 {
        0 => format!(
            "### Step {i}: read the invoices\n\nThe folder `inbox/{i}` holds {} items.",
            3 + i % 7
        ),
        1 => format!("- read `src/file_{i}.rs`\n- run the tests\n  - nested note {i}"),
        2 => format!("```rust\nlet row_{i} = build_row({i});\nassert!(row_{i}.renders());\n```"),
        3 => {
            format!("> Quoted summary {i}: the task continues and the transcript keeps its height.")
        }
        4 => format!("- [x] done at row {i}\n- [ ] still open"),
        _ => format!(
            "```diff\n+ added line {i}\n- removed line {}\n  context line\n```",
            i.saturating_sub(1)
        ),
    }
}

/// The transcript: the fixture rows through `Markdown` (R6), in a scroll
/// that sticks to the bottom while a turn streams.
fn transcript(s: &State, _: &mut Cx<State>) -> El {
    let corpus = s.hostile.then(corpus_rows);
    let rows = (0..TRANSCRIPT_ROWS).map(|i| {
        let src = if let Some(corpus) = &corpus {
            corpus[i % corpus.len()].clone()
        } else {
            row_markdown(i)
        };
        el().key(format!("row-{i}"))
            .w_full()
            .child(Markdown::new(src).selectable(false).build(&s.kit))
    });
    el().key("transcript")
        .role("document")
        .label("Transcript")
        .w_full()
        .h_full()
        .scroll(rune::ScrollSpec { stick_bottom: true })
        .child(col().w_full().px(24.0).py(16.0).gap(10.0).children(rows))
}

/// The composer: a growing text input (R2, R7).
fn composer(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    el().key("composer")
        .role("textbox")
        .label("Message tole")
        .w_full()
        .min_h(48.0)
        .px(24.0)
        .py(12.0)
        .fill(t.bg)
        .child(
            rune::text_input(&s.composer, rune::TextStyle::new(14.0, 400.0).lh(20.0))
                .key("composer-input")
                .w_full(),
        )
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let body = match s.scene {
        Scene::Shell => pages::body::<State>(&s.shell),
        Scene::Transcript => col()
            .w_full()
            .h_full()
            .child(transcript(s, cx))
            .child(el().h(1.0).w_full().fill(t.separator))
            .child(composer(s, cx)),
    };
    let window = shell::with_body::<State>(&s.shell, body);
    match &s.focus {
        Some(key) => {
            let key = key.clone();
            window.on_mount(move |_: &mut State, tx| tx.focus(key.clone(), true))
        }
        None => window,
    }
}

/// The hostile corpus the gates use, cleaned and cut by the model's own rule
/// (`plain::printable`, R6) before any view could draw it.
fn corpus_rows() -> Vec<String> {
    let hostile = format!(
        "a\u{200B}b\u{202E}reversed{}click me\u{202C}",
        " ".repeat(80)
    );
    vec![
        printable(&hostile, MAX_ROW_CHARS),
        printable(&"x".repeat(200_000), MAX_ROW_CHARS),
        printable("control\u{0}chars\u{7}here", MAX_ROW_CHARS),
    ]
}

fn main() {
    let scenes: &'static [scene_table::Entry] =
        Box::leak(scene_table::entries().into_boxed_slice());
    rune::run(AppSpec::<State> {
        scenes,
        ..AppSpec::new("tole Rune harness", WINDOW, State::default, view)
    });
}
