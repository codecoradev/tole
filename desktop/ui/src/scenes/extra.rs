//! The scenes the model's captures do not reach.

use std::time::Duration;

use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{
    Action, ConnectionStatus, PrefsAction, ServeFailure, ServeState, ShellState, SidebarTab,
    StatusFilter, TaskGroupKey,
};

use super::{model_of, Scene};
use crate::model::ShellModel;

const HOME: &str = "s2-home.png";

fn scene(name: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board: HOME,
        model,
        focus: None,
    }
}

fn preview() -> ShellModel {
    model_of(ShellState::placeholder())
}

fn connected() -> ShellModel {
    let mut m = preview();
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m
}

/// The sidebar, the notice and the usage gauge in the states they have.
pub fn scenes() -> Vec<Scene> {
    let mut needs_you = preview();
    needs_you.set_tab(SidebarTab::NeedsYou);

    let mut working = preview();
    working.toggle_status(StatusFilter::Working);

    let mut no_match = preview();
    no_match.search.replace_text("zzzz-no-such-task");
    no_match.search_changed();

    let mut folded = preview();
    if let Some(TaskGroupKey::Folder(id)) = folded.sidebar_view().groups.first().map(|g| g.key) {
        folded.toggle_group(id);
    }

    let mut unknown = connected();
    unknown.groups = None;

    let mut empty = connected();
    empty.groups = Some(Vec::new());

    let mut wide = preview();
    wide.prefs.apply(PrefsAction::ResizeSidebar {
        width: u32::MAX,
        window_width: u32::MAX,
    });

    let mut usage = connected();
    usage.usage = Some(PanelUsage {
        context_permille: Some(480),
        ..PanelUsage::default()
    });

    vec![
        scene("sidebar-needs-you", needs_you),
        scene("sidebar-filter-working", working),
        scene("sidebar-no-match", no_match),
        scene("sidebar-folded-group", folded),
        scene("sidebar-unknown-list", unknown),
        scene("sidebar-empty-list", empty),
        scene("sidebar-widest", wide),
        scene("usage-gauge", usage),
        notice("notice-starting", ServeState::Starting, false),
        notice(
            "notice-restarting",
            ServeState::Restarting {
                attempt: 2,
                retry_in: Duration::from_secs(4),
            },
            true,
        ),
        notice(
            "notice-failed",
            ServeState::Failed(ServeFailure::GaveUp {
                attempts: 6,
                detail: "exit 1".to_owned(),
            }),
            true,
        ),
    ]
}

/// A window whose serve is in `serve`, with a button on the notice when
/// `actionable` (there is an app behind the window to press it on).
fn notice(name: &'static str, serve: ServeState, actionable: bool) -> Scene {
    let mut m = preview();
    m.dispatch(Action::SetConnectionStatus(serve.connection_status()));
    m.serve = Some(serve);
    m.actionable = actionable;
    scene(name, m)
}
