//! The scenes of the Automations page: the states of the GPUI page's scenes
//! (`automations-page-*`), drawn here inside the whole window, compared with
//! board S6, and a hostile one. A scene is the shell on the Automations
//! section, connected, with the page the host's driver would give.

use tole_desktop_model::{Action, AutomationsView, ConnectionStatus, Section, ShellState};

use super::fixtures;
use crate::model::ShellModel;
use crate::scenes::{model_of, Scene};

/// The board the page is compared with.
const BOARD: &str = "s6-automations.png";

/// The shell on the Automations section with `view` on the page.
pub fn shell(view: AutomationsView) -> ShellModel {
    let mut m = model_of(ShellState::placeholder());
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m.dispatch(Action::SelectSection(Section::Automations));
    m.set_automations(view);
    m
}

fn scene(name: &'static str, view: AutomationsView) -> Scene {
    Scene {
        name,
        board: BOARD,
        model: shell(view),
        focus: None,
    }
}

/// Every scene of the page, in the order they are listed.
pub fn scenes() -> Vec<Scene> {
    let history = fixtures::with_history("nightly", fixtures::runs());
    vec![
        scene("automations-table", fixtures::read(fixtures::jobs())),
        scene("automations-unknown", AutomationsView::default()),
        scene("automations-empty", fixtures::read(Vec::new())),
        scene("automations-history", history),
        scene("automations-history-partial", fixtures::partial_history()),
        scene("automations-history-failed", fixtures::history_failed()),
        scene("automations-failed", fixtures::failed()),
        scene("automations-stale", fixtures::stale()),
        scene("automations-left-out", fixtures::left_out()),
        scene("automations-notice", fixtures::refused()),
        scene("automations-busy", fixtures::busy()),
        scene("automations-no-scheduler", fixtures::no_scheduler()),
        scene("automations-hostile", fixtures::hostile()),
    ]
}
