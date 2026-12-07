//! The keyboard order of the whole shell: real Tab presses through a Rune
//! runtime, compared with the order the model defines (`ShellState::tab_order`
//! for the toggle, the sections and the page, `SidebarView::stops` for the
//! list). The views add no stop of their own and drop none.

mod common;

use common::{focus as focus_on, press, runtime, tab, Tree};
use tole_desktop_model::{
    starters, Action, ConnectionStatus, FocusTarget, HomeStop, Section, ShellState, SidebarStop,
    SidebarTab, StatusFilter, TaskGroupKey,
};
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::{keys, ShellModel};

fn preview() -> ShellModel {
    sampled(ShellState::placeholder())
}

fn connected() -> ShellModel {
    let mut m = preview();
    m.dispatch(Action::SetConnectionStatus(ConnectionStatus::Connected));
    m
}

/// The keys Tab must visit, in the model's order.
fn expected(m: &ShellModel) -> Vec<String> {
    focus::order(m)
        .iter()
        .filter_map(|s| focus::key(s, m))
        .collect()
}

/// Tabs through the whole shell and returns the focused key after each press.
fn walk(m: ShellModel) -> (Vec<String>, Vec<String>) {
    let want = expected(&m);
    let mut rt = runtime(m);
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    // One more press leaves the order: it wraps to the first stop or past the
    // window, never to a stop the model does not list.
    tab(&mut rt, false);
    let after = Tree::of(&rt).focused_key();
    assert!(
        after.is_none() || after.as_deref() == want.first().map(String::as_str),
        "an extra stop after the last: {after:?}"
    );
    (seen, want)
}

fn check(m: ShellModel) {
    let (seen, want) = walk(m);
    assert_eq!(seen, want);
}

#[test]
fn the_preview_is_walked_in_the_models_order() {
    check(preview());
}

#[test]
fn a_connected_window_ends_on_the_last_starter_card_after_the_box_and_start() {
    let m = connected();
    let order = focus::order(&m);
    assert_eq!(
        order.last(),
        Some(&Stop::Home(HomeStop::Starter(starters().len() - 1)))
    );
    let at = |stop: HomeStop| order.iter().position(|s| *s == Stop::Home(stop)).unwrap();
    assert!(at(HomeStop::Composer) < at(HomeStop::Start));
    assert!(at(HomeStop::Start) < at(HomeStop::Starter(0)));
    check(m);
}

#[test]
fn a_hidden_sidebar_drops_the_list_stops_and_keeps_the_rest() {
    let mut m = preview();
    m.dispatch(Action::ToggleSidebar);
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Sidebar(_))));
    check(m);
}

#[test]
fn a_folded_group_takes_its_rows_out_of_the_order() {
    let mut m = preview();
    let folder = m
        .sidebar_view()
        .groups
        .iter()
        .find_map(|g| match g.key {
            TaskGroupKey::Folder(id) if !g.rows.is_empty() => Some(id),
            _ => None,
        })
        .expect("a folder with rows");
    let before = focus::order(&m).len();
    m.toggle_group(folder);
    assert!(focus::order(&m).len() < before);
    check(m);
}

#[test]
fn the_filter_is_one_stop_and_the_chip_that_is_on_is_where_tab_lands() {
    let mut m = preview();
    m.toggle_status(StatusFilter::Done);
    let want = expected(&m);
    assert!(want.contains(&keys::status_filter(StatusFilter::Done)));
    assert!(!want.contains(&keys::status_filter(StatusFilter::Working)));
    check(m);
}

#[test]
fn the_needs_you_tab_changes_the_rows_and_so_the_order() {
    let mut m = preview();
    m.set_tab(SidebarTab::NeedsYou);
    check(m);
}

#[test]
fn a_search_that_leaves_nothing_leaves_only_the_fixed_stops() {
    let mut m = preview();
    m.search.replace_text("zzzz-no-such-task");
    m.search_changed();
    let order = focus::order(&m);
    assert!(!order.iter().any(|s| matches!(
        s,
        Stop::Sidebar(SidebarStop::Row(_) | SidebarStop::Group(_))
    )));
    check(m);
}

#[test]
fn an_unknown_list_has_the_search_the_filter_and_the_tabs_only() {
    let mut m = ShellModel::new(ShellState::placeholder());
    m.groups = None;
    let sidebar: Vec<_> = focus::order(&m)
        .into_iter()
        .filter(|s| matches!(s, Stop::Sidebar(_)))
        .collect();
    assert_eq!(sidebar.len(), 2 + SidebarTab::ALL.len());
    check(m);
}

#[test]
fn the_notice_button_is_a_stop_after_the_list_and_before_the_page() {
    let scene = tole_rune_ui::scenes::all()
        .into_iter()
        .find(|s| s.name == "notice-failed")
        .expect("the failed-serve scene");
    let m = scene.model;
    let order = focus::order(&m);
    let notice = order
        .iter()
        .position(|s| *s == Stop::Notice)
        .expect("a stop");
    let last_list = order
        .iter()
        .rposition(|s| matches!(s, Stop::Sidebar(_)))
        .expect("the list");
    let first_page = order.iter().position(|s| matches!(s, Stop::Page(_)));
    assert!(last_list < notice);
    assert!(first_page.is_none_or(|p| notice < p));
    check(m);
}

#[test]
fn another_section_has_no_page_stops_the_shell_does_not_draw() {
    let mut m = preview();
    m.dispatch(Action::SelectSection(Section::Approvals));
    check(m);
}

#[test]
fn the_toggle_the_sections_and_the_page_are_the_models_own_list_in_the_models_own_order() {
    // The model's `tab_order` is the source for these stops; the join only
    // inserts the list between the rail and the page.
    let m = connected();
    let model: Vec<FocusTarget> = m
        .state
        .tab_order()
        .into_iter()
        .filter(|t| !matches!(t, FocusTarget::Folder(_)))
        .collect();
    let ours: Vec<FocusTarget> = focus::order(&m)
        .into_iter()
        .filter_map(|s| match s {
            Stop::Toggle => Some(FocusTarget::SidebarToggle),
            Stop::Section(s) => Some(FocusTarget::Section(s)),
            Stop::Page(t) => Some(t),
            Stop::Home(HomeStop::Folder(id)) => Some(FocusTarget::HomeFolder(id)),
            Stop::Home(HomeStop::Start) => Some(FocusTarget::HomeStart),
            // The box and the cards are the Rune window's own stops.
            Stop::Home(HomeStop::Composer | HomeStop::Starter(_))
            | Stop::Sidebar(_)
            | Stop::Notice
            | Stop::Approvals(_)
            | Stop::Automation(_)
            | Stop::Task(_)
            | Stop::Settings(_)
            | Stop::SkillsCopy(_) => None,
            // The gear is the shell's own stop, between the rail and the list.
            Stop::SettingsGear => None,
        })
        .collect();
    assert_eq!(ours, model);
}

#[test]
fn shift_tab_walks_back_and_a_press_does_not_move_the_order() {
    let mut rt = runtime(preview());
    for _ in 0..3 {
        tab(&mut rt, false);
    }
    let third = Tree::of(&rt).focused_key().unwrap();
    tab(&mut rt, true);
    tab(&mut rt, false);
    assert_eq!(Tree::of(&rt).focused_key().as_deref(), Some(third.as_str()));
    // Selecting a section changes the page, not where Tab goes next: the
    // order before the press, less the stops of the page that went, is the
    // order after it, and Tab then walks that order.
    let before = focus::order(&rt.state.shell);
    press(&mut rt, &keys::section(Section::Approvals));
    let after = focus::order(&rt.state.shell);
    assert_eq!(rt.state.shell.state.section, Section::Approvals);
    let kept: Vec<Stop> = before
        .into_iter()
        .filter(|s| !matches!(s, Stop::Page(_) | Stop::Home(_) | Stop::Approvals(_)))
        .collect();
    let rest: Vec<Stop> = after
        .iter()
        .filter(|s| !matches!(s, Stop::Page(_) | Stop::Home(_) | Stop::Approvals(_)))
        .cloned()
        .collect();
    assert_eq!(rest, kept, "only the page's own stops change");
    let want: Vec<String> = after
        .iter()
        .filter_map(|s| focus::key(s, &rt.state.shell))
        .collect();
    assert_eq!(want.first().map(String::as_str), Some(keys::SIDEBAR_TOGGLE));
    focus_on(&mut rt, keys::SIDEBAR_TOGGLE);
    let mut seen = vec![keys::SIDEBAR_TOGGLE.to_owned()];
    for _ in 1..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want, "Tab walks the order after the press");
}

#[test]
fn the_quick_chats_header_is_a_stop_the_model_lists_though_it_has_nothing_to_fold() {
    let m = preview();
    let quick = Stop::Sidebar(SidebarStop::Group(TaskGroupKey::QuickChats));
    assert!(focus::order(&m).contains(&quick));
    let key = keys::group(TaskGroupKey::QuickChats);
    let (seen, _) = walk(m);
    assert!(seen.contains(&key), "Tab reaches {key}");
}

#[test]
fn the_approvals_page_adds_the_models_page_stops_after_the_shells() {
    use tole_desktop_model::approvals::{page_stops, PageStop};
    let m = tole_rune_ui::scenes::all()
        .into_iter()
        .find(|s| s.name == "approvals-page-three-waiting")
        .expect("the scene")
        .model;
    let order = focus::order(&m);
    let page: Vec<PageStop> = order
        .iter()
        .filter_map(|s| match s {
            Stop::Approvals(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    let rows = m.approvals.queue.rows(m.approvals.tab(), m.now_ms);
    let card = m.approvals.queue.selected_card(m.now_ms);
    assert_eq!(page, page_stops(&rows, card.as_ref()));
    // They come last, and Tab walks the order as a whole.
    let first = order.iter().position(|s| matches!(s, Stop::Approvals(_)));
    assert!(order[first.unwrap()..]
        .iter()
        .all(|s| matches!(s, Stop::Approvals(_))));
    check(m);
}

/// The task page's stops are the model's `task_stops`, in its order: real Tab
/// presses visit them after the rail and the list, and the section's own page
/// stops are gone while a task is shown.
#[test]
fn a_shown_task_is_visited_in_the_models_task_order() {
    use tole_desktop_model::task::{task_stops, PanelShown, PanelTab, StopsOf, TaskStop};
    use tole_rune_ui::task::fixtures::{finished, working};

    let mut m = preview();
    let (t1, t2) = ("t-1".to_owned(), "t-2".to_owned());
    let (first, second) = (working().sim(false), finished().sim(false));
    m.task
        .preview(vec![(t1.clone(), first), (t2, second)], Some(&t1));
    let mut rt = runtime(m);
    let shell = &rt.state.shell;
    let order = focus::order(shell);
    assert!(!order.iter().any(|s| matches!(s, Stop::Page(_))));
    let ours: Vec<_> = order
        .iter()
        .filter_map(|s| match s {
            Stop::Task(t) => Some(*t),
            _ => None,
        })
        .collect();
    let first_view = shell.task.view(&t1).expect("a view").clone();
    let model = task_stops(&StopsOf {
        tabs: 2,
        view: &first_view,
        away: false,
        can_send: false,
        images: &[],
        card: None,
        panel: PanelShown::default(),
    });
    assert_eq!(ours, model, "the page's stops are the model's");
    // The stops are the shown task's (t-1 is running), not the other's (t-2 is
    // done and has no Stop): both tabs, their close buttons and the composer.
    for stop in [
        TaskStop::Tab(0),
        TaskStop::Tab(1),
        TaskStop::CloseTab(0),
        TaskStop::CloseTab(1),
        TaskStop::NewTab,
        TaskStop::Stop,
        TaskStop::Composer,
        TaskStop::PanelToggle,
        TaskStop::PanelTab(PanelTab::Files),
        TaskStop::PanelTab(PanelTab::Usage),
    ] {
        assert!(ours.contains(&stop), "{stop:?} missing from {ours:?}");
    }
    assert!(!ours.contains(&TaskStop::Tab(2)), "only two tasks are open");
    let want: Vec<String> = order.iter().filter_map(|s| focus::key(s, shell)).collect();
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(&mut rt, false);
        seen.push(Tree::of(&rt).focused_key().unwrap_or_default());
    }
    assert_eq!(seen, want);
}

#[test]
fn the_box_is_a_stop_and_typed_words_take_the_cards_out_of_the_order() {
    let mut m = connected();
    m.home.words.replace_text("my own words");
    let order = focus::order(&m);
    assert!(order.contains(&Stop::Home(HomeStop::Composer)));
    assert!(order.contains(&Stop::Home(HomeStop::Start)));
    assert!(!order
        .iter()
        .any(|s| matches!(s, Stop::Home(HomeStop::Starter(_)))));
    check(m);
}

#[test]
fn a_start_that_is_out_takes_start_out_of_the_order_and_keeps_the_box() {
    let mut m = connected();
    m.home.words.replace_text("go");
    m.request_start();
    assert!(m.starting());
    let order = focus::order(&m);
    assert!(!order.contains(&Stop::Home(HomeStop::Start)));
    assert!(order.contains(&Stop::Home(HomeStop::Composer)));
    check(m);
}
