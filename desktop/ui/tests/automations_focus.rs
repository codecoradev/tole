//! The keyboard order of the Automations page: real Tab presses through a Rune
//! runtime, compared with the order the model defines (`automations_stops`:
//! each row and then its switch, the dismiss button of the notice, the links
//! to Approvals), after the rail and the list and the serve's notice, and with
//! the Enter key doing what a press does.

mod common;

use common::{focus as focus_on, runtime, tab, Tree};
use rune::{Key, KeyEvent, Mods};
use tole_desktop_model::{Action, AutomationId, AutomationsStop, FocusTarget, Section};
use tole_rune_ui::automations::{fixtures, keys, scenes, AutomationsCall};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::scenes::Scene;
use tole_rune_ui::ShellModel;

fn automation_scenes() -> Vec<Scene> {
    tole_rune_ui::scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("automations-"))
        .collect()
}

/// The keys Tab must visit, in the model's order.
fn expected(m: &ShellModel) -> Vec<String> {
    let order = focus::order(m);
    let keys: Vec<String> = order.iter().filter_map(|s| focus::key(s, m)).collect();
    assert_eq!(keys.len(), order.len(), "a stop has no key: {order:?}");
    keys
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
    tab(&mut rt, false);
    let after = Tree::of(&rt).focused_key();
    assert!(
        after.is_none() || after.as_deref() == want.first().map(String::as_str),
        "an extra stop after the last: {after:?}"
    );
    (seen, want)
}

#[test]
fn every_scene_of_the_page_is_walked_by_tab_in_the_models_order() {
    let all = automation_scenes();
    assert!(all.len() >= 10, "the page's scenes are registered");
    for scene in all {
        let (seen, want) = walk(scene.model.clone());
        assert_eq!(seen, want, "{}", scene.name);
        assert!(
            want.iter().all(|k| !k.is_empty()),
            "{}: every stop has a key",
            scene.name
        );
    }
}

#[test]
fn the_pages_stops_come_after_the_rail_the_list_and_the_notice_and_are_the_models_own() {
    let m = scenes::shell(fixtures::with_history("nightly", fixtures::runs()));
    let order = focus::order(&m);
    let first = order
        .iter()
        .position(|s| matches!(s, Stop::Automation(_)))
        .expect("the page's stops");
    assert!(order[..first]
        .iter()
        .all(|s| !matches!(s, Stop::Automation(_))));
    assert!(order[first..]
        .iter()
        .all(|s| matches!(s, Stop::Automation(_))));
    let last_shell = order
        .iter()
        .rposition(|s| matches!(s, Stop::Sidebar(_) | Stop::Section(_) | Stop::Toggle))
        .unwrap();
    assert!(last_shell < first);
    let ours: Vec<AutomationsStop> = order
        .iter()
        .filter_map(|s| match s {
            Stop::Automation(a) => Some(a.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        ours,
        m.automations.stops(),
        "the model's own list, untouched"
    );
    // Four rows with a switch each, then the one link of the run that asked.
    assert_eq!(ours.len(), 4 * 2 + 1);
    assert_eq!(ours[0], AutomationsStop::Row(AutomationId::new("nightly")));
    assert_eq!(
        ours[1],
        AutomationsStop::Switch(AutomationId::new("nightly"))
    );
    assert_eq!(
        ours.last(),
        Some(&AutomationsStop::OpenInApprovals("f2".to_owned()))
    );
}

#[test]
fn the_dismiss_button_is_a_stop_exactly_while_the_notice_is_there() {
    let m = scenes::shell(fixtures::refused());
    let order = focus::order(&m);
    let at = order
        .iter()
        .position(|s| *s == Stop::Automation(AutomationsStop::DismissNotice))
        .expect("a stop while there is a notice");
    // After the last switch, as the model orders it.
    let last_switch = order
        .iter()
        .rposition(|s| matches!(s, Stop::Automation(AutomationsStop::Switch(_))))
        .unwrap();
    assert!(last_switch < at);
    let mut m = m;
    m.automations_dismiss();
    assert!(!focus::order(&m).contains(&Stop::Automation(AutomationsStop::DismissNotice)));
}

#[test]
fn another_section_has_none_of_the_pages_stops() {
    let mut m = scenes::shell(fixtures::read(fixtures::jobs()));
    m.dispatch(Action::SelectSection(Section::Approvals));
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Automation(_))));
    m.dispatch(Action::SelectSection(Section::NewTask));
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Automation(_))));
    // And the model's own `tab_order` has nothing for it either: the page's
    // stops name rows by id, which a `Copy` target cannot.
    m.dispatch(Action::SelectSection(Section::Automations));
    assert!(m
        .state
        .tab_order()
        .iter()
        .all(|t| !matches!(t, FocusTarget::SkillsTab(_) | FocusTarget::SkillsRefresh)));
}

#[test]
fn a_list_not_read_has_no_stop_of_the_page_and_a_hidden_sidebar_keeps_them() {
    let m = scenes::shell(tole_desktop_model::AutomationsView::default());
    assert!(!focus::order(&m)
        .iter()
        .any(|s| matches!(s, Stop::Automation(_))));
    let mut m = scenes::shell(fixtures::read(fixtures::jobs()));
    m.dispatch(Action::ToggleSidebar);
    let order = focus::order(&m);
    assert!(!order.iter().any(|s| matches!(s, Stop::Sidebar(_))));
    assert_eq!(
        order
            .iter()
            .filter(|s| matches!(s, Stop::Automation(_)))
            .count(),
        8
    );
    let (seen, want) = walk(m);
    assert_eq!(seen, want);
}

#[test]
fn shift_tab_from_the_first_row_goes_back_to_the_last_stop_before_the_page() {
    let m = scenes::shell(fixtures::read(fixtures::jobs()));
    let before = focus::order(&m)
        .iter()
        .rev()
        .find(|s| !matches!(s, Stop::Automation(_)))
        .and_then(|s| focus::key(s, &m))
        .unwrap();
    let mut rt = runtime(m);
    focus_on(&mut rt, &keys::row(0));
    tab(&mut rt, true);
    assert_eq!(
        Tree::of(&rt).focused_key().as_deref(),
        Some(before.as_str())
    );
}

#[test]
fn enter_on_a_focused_row_and_space_on_a_switch_do_what_a_press_does() {
    let mut rt = runtime(scenes::shell(fixtures::read(fixtures::jobs())));
    focus_on(&mut rt, &keys::row(1));
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    common::settle(&mut rt);
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::Select(AutomationId::new("cleanup")))
    );
    focus_on(&mut rt, &keys::switch(0));
    rt.key(KeyEvent {
        key: Key::Text(" ".to_owned()),
        mods: Mods::default(),
    });
    common::settle(&mut rt);
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::SetEnabled {
            id: AutomationId::new("nightly"),
            enabled: false
        })
    );
}
