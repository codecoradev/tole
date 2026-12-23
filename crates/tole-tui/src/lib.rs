//! Inline terminal UI for tole: presentation and event loop only.
//!
//! Depends on `tole-core`, never on `tole-cli` (crate cycle); the CLI hands
//! the session over through [`TuiHost`] (it owns provider, storage, config and
//! runs one turn) and the approval prompt through [`approval_channel`].
//! Rendering is a ratatui INLINE viewport (no alternate screen): finished
//! lines are committed to the terminal scrollback, the viewport only holds the
//! live stream line, the editor and the footer.

mod app;
mod approval;
mod caps;
mod clipboard;
mod editor;
mod event_loop;
mod files;
mod guard;
mod host;
mod host_cmd;
mod input;
mod keymap;
#[cfg(test)]
mod keymap_tests;
mod menu;
mod observer;
mod paste;
mod render;
mod replay;
mod sanitize;
mod signals;
mod term_input;
mod theme;
mod transcript;
mod width;

pub use app::{Action, Msg};
pub use approval::{approval_channel, Answer, ApprovalRequest, Pending, Prompter};
pub use editor::Editor;
pub use event_loop::{event_loop, run};
pub use guard::TerminalGuard;
pub use host::{Footer, HostCmd, HostReply, ImageItem, ReplayLine, SessionItem, TuiHost, TurnEnd};
pub use input::{Input, Key, KeyPress, Mods};
pub use keymap::{KeyAction, KeySpec, Keymap};
pub use menu::{Item, PickKind};
pub use observer::tool_line;
pub use replay::replay_tail;
pub(crate) use sanitize::{one_line, sanitize};
pub use theme::{parse_color, parse_spec, Role, Theme, BUILTIN as BUILTIN_THEMES};
pub use transcript::{Kind, Out, Transcript};
pub(crate) use width::clip;

/// live area (5: stream + hint, or a picker/menu) + editor (top border + 4) + footer (1).
const LIVE_ROWS: u16 = 5;
const VIEWPORT_HEIGHT: u16 = LIVE_ROWS + 1 + 4 + 1;
const EDITOR_ROWS: usize = 4;

#[derive(Default)]
pub struct App {
    editor: Editor,
    transcript: Transcript,
    pub footer: Footer,
    armed: bool,
    running: bool,
    saw_text: bool,
    approval: Option<Pending>,
    /// Committed lines not yet written to scrollback.
    out: Vec<Out>,
    /// Set by `Done`: the loop re-reads the host footer.
    pub footer_stale: bool,
    picker: Option<menu::Picker>,
    menu_sel: usize,
    /// Models used in this process, current first (Ctrl+P rotates it).
    recent: Vec<String>,
    /// The prompt of the running turn: if the turn stops, it becomes the
    /// newest history entry again (#1544), whatever was steered meanwhile.
    turn_prompt: Option<String>,
    /// Follow-ups queued with Alt+Enter while a turn runs (#462).
    queue: Vec<String>,
    /// Steering the turn never picked up (set by the loop at settle).
    leftover: Vec<String>,
    /// Lazily listed files for the `@` panel (rebuilt per open, #1524).
    files: Option<Vec<String>>,
    /// The directory the `@` walk lists (tests; `None` = the cwd).
    files_root: Option<std::path::PathBuf>,
    at_sel: usize,
    /// Images the host has queued for the next message (#560), as last
    /// reported by it.
    images: Vec<ImageItem>,
    /// The running turn took queued images; when it ends the loop asks the
    /// host again (a message that was never recorded hands them back).
    images_in_flight: bool,
    /// Set at the end of such a turn: the loop re-reads the host's queue.
    pub images_stale: bool,
    /// The OSC 52 sequence `/copy` built; the loop writes it to the terminal
    /// (the only escape sequence the UI ever emits) via [`App::take_osc52`].
    osc52: Option<String>,
    /// Colors (#463); the host supplies it, the UI reads no file or env.
    theme: Theme,
    /// Key bindings (#463); the host supplies it, the UI reads no file or env.
    keymap: Keymap,
    /// What the terminal has answered to the capability probe (#1524); the
    /// idle hints render from it.
    caps: caps::Caps,
    /// Width of the last drawn frame (0 = never drawn): whether `a` may answer
    /// depends on the offered pattern being fully visible at this width.
    view_width: std::cell::Cell<u16>,
    /// When the open approval prompt starts to take answers (#1542).
    answers_from: std::cell::Cell<Option<std::time::Instant>>,
    /// A finished frame has shown the open prompt: its wait runs from there
    /// (#1542 review), never from its arrival.
    prompt_shown: std::cell::Cell<bool>,
    /// Rows the live area had in the last frame (the "always" rows must fit).
    view_live_rows: std::cell::Cell<u16>,
    /// The first `a` was pressed: a second one saves the pattern (#1542).
    confirm_always: bool,
    /// The last frame showed the prompt still arming (the loop redraws once
    /// it has armed).
    drawn_arming: std::cell::Cell<bool>,
    /// The "always" text the last frame drew whole (`a` answers only then).
    drawn_always: std::cell::RefCell<Option<String>>,
    /// The last key pressed and when: a held key cannot answer (#1542).
    last_key: Option<(KeyPress, std::time::Instant)>,
    /// The time source of the arm delay (injected by tests).
    clock: app::Clock,
}

/// Follow-ups that may wait, and queue rows shown above the editor.
const MAX_QUEUE: usize = 16;
const QUEUE_ROWS: usize = 3;

#[cfg(test)]
mod tests;
