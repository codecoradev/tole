//! What the notice says and offers.
//!
//! The words, the colour meaning and the button all come from the model
//! (`strings::serve_state_label`, `ConnectionStatus::tone`,
//! `ServeState::owner_action`, `strings::owner_action_label`); this only puts
//! them in one value for the view. The same composition lives as
//! `Status::notice` in the GPUI crate (`tole-desktop/src/ui/status.rs`), which
//! this crate may not depend on: moving it into the model is the proper fix
//! and is listed as an open item in the F3 report.

use tole_desktop_model::tokens::Tone;
use tole_desktop_model::{strings, OwnerAction, ServeState};

/// The button of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub action: OwnerAction,
    pub label: &'static str,
}

/// The line shown while the serve is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// Colour meaning of the line's dot.
    pub tone: Tone,
    /// The button, when the owner can do something about it and there is an
    /// app to press it on.
    pub offer: Option<Offer>,
}

impl Notice {
    /// This notice without its button when a moment draws the button of the
    /// same action (see `moment::state`): one button on screen for one action.
    /// A different action, or none drawn, leaves the button as it was.
    pub fn unless_drawn_as(mut self, drawn: Option<OwnerAction>) -> Notice {
        if self.offer.is_some_and(|o| Some(o.action) == drawn) {
            self.offer = None;
        }
        self
    }

    /// This notice, or none when a moment already says its sentence (as its
    /// title or one of its lines) and the notice has no button of its own
    /// left: the moment is drawn as a status region, and the same sentence in
    /// the notice's status line would be announced twice. A notice that still
    /// carries a button is kept: the button is not drawn anywhere else.
    pub fn unless_said_by(self, title: &str, lines: &[String]) -> Option<Notice> {
        let said = self.text == title || lines.contains(&self.text);
        (self.offer.is_some() || !said).then_some(self)
    }

    /// The notice for `serve`; none when it is ready.
    pub fn of(serve: &ServeState, actionable: bool) -> Option<Notice> {
        if serve.is_ready() {
            return None;
        }
        Some(Notice {
            text: strings::serve_state_label(serve),
            tone: serve.connection_status().tone(),
            offer: serve
                .owner_action()
                .filter(|_| actionable)
                .map(|action| Offer {
                    action,
                    label: strings::owner_action_label(action),
                }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tole_desktop_model::ServeFailure;

    fn running() -> ServeState {
        ServeState::Running {
            version: "1.2".into(),
        }
    }

    #[test]
    fn a_ready_serve_has_no_notice() {
        assert_eq!(Notice::of(&running(), true), None);
        let attached = ServeState::Attached {
            version: "1.2".into(),
        };
        assert_eq!(Notice::of(&attached, true), None);
    }

    #[test]
    fn a_serve_that_is_not_ready_says_so_in_the_models_words_and_tone() {
        let restarting = ServeState::Restarting {
            attempt: 2,
            retry_in: Duration::from_secs(4),
        };
        for serve in [
            ServeState::Starting,
            restarting,
            ServeState::Stopping,
            ServeState::Stopped,
            ServeState::Failed(ServeFailure::BinaryNotFound),
        ] {
            let notice = Notice::of(&serve, true).expect("a notice");
            assert_eq!(notice.text, strings::serve_state_label(&serve));
            assert_eq!(notice.tone, serve.connection_status().tone());
        }
    }

    #[test]
    fn the_button_is_the_one_the_model_calls_for_and_only_with_an_app_behind() {
        let gave_up = ServeState::Failed(ServeFailure::GaveUp {
            attempts: 6,
            detail: "exit 1".into(),
        });
        let offer = Notice::of(&gave_up, true).unwrap().offer.expect("a button");
        assert_eq!(offer.action, gave_up.owner_action().unwrap());
        assert_eq!(offer.label, strings::owner_action_label(offer.action));
        assert_eq!(Notice::of(&gave_up, false).unwrap().offer, None);
        assert_eq!(Notice::of(&ServeState::Starting, true).unwrap().offer, None);
    }

    #[test]
    fn a_button_that_a_moment_draws_is_dropped_and_any_other_stays() {
        let gave_up = ServeState::Failed(ServeFailure::GaveUp {
            attempts: 6,
            detail: "exit 1".into(),
        });
        let own = gave_up.owner_action().unwrap();
        let other = [OwnerAction::Retry, OwnerAction::RestartServe]
            .into_iter()
            .find(|a| *a != own)
            .unwrap();
        let notice = Notice::of(&gave_up, true).unwrap();
        assert_eq!(notice.clone().unless_drawn_as(Some(own)).offer, None);
        assert_eq!(notice.clone().unless_drawn_as(Some(other)), notice);
        assert_eq!(notice.clone().unless_drawn_as(None), notice);
        // The words and the tone never change.
        let dropped = notice.clone().unless_drawn_as(Some(own));
        assert_eq!((dropped.text, dropped.tone), (notice.text, notice.tone));
    }

    #[test]
    fn a_notice_the_moment_already_says_is_dropped_unless_it_keeps_a_button() {
        let stopped = Notice::of(&ServeState::Stopped, true).unwrap();
        let line = |s: &str| s.to_owned();
        // As the title, or as any line.
        assert_eq!(stopped.clone().unless_said_by("Tole is stopped", &[]), None);
        let lines = [line("Else"), line("Tole is stopped")];
        assert_eq!(stopped.clone().unless_said_by("Title", &lines), None);
        // Other words are left alone.
        let other = [line("Tole is not running.")];
        assert_eq!(
            stopped.clone().unless_said_by("Title", &other),
            Some(stopped.clone())
        );
        // A button that is still drawn here keeps the notice, words and all.
        let gave_up = ServeState::Failed(ServeFailure::GaveUp {
            attempts: 6,
            detail: "exit 1".into(),
        });
        let with_button = Notice::of(&gave_up, true).unwrap();
        let said = [with_button.text.clone()];
        assert_eq!(
            with_button.clone().unless_said_by("Title", &said),
            Some(with_button)
        );
    }

    #[test]
    fn the_last_words_of_a_serve_reach_the_notice_clean_and_cut() {
        use tole_desktop_model::is_hidden_char;
        let hostile = format!("\u{202e}boom\u{200b}\n\u{7}{}", "y".repeat(3_000));
        for serve in [
            ServeState::Failed(ServeFailure::StartFailed {
                detail: hostile.clone(),
            }),
            ServeState::Failed(ServeFailure::GaveUp {
                attempts: 3,
                detail: hostile.clone(),
            }),
            ServeState::Failed(ServeFailure::DirectoryNotPrivate {
                path: hostile.clone(),
                reason: hostile.clone(),
            }),
        ] {
            let text = Notice::of(&serve, true).unwrap().text;
            assert!(!text.chars().any(is_hidden_char), "{text:?}");
            assert!(text.contains("boom"), "{text:?}");
            assert!(text.chars().count() < 600, "{} chars", text.chars().count());
        }
    }
}
