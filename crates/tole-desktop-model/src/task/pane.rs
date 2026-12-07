//! What a window keeps of the list of one open task, and what it does with a
//! frame of it: plain numbers, no toolkit.
//!
//! A window draws the rows of [`TaskView`](super::TaskView), reads back where
//! the toolkit laid them out ([`Frame`]) and asks [`Pane::settle`] what to do:
//! move the list (to its end while it follows a running task, or to keep the
//! text being read where it was while the rows above it are measured) and which
//! calls to make on the task's driver (the heights it measured, the viewport it
//! shows). The rules are the model's ([`Follow`], [`Anchor`], [`Reported`]);
//! this is how a frame uses them, moved here from the GPUI view so that every
//! window uses it the same way.

use super::call::TaskCall;
use super::follow::{Anchor, Follow, Laid};
use super::measure::Reported;
use crate::tokens::size;

/// What the toolkit laid out in one frame of the list.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// How far the list is scrolled.
    pub top: f32,
    /// How tall the viewport is.
    pub viewport: f32,
    /// How tall the content is (the padding of the rows not built included).
    pub content: f32,
    /// The rows built, with their tops relative to the top of the viewport; an
    /// empty slice says nothing (the layout is not of the rows that were built).
    pub rows: &'a [Laid],
}

/// What a window does after a frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settled {
    /// Move the list to this offset: one more frame follows to settle on it.
    pub scroll_to: Option<f32>,
    /// Calls for the task's driver, in order.
    pub calls: Vec<TaskCall>,
}

/// The list of one task.
#[derive(Debug, Clone, Default)]
pub struct Pane {
    follow: Follow,
    anchor: Anchor,
    reported: Reported,
    /// Which driver the viewport and the heights were given to.
    driver: Option<u64>,
    /// The viewport last given to the driver: how far scrolled and how tall.
    viewport: Option<(f32, f32)>,
}

impl Pane {
    /// Whether the list follows the end of a running task.
    pub fn following(&self) -> bool {
        self.follow.following()
    }

    /// "Jump to latest": follow again; the next frame moves the list.
    pub fn jump(&mut self) {
        self.follow.jump();
    }

    /// Whether to offer "Jump to latest" for a list at `top` (the owner left
    /// the end and the end is out of sight).
    pub fn away(&self, top: f32, viewport: f32, content: f32) -> bool {
        self.follow.away(top, viewport, content)
    }

    /// The task is read through `driver` now. After a restart of the serve the
    /// backend makes a new driver for the task: its window starts at the top
    /// and it has no measured heights, so what was given to the old one is
    /// given again.
    pub fn driver(&mut self, driver: u64) {
        if self.driver != Some(driver) {
            self.driver = Some(driver);
            self.viewport = None;
            self.reported = Reported::default();
        }
    }

    /// Learn from a frame: the move of the list, and the calls to make.
    pub fn settle(&mut self, frame: &Frame<'_>) -> Settled {
        let mut out = Settled::default();
        if frame.viewport <= 0.0 {
            return out;
        }
        let step = self.follow.step(frame.top, frame.viewport, frame.content);
        let hold = !self.follow.following() && !step.moved;
        let delta = self.anchor.settle(frame.rows, hold);
        let mut top = frame.top;
        if let Some(end) = step.pin {
            top = end;
        } else if delta != 0.0 {
            top = (top + delta).max(0.0);
            self.follow.shifted(delta);
        }
        if top != frame.top {
            out.scroll_to = Some(top);
        }
        let news = self.reported.news(frame.rows);
        if !news.is_empty() {
            out.calls.push(TaskCall::Heights(news));
        }
        if self.viewport != Some((top, frame.viewport)) {
            self.viewport = Some((top, frame.viewport));
            out.calls.push(TaskCall::Viewport {
                top,
                height: frame.viewport,
                overscan: size::OVERSCAN,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(row: usize, top: f32, height: f32) -> Laid {
        Laid { row, top, height }
    }

    fn frame(top: f32, content: f32, rows: &[Laid]) -> Frame<'_> {
        Frame {
            top,
            viewport: 600.0,
            content,
            rows,
        }
    }

    #[test]
    fn a_new_list_goes_to_its_end_and_says_what_it_measured_and_what_it_shows() {
        let mut pane = Pane::default();
        let rows = [laid(8, 100.0, 80.0)];
        let out = pane.settle(&frame(0.0, 5_000.0, &rows));
        assert_eq!(
            out.scroll_to,
            Some(4_400.0),
            "a task opens at its latest words"
        );
        assert_eq!(out.calls[0], TaskCall::Heights(vec![(8, 80.0)]));
        assert_eq!(
            out.calls[1],
            TaskCall::Viewport {
                top: 4_400.0,
                height: 600.0,
                overscan: size::OVERSCAN
            }
        );
        // The same frame again after the move: nothing more to say.
        let again = pane.settle(&frame(4_400.0, 5_000.0, &rows));
        assert_eq!(again, Settled::default());
    }

    #[test]
    fn a_list_the_owner_scrolled_up_stays_and_offers_the_jump_back() {
        let mut pane = Pane::default();
        pane.settle(&frame(0.0, 5_000.0, &[]));
        let up = pane.settle(&frame(4_000.0, 5_000.0, &[]));
        assert_eq!(up.scroll_to, None);
        assert!(!pane.following() && pane.away(4_000.0, 600.0, 5_000.0));
        // More words arrive below: the list does not move.
        assert_eq!(pane.settle(&frame(4_000.0, 5_300.0, &[])).scroll_to, None);
        pane.jump();
        assert!(pane.following());
        assert_eq!(
            pane.settle(&frame(4_000.0, 5_300.0, &[])).scroll_to,
            Some(4_700.0)
        );
    }

    #[test]
    fn a_row_above_that_grows_moves_the_list_so_the_text_being_read_stays() {
        let mut pane = Pane::default();
        pane.settle(&frame(0.0, 5_000.0, &[]));
        pane.settle(&frame(2_000.0, 5_000.0, &[laid(5, -20.0, 80.0)]));
        let out = pane.settle(&frame(2_000.0, 5_030.0, &[laid(5, 10.0, 80.0)]));
        assert_eq!(out.scroll_to, Some(2_030.0));
    }

    #[test]
    fn a_new_driver_is_given_the_viewport_and_the_heights_again() {
        let mut pane = Pane::default();
        let rows = [laid(1, 0.0, 40.0)];
        pane.driver(1);
        assert_eq!(pane.settle(&frame(0.0, 600.0, &rows)).calls.len(), 2);
        assert!(pane.settle(&frame(0.0, 600.0, &rows)).calls.is_empty());
        pane.driver(1);
        assert!(pane.settle(&frame(0.0, 600.0, &rows)).calls.is_empty());
        pane.driver(2);
        assert_eq!(pane.settle(&frame(0.0, 600.0, &rows)).calls.len(), 2);
    }

    #[test]
    fn a_viewport_with_no_height_says_nothing() {
        let mut pane = Pane::default();
        let f = Frame {
            top: 0.0,
            viewport: 0.0,
            content: 10.0,
            rows: &[],
        };
        assert_eq!(pane.settle(&f), Settled::default());
    }
}
