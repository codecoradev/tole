//! The keyboard order of the whole shell, from the model's two orders.
//!
//! The model has two lists: `ShellState::tab_order` (the sidebar toggle, the
//! sections and folders of the GPUI sidebar, then a page's own controls) and
//! `SidebarView::stops` (the search, the filter, the tabs, the groups and the
//! rows of the list). The Rune shell draws both, the sections in the rail and
//! the folders as group headers of the list, so the order Tab must follow is
//! the toggle, the rail, the list, then the page. This module joins them; the
//! page's stops are the model's, untouched. The stops it adds are the notice's
//! button while there is one and a moment's button while there is one (a
//! moment draws the button of the same action, the notice then does not, so
//! there is one stop for one action): the model has no stop for them, and the
//! GPUI window gives the notice's one by its place in the tree (above the
//! page, below the list), which is the place both have here too. A moment
//! that takes the page (`Placement::Page`) leaves none of the page's own stops
//! in the order, as the page is not drawn.
//!
//! The model has no single list for that join (its `FocusTarget` has no
//! variant for a list stop, and `tab_order` drops the sections when the
//! sidebar is hidden, where the rail stays): that is an open item of the F3
//! report. A test in `tests/focus_order.rs` drives real Tab presses through a
//! Rune runtime and compares them with this order.

use std::cell::Cell;

use tole_desktop_model::approvals::PageStop;
use tole_desktop_model::discussions::DiscussionStop;
use tole_desktop_model::settings::SettingsStop;
use tole_desktop_model::task::{card_id, task_card, TaskStop};
use tole_desktop_model::{
    home_stops, AutomationsStop, FocusTarget, HomeStop, MomentView, Placement, Section, SidebarStop,
};

use crate::keys;
use crate::model::ShellModel;
use crate::moment::press_of;
use crate::notice::Notice;

/// One stop of the shell.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Stop {
    /// The header button that shows or hides the sidebar.
    Toggle,
    /// A tile of the rail.
    Section(Section),
    /// A control of the sidebar list.
    Sidebar(SidebarStop),
    /// The button of the notice (not in the model's order).
    Notice,
    /// The button of a moment (not in the model's order; the notice's is not
    /// drawn while it is, see `moment::state`).
    Moment,
    /// A control of the page (the model's `FocusTarget`, as it gives it).
    Page(FocusTarget),
    /// A control of the home page, by the model's `home_stops` (the box and the
    /// starter cards are not in `FocusTarget`, which the GPUI window keeps).
    Home(HomeStop),
    /// A control of the Approvals page or of its card (the model's `PageStop`,
    /// from `approvals::page_stops`: the model's `FocusTarget` has no variant
    /// for them, as the queue is not part of `ShellState`).
    Approvals(PageStop),
    /// A control of the Automations page, in the model's own order for it
    /// (`automations_stops`; its stops name a row by id, which `FocusTarget`,
    /// a `Copy` type, cannot).
    Automation(AutomationsStop),
    /// A control of the task page, by the model's `task_stops`.
    Task(TaskStop),
    /// A control of the Discussions page, in the model's own order for it
    /// (`DiscussionsPage::stops`; its stops name a row by id and a helper by
    /// name, which `FocusTarget`, a `Copy` type, cannot).
    Discussion(DiscussionStop),
    /// A control of the Settings pages, by the model's `SettingsState::stops`.
    Settings(SettingsStop),
    /// The `n`-th "Copy the command" button of the Skills and tools page, in
    /// the order of the model's `SkillsPane::copy_offers` (the model's
    /// `FocusTarget` is `Copy` and holds no offers).
    SkillsCopy(usize),
}

thread_local! {
    static ORDERS: Cell<usize> = const { Cell::new(0) };
}

/// How many times this thread has made the order (a counter for the test that
/// proves a view build makes it once, `tests/focus_cost.rs`).
pub fn orders_made() -> usize {
    ORDERS.with(Cell::get)
}

/// The stops Tab visits, first to last.
pub fn order(m: &ShellModel) -> Vec<Stop> {
    let moment = m.moment_view();
    let notice = m.notice_with(moment.as_ref());
    order_with(m, moment.as_ref(), notice.as_ref())
}

/// [`order`] for a moment and a notice already made (a build makes them once).
/// A moment that takes the page leaves no control of the page in the order;
/// its own button, when it draws one, is the one stop it adds.
pub(crate) fn order_with(
    m: &ShellModel,
    moment: Option<&MomentView>,
    notice: Option<&Notice>,
) -> Vec<Stop> {
    ORDERS.with(|n| n.set(n.get() + 1));
    let mut stops = vec![Stop::Toggle];
    stops.extend(Section::RAIL.iter().map(|s| Stop::Section(*s)));
    if m.state.sidebar_visible() {
        let view = m.sidebar_view();
        stops.extend(view.stops(&m.prefs).into_iter().map(Stop::Sidebar));
    }
    if notice.is_some_and(|n| n.offer.is_some()) {
        stops.push(Stop::Notice);
    }
    if press_of(moment, m.actionable).is_some() {
        stops.push(Stop::Moment);
    }
    if moment.is_some_and(|v| v.placement() == Placement::Page) {
        // The moment is the page: none of the page's own controls is drawn.
        return stops;
    }
    if m.settings.page.is_open() {
        // The Settings replace the page of the section and the task page.
        stops.extend(m.settings.page.stops().into_iter().map(Stop::Settings));
        return stops;
    }
    if let Some(shown) = m.task.shown() {
        // The task page replaces the page of the section: its controls are
        // the model's `task_stops`, and the section's own are not drawn.
        let card = task_card(&m.approvals.queue, shown, m.now_ms).map(|c| c.stops());
        let folder = m.task_folder(shown).is_some();
        stops.extend(m.task.stops(card, folder).into_iter().map(Stop::Task));
        return stops;
    }
    stops.extend(
        m.state
            .tab_order()
            .into_iter()
            .filter_map(|target| match target {
                FocusTarget::SidebarToggle
                | FocusTarget::Section(_)
                | FocusTarget::Folder(_)
                | FocusTarget::HomeFolder(_)
                | FocusTarget::HomeStart => None,
                page => Some(Stop::Page(page)),
            }),
    );
    if m.state.section == Section::NewTask {
        let stops_of = home_stops(&m.state, &m.home.words.text, m.home.starting());
        stops.extend(stops_of.into_iter().map(Stop::Home));
    }
    if m.state.section == Section::Approvals {
        stops.extend(m.approvals.stops(m.now_ms).into_iter().map(Stop::Approvals));
    }
    if m.state.section == Section::Automations {
        stops.extend(m.automations.stops().into_iter().map(Stop::Automation));
    }
    if m.state.section == Section::Discussions {
        stops.extend(m.discussions.page.stops().into_iter().map(Stop::Discussion));
    }
    if m.state.section == Section::SkillsAndTools {
        stops.extend((0..m.skills.pane.copy_offers().len()).map(Stop::SkillsCopy));
    }
    stops
}

/// The element key of a stop, as the views set it; `None` for a page control
/// the shell does not draw.
pub fn key(stop: &Stop, m: &ShellModel) -> Option<String> {
    Some(match stop {
        Stop::Toggle => keys::SIDEBAR_TOGGLE.to_owned(),
        Stop::Section(s) => keys::section(*s),
        Stop::Sidebar(SidebarStop::Search) => keys::SEARCH_INPUT.to_owned(),
        Stop::Sidebar(SidebarStop::Filter) => keys::filter_stop(&m.filter),
        Stop::Sidebar(SidebarStop::Tab(t)) => keys::tab(*t),
        Stop::Sidebar(SidebarStop::Group(g)) => keys::group(*g),
        Stop::Sidebar(SidebarStop::Row(id)) => keys::row(id),
        Stop::Home(HomeStop::Folder(id)) => keys::home_folder(*id),
        Stop::Home(HomeStop::Composer) => keys::HOME_INPUT.to_owned(),
        Stop::Home(HomeStop::Start) => keys::HOME_START.to_owned(),
        Stop::Home(HomeStop::Starter(at)) => keys::home_starter(*at),
        Stop::Notice => keys::NOTICE_ACTION.to_owned(),
        Stop::Moment => crate::moment::keys::ACTION.to_owned(),
        Stop::Approvals(stop) => return crate::approvals::keys::of_stop(stop, m),
        Stop::Automation(s) => return crate::automations::keys::stop(s, m),
        Stop::Page(FocusTarget::SkillsTab(t)) => crate::skills::keys::tab(*t),
        Stop::Page(FocusTarget::SkillsRefresh) => crate::skills::keys::REFRESH.to_owned(),
        Stop::Discussion(s) => return crate::discussions::keys::stop(s, m),
        Stop::Task(stop) => {
            let task = m.task.shown()?;
            let card = card_id(&m.approvals.queue, task);
            crate::task::keys::of_stop(*stop, task, card.as_deref())?
        }
        Stop::Settings(stop) => crate::settings::keys::of_stop(*stop),
        Stop::SkillsCopy(at) => crate::skills::keys::copy(*at),
        Stop::Page(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Action, ShellState};

    #[test]
    fn the_toggle_is_first_then_the_rail_then_the_list_then_the_page() {
        let m = ShellModel::new(ShellState::placeholder());
        let order = order(&m);
        assert_eq!(order[0], Stop::Toggle);
        for (i, s) in Section::RAIL.iter().enumerate() {
            assert_eq!(order[1 + i], Stop::Section(*s));
        }
        let n = 1 + Section::RAIL.len();
        assert_eq!(order[n], Stop::Sidebar(SidebarStop::Search));
        assert!(matches!(order.last(), Some(Stop::Home(_))));
    }

    #[test]
    fn where_the_model_orders_the_shell_the_join_agrees_with_it() {
        let m = ShellModel::new(ShellState::placeholder());
        let model: Vec<_> = m
            .state
            .tab_order()
            .into_iter()
            .filter(|t| matches!(t, FocusTarget::SidebarToggle | FocusTarget::Section(_)))
            .collect();
        let ours: Vec<_> = order(&m)
            .into_iter()
            .filter_map(|s| match s {
                Stop::Toggle => Some(FocusTarget::SidebarToggle),
                Stop::Section(s) => Some(FocusTarget::Section(s)),
                _ => None,
            })
            .collect();
        assert_eq!(ours, model);
    }

    #[test]
    fn a_hidden_sidebar_leaves_the_list_but_the_rail_stays() {
        let mut m = ShellModel::new(ShellState::placeholder());
        m.dispatch(Action::ToggleSidebar);
        let order = order(&m);
        assert!(order.iter().any(|s| matches!(s, Stop::Section(_))));
        assert!(!order.iter().any(|s| matches!(s, Stop::Sidebar(_))));
    }
}
