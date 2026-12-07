//! What the shell holds of the moments and the two rules that join them to
//! the rest of the window.
//!
//! The moment itself is the model's (`tole_desktop_model::moment`, a pure
//! function of the shell state, the serve's state and how each list was last
//! read); the shell keeps only the reads the host reported. Two rules live
//! here because they join the moment to a control the window already has:
//!
//! - **One button for one action.** While a moment (page or card) draws the
//!   button of an owner action, the notice does not draw its own for the same
//!   action ([`Notice::unless_drawn_as`]): one button on screen, one Tab stop,
//!   one press, one send. The moment's button is the one that stays, because
//!   it sits next to the words that explain it.
//! - **One sentence, one announcement.** A moment is drawn as a status region
//!   whose name holds its title and first line, which are the serve's own
//!   words; the notice above it says the same words. While a moment says the
//!   notice's sentence and the notice has no button left, the notice is not
//!   drawn ([`Notice::unless_said_by`]).
//! - **A button only where it does something.** A moment's button is drawn
//!   only while there is an app to press it on (`ShellModel::actionable`), as
//!   the notice's is.

use std::cell::Cell;

use tole_desktop_model::{moment, MomentInput, MomentView, Next, OwnerAction, Placement};

use crate::model::ShellModel;
use crate::notice::Notice;

thread_local! {
    static VIEWS: Cell<usize> = const { Cell::new(0) };
}

/// How many moments this thread has made (a counter for the test that proves a
/// view build makes one, `tests/focus_cost.rs`).
pub fn views_made() -> usize {
    VIEWS.with(Cell::get)
}

impl ShellModel {
    /// The moment to draw, when the host takes part in moments (it reports how
    /// each list was read, `ShellModel::moments`) and the moment has something
    /// to draw: a preview and a ready window have none.
    pub fn moment_view(&self) -> Option<MomentView> {
        let reads = self.moments.as_ref()?;
        VIEWS.with(|n| n.set(n.get() + 1));
        let view = moment(MomentInput {
            state: &self.state,
            serve: self.serve.as_ref(),
            reads,
            // The key's setup is the host's to report (`App::ai_setup`); the
            // shell model does not carry it yet, so the step says "Unknown".
            ai: None,
        });
        (view.placement() != Placement::None).then_some(view)
    }

    /// The notice for the serve as it is, if there is one: the model's words,
    /// and its button unless a moment draws the same button; none when a
    /// moment says the same sentence and there is no button left to draw.
    pub fn notice(&self) -> Option<Notice> {
        self.notice_with(self.moment_view().as_ref())
    }

    /// [`ShellModel::notice`] for a moment already made (a build makes it once).
    pub(crate) fn notice_with(&self, moment: Option<&MomentView>) -> Option<Notice> {
        let notice = Notice::of(self.serve.as_ref()?, self.actionable)?;
        let notice =
            notice.unless_drawn_as(press_of(moment, self.actionable).map(|(action, _)| action));
        match moment {
            Some(view) => notice.unless_said_by(&view.title, &view.lines),
            None => Some(notice),
        }
    }
}

/// The button a moment draws: its action and label. `None` for a moment with
/// no button, and for a window with no app to press it on.
pub fn press_of(
    moment: Option<&MomentView>,
    actionable: bool,
) -> Option<(OwnerAction, &'static str)> {
    match moment?.next {
        Next::Press { action, label } if actionable => Some((action, label)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tole_desktop_model::{strings, Action, Reads, ServeFailure, ServeState, ShellState};
    use tole_desktop_model::{Read, ReadSource};

    fn host(serve: ServeState, actionable: bool) -> ShellModel {
        let mut m = ShellModel::default();
        m.state.apply(Action::AddFolder {
            name: "Mine".into(),
            path: "/m".into(),
        });
        m.state
            .apply(Action::SetConnectionStatus(serve.connection_status()));
        m.serve = Some(serve);
        m.actionable = actionable;
        m.moments = Some(Reads::none());
        m
    }

    fn gave_up() -> ServeState {
        ServeState::Failed(ServeFailure::GaveUp {
            attempts: 6,
            detail: "exit 1".into(),
        })
    }

    #[test]
    fn a_window_whose_host_takes_no_part_has_no_moment_and_keeps_its_notice_button() {
        let mut m = host(gave_up(), true);
        m.moments = None;
        assert!(m.moment_view().is_none());
        assert!(m.notice().unwrap().offer.is_some());
    }

    #[test]
    fn a_preview_and_a_ready_window_have_no_moment_to_draw() {
        let mut preview = ShellModel::new(ShellState::placeholder());
        preview.moments = Some(Reads::none());
        assert!(preview.moment_view().is_none());
        let ready = host(
            ServeState::Running {
                version: "1".into(),
            },
            true,
        );
        assert!(ready.moment_view().is_none());
    }

    #[test]
    fn the_moment_that_draws_the_button_takes_it_from_the_notice() {
        let m = host(gave_up(), true);
        let view = m.moment_view().expect("a moment");
        let (action, _) = press_of(Some(&view), true).expect("a button");
        assert_eq!(Some(action), ServeState::owner_action(&gave_up()));
        // The button is the moment's, and the moment says the serve's words
        // (its first line), so the notice has nothing of its own left.
        assert_eq!(view.lines[0], strings::serve_state_label(&gave_up()));
        assert_eq!(m.notice(), None, "the same sentence is not said twice");
        // Without the moment the notice is the one that says it and has the button.
        let mut bare = host(gave_up(), true);
        bare.moments = None;
        assert_eq!(bare.notice().unwrap().text, view.lines[0]);
    }

    #[test]
    fn with_no_app_to_press_it_on_neither_draws_a_button() {
        let m = host(gave_up(), false);
        assert!(press_of(m.moment_view().as_ref(), false).is_none());
        assert_eq!(
            m.notice(),
            None,
            "the moment says it, and no button is left"
        );
    }

    #[test]
    fn a_notice_whose_button_the_moment_does_not_draw_keeps_it_and_a_card_has_none() {
        // A moment that draws no button leaves the notice's button alone: here
        // the app is gone (no button on either) and the card has no button of
        // its own, so a Stop::Moment is never added without a button.
        let mut m = host(
            ServeState::Restarting {
                attempt: 1,
                retry_in: Duration::from_secs(1),
            },
            true,
        );
        let card = m.moment_view().unwrap();
        assert_eq!(card.placement(), Placement::Card);
        assert!(press_of(Some(&card), true).is_none());
        m.moments = Some(Reads::none().with(ReadSource::Tasks, Read::Failed));
        assert!(m.moment_view().is_some());
        assert!(press_of(None, true).is_none());
    }
}
