//! What the toolkit laid out for the list of one task, and what a frame of it
//! makes the page do: plain numbers, and the model's `Pane` for the rules.

use std::collections::HashMap;

use tole_desktop_model::task::{Frame, Laid, TaskCall};

use super::page::{Settle, TaskPane};

/// What the toolkit last laid out for the list of one task.
#[derive(Debug, Clone, Default)]
pub struct Measured {
    /// The scrolling viewport and its content, `[x, y, w, h]` in the window.
    pub viewport: Option<[f32; 4]>,
    pub content: Option<[f32; 4]>,
    /// The heights of the rows built, by row.
    pub heights: HashMap<usize, f32>,
    /// What the last settled frame was made of: a frame that is the same says
    /// nothing new.
    pub last: Option<Seal>,
    /// The offset, viewport and content of the last settled frame.
    pub top: f32,
    pub height: f32,
    pub total: f32,
    /// A move of the list asked for and not yet seen: the toolkit applies it
    /// when it lays out the next frame, so until the content has moved the
    /// offset it reports is the old one, and reading it as the owner's would
    /// turn the pin into "the owner scrolled up".
    pub pending: Option<Pending>,
}

/// A move of the list that was asked for (see [`Measured::pending`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pending {
    /// Where the list was asked to go.
    to: f32,
    /// Where the content was when it was asked: still there means not yet moved.
    content_y: f32,
    /// How many reports came since without the content moving.
    waited: u8,
}

/// Reports that may pass before a move that did not show is given up on (the
/// toolkit clamped it, or the list was already there).
const PATIENCE: u8 = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct Seal {
    top: f32,
    viewport: f32,
    content: f32,
    driver: u64,
    start: usize,
    heights: Vec<f32>,
}

impl TaskPane {
    /// A frame of the list: where to move it and which calls to make for the
    /// driver, from the rows' heights, the offset the content shows and the
    /// viewport's. A frame made of what the last one was says nothing.
    pub fn frame(&mut self) -> (Settle, Vec<TaskCall>) {
        let view = &self.view;
        let (Some(viewport), Some(content)) = (self.measured.viewport, self.measured.content)
        else {
            return (Settle::default(), Vec::new());
        };
        let top = (viewport[1] - content[1]).max(0.0);
        if let Some(mut pending) = self.measured.pending {
            let arrived = (top - pending.to).abs() <= 1.0;
            let moved = (content[1] - pending.content_y).abs() > 0.5;
            pending.waited += 1;
            if arrived || moved || pending.waited > PATIENCE {
                self.measured.pending = None;
            } else {
                self.measured.pending = Some(pending);
                return (Settle::default(), Vec::new());
            }
        }
        // The rows from the first built one on whose heights are known: their
        // tops follow from the padding before them and the heights above.
        let window = view.window;
        let mut laid = Vec::new();
        let mut y = window.before - top;
        for row in window.start..window.start + view.rows.len() {
            let Some(height) = self.measured.heights.get(&row).copied() else {
                break;
            };
            laid.push(Laid {
                row,
                top: y,
                height,
            });
            y += height;
        }
        let seal = Seal {
            top,
            viewport: viewport[3],
            content: content[3],
            driver: view.driver,
            start: window.start,
            heights: laid.iter().map(|l| l.height).collect(),
        };
        if self.measured.last.as_ref() == Some(&seal) {
            return (Settle::default(), Vec::new());
        }
        self.measured.last = Some(seal);
        let before = (self.away(), self.list.following());
        let m = &mut self.measured;
        (m.top, m.height, m.total) = (top, viewport[3], content[3]);
        let settled = self.list.settle(&Frame {
            top,
            viewport: viewport[3],
            content: content[3],
            rows: &laid,
        });
        if let Some(to) = settled.scroll_to {
            self.measured.top = to;
            self.measured.pending = Some(Pending {
                to,
                content_y: content[1],
                waited: 0,
            });
        }
        let after = (self.away(), self.list.following());
        let out = Settle {
            scroll_to: settled.scroll_to,
            to_end: settled
                .scroll_to
                .is_some_and(|to| to >= content[3] - viewport[3] - 1.0),
            changed: before != after,
        };
        (out, settled.calls)
    }
}
