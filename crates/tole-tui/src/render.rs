//! Rendering (#526): draws the live area from `App` state and styles committed
//! lines. Everything here only READS `App` (`draw` takes `&self`); input,
//! state changes and the terminal loop live elsewhere, so a second front end
//! can reuse the state machine without this module.

use ratatui::layout::{Constraint, Layout, Position};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::theme::{Role, Theme};
use crate::{clip, menu, one_line, width, App, KeyAction, Kind, Pending, EDITOR_ROWS, LIVE_ROWS};

/// Rows the live area leaves for the "always" pattern: the question and the
/// key line take two of [`LIVE_ROWS`].
const ALWAYS_ROWS: usize = LIVE_ROWS as usize - 2;

/// The offered "always" pattern, hard-wrapped to `w` terminal cells (#1540),
/// never cut: the whole pattern is on screen before `a` can be pressed.
fn always_rows(label: &str, w: usize) -> Vec<String> {
    width::rows(&format!("always: {label}"), w)
}

impl App {
    /// Does the whole pattern fit the rows the last frame had for it, every
    /// row within the width in cells, under the question and the key line,
    /// in the live area as tall as the terminal let it be? (An undrawn app
    /// counts as large enough.)
    fn always_fits(&self, label: &str) -> bool {
        let w = self.view_width.get() as usize;
        if w == 0 {
            return true;
        }
        let room = (self.view_live_rows.get() as usize).saturating_sub(2);
        let rows = always_rows(label, w);
        rows.len() <= ALWAYS_ROWS.min(room) && width::rows_fit(&rows, w)
    }

    /// May `a` answer now? Only when the last frame actually drew this
    /// pattern, whole (#1542 review): a request that arrived after the last
    /// frame, or one hidden behind something else, cannot be allowed always.
    pub(crate) fn always_visible(&self, label: &str) -> bool {
        self.drawn_always.borrow().as_deref() == Some(label) && self.always_fits(label)
    }

    /// The approval prompt's rows: the question, the key line (what the keys
    /// do now: nothing yet while the prompt arms, #1542) and the pattern.
    fn approval_lines(&self, p: &Pending, w: usize) -> Vec<Line<'static>> {
        let th = &self.theme;
        let mut lines = vec![Line::styled(
            format!("? {}", clip(p.request.text(), w.saturating_sub(2))),
            th.get(Role::Approval),
        )];
        let arming = self.arming();
        self.drawn_arming.set(arming);
        let shown = p.request.always_shown();
        let always = shown.as_deref();
        let keys = match always {
            _ if arming => "(answer keys open in a moment: read the request)",
            Some(a) if self.always_fits(a) && self.confirm_always => {
                "press [a] again to save it always  [y] allow once  [n] deny  [Esc] deny + cancel"
            }
            Some(a) if self.always_fits(a) => {
                "[y] allow  [a] always  [n] deny  [Esc] deny + cancel"
            }
            _ => "[y] allow  [n] deny  [Esc] deny + cancel",
        };
        lines.push(Line::from(clip(keys, w)));
        match always {
            Some(a) if self.always_fits(a) => {
                *self.drawn_always.borrow_mut() = Some(a.to_string());
                lines.extend(always_rows(a, w).into_iter().map(Line::from));
            }
            Some(_) => lines.push(Line::from(clip(
                "no [a]: enlarge the window to show the whole pattern",
                w,
            ))),
            None => {}
        }
        if let Some(n) = p.request.note() {
            let room = (LIVE_ROWS as usize).saturating_sub(lines.len());
            lines.extend(width::rows(n, w).into_iter().take(room).map(Line::from));
        }
        lines
    }

    pub fn draw(&self, f: &mut Frame) {
        let area = f.area();
        let th = &self.theme;
        let [live, edit_box, foot] = Layout::vertical([
            Constraint::Length(LIVE_ROWS),
            Constraint::Length(EDITOR_ROWS as u16 + 1),
            Constraint::Length(1),
        ])
        .areas(area);
        // The border shows the session's reasoning level (#461).
        let level = self.footer.effort.as_deref().unwrap_or("-");
        let block = Block::new()
            .borders(Borders::TOP)
            .title(one_line(&format!(" thinking: {level} ")))
            .border_style(th.get(Role::Border));
        let edit = block.inner(edit_box);
        f.render_widget(block, edit_box);
        let w = area.width as usize;
        self.view_width.set(area.width);
        self.view_live_rows.set(live.height);
        self.drawn_arming.set(false);
        self.drawn_always.borrow_mut().take();

        let mut live_lines = Vec::new();
        let menu = self.menu();
        let at = self.at_lines(w);
        // An open request is drawn over a picker: keys go to the request
        // first, so it must be what the screen shows (#1542 review).
        if let Some(p) = &self.approval {
            live_lines.extend(self.approval_lines(p, w));
        } else if let Some(p) = &self.picker {
            live_lines.extend(
                p.lines(w)
                    .into_iter()
                    .map(|l| Line::styled(l, th.get(Role::Picker))),
            );
        } else if !at.is_empty() {
            live_lines.extend(at.into_iter().map(|l| Line::styled(l, th.get(Role::Menu))));
            live_lines.push(Line::styled(
                "Tab/Enter inserts the path · Up/Down select · keep typing to filter",
                th.get(Role::Hint),
            ));
        } else if !menu.is_empty() {
            let sel = self.menu_sel.min(menu.len() - 1);
            for (i, name) in menu.iter().enumerate().take(LIVE_ROWS as usize) {
                let help = menu::COMMANDS
                    .iter()
                    .find(|c| c.0 == *name)
                    .map_or("", |c| c.1);
                let mark = if i == sel { "▸ " } else { "  " };
                live_lines.push(Line::styled(
                    clip(&format!("{mark}{name}  {help}"), w),
                    th.get(Role::Menu),
                ));
            }
            live_lines.push(Line::styled(
                "Tab completes · Up/Down select · Enter runs",
                th.get(Role::Hint),
            ));
        } else {
            let partial = self
                .transcript
                .partial()
                .map(|(k, t)| styled(k, &tail(t, w), th))
                .unwrap_or_default();
            live_lines.push(partial);
            live_lines.extend(
                self.pending_rows(w)
                    .into_iter()
                    .map(|r| Line::styled(r, th.get(Role::Queue))),
            );
            let key = |a| self.keymap.label(a);
            live_lines.push(Line::styled(
                if self.running {
                    format!(
                        "working… Enter steers · {} queues · {} unqueues · Esc cancels",
                        key(KeyAction::QueueFollowUp),
                        key(KeyAction::PopQueue)
                    )
                } else if self.armed {
                    "press Ctrl+C again to quit".to_string()
                } else {
                    // One row (#1524): the hotkeys that have no menu of their
                    // own, the newline hint following the probed capability
                    // (Ctrl+J everywhere, Shift+Enter only on a terminal
                    // that speaks the kitty protocol). `/` and `@` announce
                    // themselves: the panels they open carry hint rows.
                    format!(
                        "Enter sends · {} · {} model · {} thinking · {} reasoning",
                        crate::caps::newline_hint(self.caps),
                        key(KeyAction::CycleModel),
                        key(KeyAction::CycleThinking),
                        key(KeyAction::ToggleReasoning),
                    )
                },
                th.get(Role::Hint),
            ));
        }
        f.render_widget(Paragraph::new(live_lines), live);

        // A pasted tab would be dropped by the cell renderer (and throw the
        // cursor column off): show it as spaces; the text keeps the tab.
        let lines: Vec<String> = self
            .editor
            .lines()
            .iter()
            .map(|l| l.replace('\t', "    "))
            .collect();
        let shown = &lines[lines.len().saturating_sub(EDITOR_ROWS)..];
        let first = lines.len() - shown.len();
        let rows: Vec<Line> = shown
            .iter()
            .enumerate()
            .map(|(i, l)| Line::from(format!("{}{l}", if first + i == 0 { "> " } else { "  " })))
            .collect();
        f.render_widget(Paragraph::new(rows), edit);
        let last = shown.last().map_or(0, |l| width::str_width(l)) + 2;
        f.set_cursor_position(Position::new(
            edit.x + (last as u16).min(edit.width.saturating_sub(1)),
            edit.y + shown.len().saturating_sub(1) as u16,
        ));

        f.render_widget(
            Paragraph::new(Line::styled(self.footer.render(w), th.get(Role::Footer))),
            foot,
        );
    }
}

/// The last `width` cells (#1540): the live line shows the newest part of
/// the stream.
pub(crate) fn tail(s: &str, width: usize) -> String {
    width::tail(s, width)
}

pub(crate) fn styled(kind: Kind, text: &str, th: &Theme) -> Line<'static> {
    let style = match kind {
        Kind::User => th.get(Role::User),
        Kind::Text => return Line::from(inline_spans(text, th)),
        Kind::Reasoning => th.get(Role::Reasoning),
        Kind::Tool => th.get(Role::Tool),
        Kind::ToolOut => diff_style(text, th),
        Kind::Heading => th.get(Role::Heading),
        Kind::Code => th.get(Role::Code),
        Kind::Note => th.get(Role::Note),
    };
    Line::from(Span::styled(text.to_string(), style))
}

/// Unified-diff rows in a tool result: `+` add, `-` remove, `@@`/headers
/// hunk. The text is already sanitized by the transcript.
pub(crate) fn diff_style(text: &str, th: &Theme) -> Style {
    let t = text.trim_start();
    if t.starts_with("+++") || t.starts_with("---") || t.starts_with("@@") {
        th.get(Role::DiffHunk)
    } else if t.starts_with('+') {
        th.get(Role::DiffAdd)
    } else if t.starts_with('-') {
        th.get(Role::DiffRemove)
    } else {
        th.get(Role::ToolOutput)
    }
}

/// Minimal inline markdown: `**bold**` and `` `code` ``; an unclosed marker
/// stays literal. (Not a renderer: no italics, links, lists or tables.)
pub(crate) fn inline_spans(text: &str, th: &Theme) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (open, style) = if rest.starts_with("**") {
            ("**", th.get(Role::InlineBold))
        } else if c == '`' {
            ("`", th.get(Role::InlineCode))
        } else {
            plain.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        match rest[open.len()..].find(open) {
            Some(end) if end > 0 => {
                if !plain.is_empty() {
                    out.push(Span::styled(std::mem::take(&mut plain), th.get(Role::Text)));
                }
                out.push(Span::styled(
                    rest[open.len()..open.len() + end].to_string(),
                    style,
                ));
                rest = &rest[open.len() * 2 + end..];
            }
            _ => {
                plain.push_str(open);
                rest = &rest[open.len()..];
            }
        }
    }
    if !plain.is_empty() {
        out.push(Span::styled(plain, th.get(Role::Text)));
    }
    out
}

/// Wrap a committed line to `width` terminal cells per row (#1540): a wide
/// char that does not fit moves to the next row, so no part is cut.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    width::rows(text, width)
}
