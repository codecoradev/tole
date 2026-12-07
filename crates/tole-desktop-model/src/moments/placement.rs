//! Where a window draws a moment: instead of the page, above it, or not at
//! all. The rule is the model's so that no host decides it on its own.
//!
//! A moment that says Tole is not there ([`Moment::Starting`] and the others
//! listed at [`Placement::Page`]) leaves a page nothing true to show, so it
//! takes the page's place. A moment that says the rows may be old
//! ([`Moment::Reconnecting`], [`Moment::Stale`]) sits above the page and the
//! page keeps its last-known rows: they are real, only maybe not current. A
//! preview already says so in the notice and the sample marks, and a ready
//! window has nothing to say, so neither draws anything new.

use super::{Moment, MomentView};

/// Where a moment is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// In the place of the page (the content under the header).
    Page,
    /// A card above the page, which keeps its last-known rows.
    Card,
    /// Nothing new: the window draws as it does without a moment.
    None,
}

impl Moment {
    /// Where a window draws this moment.
    pub fn placement(&self) -> Placement {
        match self {
            Moment::Starting
            | Moment::Connecting
            | Moment::Stopping
            | Moment::Stopped
            | Moment::NotSignedIn
            | Moment::Failed
            | Moment::Unreachable
            | Moment::NothingConfigured => Placement::Page,
            Moment::Reconnecting { .. } | Moment::Stale { .. } => Placement::Card,
            Moment::Preview | Moment::Ready => Placement::None,
        }
    }
}

impl MomentView {
    /// Where a window draws this view.
    pub fn placement(&self) -> Placement {
        self.moment.placement()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moments::{moment, MomentInput, Read, ReadSource, Reads};
    use crate::{Action, ConnectionStatus, ServeFailure, ServeState, ShellState};
    use std::time::Duration;

    fn all() -> Vec<Moment> {
        vec![
            Moment::Preview,
            Moment::Starting,
            Moment::Connecting,
            Moment::Reconnecting {
                attempt: 1,
                retry_secs: 1,
            },
            Moment::Stopping,
            Moment::Stopped,
            Moment::NotSignedIn,
            Moment::Failed,
            Moment::Unreachable,
            Moment::Stale {
                failed: vec![ReadSource::Tasks],
                partial: Vec::new(),
            },
            Moment::NothingConfigured,
            Moment::Ready,
        ]
    }

    #[test]
    fn the_moments_that_say_tole_is_not_there_take_the_page() {
        for m in [
            Moment::Starting,
            Moment::Connecting,
            Moment::Stopping,
            Moment::Stopped,
            Moment::NotSignedIn,
            Moment::Failed,
            Moment::Unreachable,
            Moment::NothingConfigured,
        ] {
            assert_eq!(m.placement(), Placement::Page, "{m:?}");
        }
    }

    #[test]
    fn the_moments_that_say_the_rows_may_be_old_sit_above_the_page() {
        let reconnecting = Moment::Reconnecting {
            attempt: 3,
            retry_secs: 8,
        };
        assert_eq!(reconnecting.placement(), Placement::Card);
        let stale = Moment::Stale {
            failed: vec![ReadSource::Approvals],
            partial: vec![ReadSource::Tasks],
        };
        assert_eq!(stale.placement(), Placement::Card);
    }

    #[test]
    fn a_preview_and_a_ready_window_draw_nothing_new() {
        assert_eq!(Moment::Preview.placement(), Placement::None);
        assert_eq!(Moment::Ready.placement(), Placement::None);
    }

    #[test]
    fn every_moment_is_placed_and_a_view_places_as_its_moment_does() {
        for m in all() {
            let view = MomentView {
                moment: m.clone(),
                glyph: crate::Glyph::Info,
                tone: crate::tokens::Tone::Neutral,
                title: String::new(),
                lines: Vec::new(),
                steps: Vec::new(),
                next: crate::Next::Nothing,
            };
            assert_eq!(view.placement(), m.placement());
        }
    }

    #[test]
    fn the_placement_of_what_a_window_really_computes() {
        let mut real = ShellState::new();
        real.apply(Action::AddFolder {
            name: "Mine".into(),
            path: "/m".into(),
        });
        let none = Reads::none();
        let at = |state: &ShellState, serve: Option<&ServeState>, reads: &Reads| {
            moment(MomentInput {
                state,
                serve,
                reads,
            })
            .placement()
        };
        let running = ServeState::Running {
            version: "1".into(),
        };
        assert_eq!(at(&real, Some(&running), &none), Placement::None);
        assert_eq!(
            at(&real, Some(&ServeState::Stopped), &none),
            Placement::Page
        );
        assert_eq!(
            at(
                &real,
                Some(&ServeState::Failed(ServeFailure::NotTole)),
                &none
            ),
            Placement::Page
        );
        let restarting = ServeState::Restarting {
            attempt: 1,
            retry_in: Duration::from_secs(2),
        };
        assert_eq!(at(&real, Some(&restarting), &none), Placement::Card);
        let failed = Reads::none().with(ReadSource::Tasks, Read::Failed);
        assert_eq!(at(&real, Some(&running), &failed), Placement::Card);
        assert_eq!(
            at(&ShellState::new(), Some(&running), &none),
            Placement::Page,
            "no folder is a page"
        );
        let mut preview = ShellState::placeholder();
        preview.apply(Action::SetConnectionStatus(ConnectionStatus::Preview));
        assert_eq!(at(&preview, None, &none), Placement::None);
    }
}
