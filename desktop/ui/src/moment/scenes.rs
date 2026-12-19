//! The scenes of the moments: every moment that takes the page (board S1), the
//! two that sit above a page as a card (board S12), a button with and without
//! an app behind it, and one with hostile text.
//!
//! A scene is the shell of a host that takes part in moments
//! (`ShellModel::moments`) with the state the moment is made from: the serve's
//! state, the reads, the folders. The moment itself is the model's; nothing
//! here decides what it says.

use std::time::Duration;

use tole_desktop_model::{
    Action, ConnectionStatus, Read, ReadSource, Reads, Section, ServeFailure, ServeState,
    ShellState,
};

use super::fixtures;
use crate::approvals::fixtures::{decided_three, known, waiting_three, NOW};
use crate::model::ShellModel;
use crate::scenes::{model_of, Scene};

/// The board of the pages (the first-setup page).
const SETUP: &str = "s1-setup.png";
/// The board of the connection part of the recovery moments.
const MOMENTS: &str = "s12-moments.png";

fn scene(name: &'static str, board: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board,
        model,
        focus: None,
    }
}

/// A state with one folder of the owner's and `status` for the connection.
fn state(status: ConnectionStatus, folder: Option<&str>) -> ShellState {
    let mut s = ShellState::new();
    if let Some(name) = folder {
        s.apply(Action::AddFolder {
            name: name.to_owned(),
            path: fixtures::FOLDER_PATH.to_owned(),
        });
    }
    s.apply(Action::SetConnectionStatus(status));
    s
}

/// A window of a host that takes part in moments: `serve` is what the
/// supervisor says (`None`: no state of a serve, only the status), `actionable`
/// says whether there is an app to press a button on.
fn window(state: ShellState, serve: Option<ServeState>, actionable: bool) -> ShellModel {
    let mut m = model_of(state);
    m.serve = serve;
    m.actionable = actionable;
    m.moments = Some(Reads::none());
    m
}

/// A window on the owner's folder whose serve is in `serve`.
fn serve_window(serve: ServeState, actionable: bool) -> ShellModel {
    let status = serve.connection_status();
    window(
        state(status, Some(fixtures::FOLDER)),
        Some(serve),
        actionable,
    )
}

fn gave_up() -> ServeState {
    ServeState::Failed(ServeFailure::GaveUp {
        attempts: 6,
        detail: "exit 1".to_owned(),
    })
}

fn restarting() -> ServeState {
    ServeState::Restarting {
        attempt: 2,
        retry_in: Duration::from_secs(4),
    }
}

/// The Approvals page with rows read some time ago: what a card sits above.
fn approvals_page(mut m: ShellModel) -> ShellModel {
    m.dispatch(Action::SelectSection(Section::Approvals));
    m.now_ms = NOW;
    m.approvals.queue = known(waiting_three(), decided_three());
    m.sync_approvals_badge();
    m
}

/// Every scene of the moments.
pub fn scenes() -> Vec<Scene> {
    let running = ServeState::Running {
        version: "1.2".to_owned(),
    };
    let stale = Reads::none()
        .with(ReadSource::Tasks, Read::Current)
        .with(ReadSource::Approvals, Read::Failed)
        .with(ReadSource::SkillsAndTools, Read::Failed);
    let mut stale_card = approvals_page(window(
        state(ConnectionStatus::Connected, Some(fixtures::FOLDER)),
        Some(running),
        true,
    ));
    stale_card.moments = Some(stale);
    let hostile_name = state(ConnectionStatus::Unreachable, Some(&fixtures::hostile()));
    let hostile_page = window(
        hostile_name,
        Some(ServeState::Failed(ServeFailure::StartFailed {
            detail: fixtures::hostile(),
        })),
        true,
    );
    vec![
        scene(
            "moment-page-starting",
            SETUP,
            serve_window(ServeState::Starting, true),
        ),
        scene(
            "moment-page-connecting",
            SETUP,
            window(
                state(ConnectionStatus::Connecting, Some(fixtures::FOLDER)),
                None,
                true,
            ),
        ),
        scene(
            "moment-page-stopping",
            SETUP,
            serve_window(ServeState::Stopping, true),
        ),
        scene(
            "moment-page-stopped",
            SETUP,
            serve_window(ServeState::Stopped, true),
        ),
        scene(
            "moment-page-not-signed-in",
            SETUP,
            serve_window(
                ServeState::Failed(ServeFailure::CredentialUnavailable),
                true,
            ),
        ),
        scene(
            "moment-page-failed-button",
            SETUP,
            serve_window(gave_up(), true),
        ),
        scene(
            "moment-page-failed-no-app",
            SETUP,
            serve_window(gave_up(), false),
        ),
        scene(
            "moment-page-unreachable",
            SETUP,
            window(
                state(ConnectionStatus::Unreachable, Some(fixtures::FOLDER)),
                None,
                true,
            ),
        ),
        scene(
            "moment-page-nothing-configured",
            SETUP,
            window(
                state(ConnectionStatus::Connected, None),
                Some(ServeState::Running {
                    version: "1.2".to_owned(),
                }),
                true,
            ),
        ),
        scene("moment-page-hostile", SETUP, hostile_page),
        scene(
            "moment-card-reconnecting",
            MOMENTS,
            approvals_page(serve_window(restarting(), true)),
        ),
        scene("moment-card-stale", MOMENTS, stale_card),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use tole_desktop_model::Placement;

    #[test]
    fn names_are_unique_and_prefixed() {
        let all = scenes();
        let names: HashSet<_> = all.iter().map(|s| s.name).collect();
        assert_eq!(names.len(), all.len());
        assert!(all.iter().all(|s| s.name.starts_with("moment-")));
    }

    #[test]
    fn every_scene_is_a_window_that_takes_part_with_a_moment_to_draw() {
        for s in scenes() {
            let view = s
                .model
                .moment_view()
                .unwrap_or_else(|| panic!("{} has no moment", s.name));
            let want = if s.name.starts_with("moment-card") {
                Placement::Card
            } else {
                Placement::Page
            };
            assert_eq!(view.placement(), want, "{}", s.name);
        }
    }

    #[test]
    fn the_scenes_reach_every_moment_that_takes_the_page_and_both_cards() {
        use tole_desktop_model::Moment;
        let kinds: Vec<Moment> = scenes()
            .iter()
            .filter_map(|s| s.model.moment_view())
            .map(|v| v.moment)
            .collect();
        let has = |f: fn(&Moment) -> bool| kinds.iter().any(f);
        assert!(has(|m| matches!(m, Moment::Starting)));
        assert!(has(|m| matches!(m, Moment::Connecting)));
        assert!(has(|m| matches!(m, Moment::Stopping)));
        assert!(has(|m| matches!(m, Moment::Stopped)));
        assert!(has(|m| matches!(m, Moment::NotSignedIn)));
        assert!(has(|m| matches!(m, Moment::Failed)));
        assert!(has(|m| matches!(m, Moment::Unreachable)));
        assert!(has(|m| matches!(m, Moment::NothingConfigured)));
        assert!(has(|m| matches!(m, Moment::Reconnecting { .. })));
        assert!(has(|m| matches!(m, Moment::Stale { .. })));
    }
}
