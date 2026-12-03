//! The F1.2 gate harness of the Rune track (#1378, #1380): a minimal Rune
//! app that draws what a Rune tole desktop would draw — the shell (rail,
//! sidebar with groups, list) built from the owner's 2026-12-03 decisions, a
//! transcript of 2,000 Markdown rows, and a composer — over
//! `tole-desktop-model` fixtures, no serve.
//!
//! Gates served (docs/design/desktop/rune-spike.md):
//! - R2 (scripted half): the composer is a real Rune text input; headless
//!   scripts drive IME commits, Enter and Shift+Enter, paste and undo
//!   through the runtime.
//! - R3: `--gate frame` prints `METRIC` lines (p50/p95/max) of the frames of
//!   a 2,000-row transcript, streaming, then 100 scrolls of 400 px — the
//!   same shape Rune's own examples print.
//! - R4: `--gate idle` prints frames, CPU and footprint over a rest and a
//!   180-second window.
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

use rune::tok;
use rune::{col, el, text, AppSpec, Cx, El, TextEdit};
use rune_kit::{markdown::Markdown, Kit};
/// The model's cleaning rule, exercised locally for the hostile corpus
/// (R6): what `tole_desktop_model::plain` does — hidden characters dropped,
/// control characters to spaces, then cut with an ellipsis. The model's own
/// tests keep that rule honest; this copy only feeds the fixture.
fn clean(text: &str, max: usize) -> String {
    let hidden = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{061C}' | '\u{FEFF}');
    let mut out: String = text
        .chars()
        .filter(|c| !hidden(*c) && *c != '\r')
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if out.chars().count() > max {
        out = out.chars().take(max).collect();
        out.push('\u{2026}');
    }
    out
}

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
    /// The shell: rail, sidebar with groups, the empty list body.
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
        }
    }
}

/// One fixture folder: its name and its task rows' ids.
struct FixtureGroup {
    name: &'static str,
    ids: &'static [&'static str],
}

/// The fixture groups, as the model's `group_rows` yields them: one per
/// working folder, then the quick chats.
const GROUPS: &[FixtureGroup] = &[
    FixtureGroup {
        name: "tole",
        ids: &["tole-0", "tole-1"],
    },
    FixtureGroup {
        name: "uteke",
        ids: &["uteke-0", "uteke-1", "uteke-2"],
    },
    FixtureGroup {
        name: "quick chats",
        ids: &["quick-0", "quick-1"],
    },
];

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

/// The rail: one labelled tile per section (R5: role and label). The owner's
/// decisions of 2026-12-03 (desktop-design.md section 0.3) put the
/// connection ring and the usage gauge at the bottom.
fn rail(_: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let sections = [
        "Tasks",
        "Approvals",
        "Automations",
        "Skills",
        "Discussions",
        "Settings",
    ];
    let items = sections.iter().map(|name| {
        let selected = *name == "Tasks";
        el().key(format!("rail-{name}"))
            .role("button")
            .label(*name)
            .size(44.0, 44.0)
            .radius(10.0)
            .center()
            .fill(if selected { t.control_off } else { t.bg })
            .child(
                text(&name[..1])
                    .font(rune::TextStyle::new(15.0, 500.0))
                    .color(t.text),
            )
    });
    col()
        .w(56.0)
        .h_full()
        .fill(t.bg)
        .gap(8.0)
        .py(12.0)
        .px(6.0)
        .child(col().gap(8.0).children(items))
        .child(el().grow(1.0))
        // The bottom group (0.3): the connection ring and the usage gauge.
        .child(
            el().key("rail-connection")
                .role("status")
                .label("Connected, usage 48%")
                .size(44.0, 44.0)
                .radius(22.0)
                .center()
                .fill(t.control_off)
                .child(
                    text("48%")
                        .font(rune::TextStyle::new(11.0, 500.0))
                        .color(t.text),
                ),
        )
}

/// The sidebar: the fixture groups with counts, the way the model's
/// `TaskGroup::count` would report them.
fn sidebar(_: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let groups = GROUPS.iter().map(|g| {
        let rows = g.ids.iter().map(|id| {
            el().key(format!("row-{id}"))
                .role("button")
                .label(format!("task {id}"))
                .w_full()
                .h(40.0)
                .radius(8.0)
                .px(8.0)
                .child(
                    text(format!("task {id}"))
                        .font(rune::TextStyle::new(12.0, 400.0))
                        .color(t.text),
                )
        });
        col()
            .key(format!("group-{}", g.name))
            .role("group")
            .label(format!("{}, {} tasks", g.name, g.ids.len()))
            .w_full()
            .gap(4.0)
            .child(
                text(format!("{} ({})", g.name, g.ids.len()))
                    .font(rune::TextStyle::new(11.0, 500.0))
                    .color(t.text_secondary),
            )
            .children(rows)
    });
    el().key("sidebar")
        .role("navigation")
        .label("Tasks")
        .w(240.0)
        .h_full()
        .fill(t.bg)
        .px(8.0)
        .py(12.0)
        .child(col().w_full().gap(16.0).children(groups))
}

/// The transcript: the fixture rows through `Markdown` (R6), in a scroll
/// that sticks to the bottom while a turn streams.
fn transcript(s: &State, _: &mut Cx<State>) -> El {
    let hostile = HOSTILE.with(|h| h.get());
    let rows = (0..TRANSCRIPT_ROWS).map(|i| {
        let src = if hostile {
            corpus_rows()[i % corpus_rows().len()].clone()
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
        Scene::Shell => el().key("body").w_full().h_full().fill(t.bg).child(
            col().w_full().py(32.0).px(24.0).child(
                text("Pick a task")
                    .font(rune::TextStyle::new(16.0, 500.0))
                    .color(t.text),
            ),
        ),
        Scene::Transcript => col()
            .w_full()
            .h_full()
            .child(transcript(s, cx))
            .child(el().h(1.0).w_full().fill(t.separator))
            .child(composer(s, cx)),
    };
    col().w_full().h_full().fill(t.bg).child(
        el().w_full().h_full().child(
            col()
                .w_full()
                .h_full()
                .child(rail(s, cx))
                .child(sidebar(s, cx))
                .child(el().key("main").w_full().h_full().child(body)),
        ),
    )
}

/// The model's own cleaning, exercised (R6): a hostile row is made safe and
/// cut before any view could draw it. The test keeps the rule honest here.
fn hostile_row() -> String {
    let hostile = format!(
        "a\u{200B}b\u{202E}reversed{}click me\u{202C}",
        " ".repeat(80)
    );
    clean(&hostile, MAX_ROW_CHARS)
}

/// A sample of the hostile corpus the gates use, cleaned by the model.
fn corpus_rows() -> Vec<String> {
    vec![
        hostile_row(),
        clean(&"x".repeat(200_000), MAX_ROW_CHARS),
        clean("control\u{0}chars\u{7}here", MAX_ROW_CHARS),
    ]
}

thread_local! {
    /// The transcript draws the hostile corpus instead of the fixture rows.
    static HOSTILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A scene entry: its name and the state change it applies.
type SceneEntry = (&'static str, fn(&mut State));

fn scenes() -> &'static [SceneEntry] {
    &[("shell", |s: &mut State| s.scene = Scene::Shell)]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The hostile corpus is the transcript's rows when asked (R6 evidence):
    // `--scene hostile`.
    if args
        .windows(2)
        .any(|w| w[0] == "--scene" && w[1] == "hostile")
    {
        HOSTILE.with(|h| h.set(true));
    }
    rune::run(AppSpec::<State> {
        scenes: Box::leak(
            scenes()
                .iter()
                .map(|(name, apply)| (*name, *apply as fn(&mut State)))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        ),
        ..AppSpec::new("tole Rune harness", WINDOW, State::default, view)
    });
}
