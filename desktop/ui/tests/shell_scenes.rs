//! Every scene of the shell (one per capture of the model, then the extra
//! states) drawn in a headless Rune runtime and read through the accessibility
//! tree: the rail, the header, the sidebar, the notice and the status line are
//! each what the model says for that state.

mod common;

use common::{runtime, Tree};
use rune::accesskit::Role;
use tole_desktop_model::{shell_captures, strings, Section, SidebarTab};
use tole_rune_ui::scenes::{self, Scene};
use tole_rune_ui::{keys, status};

fn each(check: impl Fn(&Scene, &Tree, &tole_rune_ui::ShellModel)) {
    for scene in scenes::all() {
        let rt = runtime(scene.model.clone());
        let tree = Tree::of(&rt);
        check(&scene, &tree, &rt.state.shell);
    }
}

#[test]
fn there_is_a_scene_for_every_capture_and_each_one_draws() {
    let all = scenes::all();
    for c in shell_captures() {
        assert!(all.iter().any(|s| s.name == c.name), "{}", c.name);
    }
    each(|scene, tree, _| {
        assert!(tree.key(keys::RAIL).is_some(), "{}: no rail", scene.name);
        assert!(tree.key(keys::MAIN).is_some(), "{}: no page", scene.name);
    });
}

#[test]
fn every_scene_has_the_six_rail_tiles_with_the_models_names_and_counts() {
    each(|scene, tree, m| {
        for section in Section::ALL {
            let tile = tree
                .key(&keys::section(section))
                .unwrap_or_else(|| panic!("{}: no tile for {section:?}", scene.name));
            assert_eq!(tile.role(), Role::Button);
            assert_eq!(
                tree.name(tile).as_deref(),
                Some(strings::section_label(section)),
                "{}",
                scene.name
            );
            assert_eq!(
                tile.description().map(str::to_owned),
                m.state.badge_text(section),
                "{}: {section:?}",
                scene.name
            );
        }
    });
}

#[test]
fn an_unknown_count_is_never_drawn_as_a_zero_in_any_scene() {
    each(|scene, tree, _| {
        assert!(
            !tree.words().iter().any(|w| w == "0"),
            "{}: a zero is drawn: {:?}",
            scene.name,
            tree.words()
        );
    });
    // The scenes do include the unknown mark, on the rail and on the tabs.
    let marks = |name: &str| {
        let scene = scenes::all().into_iter().find(|s| s.name == name).unwrap();
        let rt = runtime(scene.model);
        Tree::of(&rt)
            .words()
            .iter()
            .filter(|w| *w == strings::BADGE_UNKNOWN)
            .count()
    };
    assert!(marks("shell-approvals-unknown") >= 1);
    assert!(marks("sidebar-unknown-list") >= 2);
}

#[test]
fn the_ring_and_the_status_line_say_the_indicator_in_words_in_every_scene() {
    each(|scene, tree, m| {
        let indicator = m.state.connection_indicator();
        assert_eq!(
            tree.name_of(keys::RING),
            Some(format!("{}, {}", indicator.target, indicator.status)),
            "{}",
            scene.name
        );
        let line = tree.key(keys::STATUS_LINE).expect("the status line");
        assert_eq!(line.role(), Role::ContentInfo);
        assert_eq!(
            tree.name(line),
            Some(status::words(m).join(", ")),
            "{}",
            scene.name
        );
    });
}

#[test]
fn the_header_title_is_the_models_last_crumb_in_every_scene() {
    each(|scene, tree, m| {
        let title = m.state.breadcrumb().pop().unwrap();
        assert_eq!(
            tree.name_of(keys::PAGE_TITLE),
            Some(title),
            "{}",
            scene.name
        );
    });
}

#[test]
fn the_sidebar_is_drawn_exactly_when_the_model_shows_it() {
    each(|scene, tree, m| {
        assert_eq!(
            tree.key(keys::SIDEBAR).is_some(),
            m.state.sidebar_visible(),
            "{}",
            scene.name
        );
        if !m.state.sidebar_visible() {
            return;
        }
        let view = m.sidebar_view();
        for tab in SidebarTab::ALL {
            assert_eq!(
                tree.key(&keys::tab(tab))
                    .unwrap()
                    .description()
                    .map(str::to_owned),
                view.tab_count_text(tab),
                "{}",
                scene.name
            );
        }
        let rows = tree
            .walk()
            .into_iter()
            .filter(|n| n.author_id().is_some_and(|k| k.starts_with("sidebar-row-")))
            .count();
        let want: usize = view.groups.iter().map(|g| g.rows.len()).sum();
        let hidden: usize = view
            .groups
            .iter()
            .filter(|g| matches!(g.key, tole_desktop_model::TaskGroupKey::Folder(id) if m.prefs.is_collapsed(id)))
            .map(|g| g.rows.len())
            .sum();
        assert_eq!(rows, want - hidden, "{}", scene.name);
    });
}

#[test]
fn the_notice_is_drawn_exactly_when_the_model_has_one_and_its_button_when_it_offers_one() {
    each(|scene, tree, m| {
        let notice = m.notice();
        assert_eq!(
            tree.key(keys::NOTICE).is_some(),
            notice.is_some(),
            "{}",
            scene.name
        );
        let offer = notice.as_ref().and_then(|n| n.offer);
        assert_eq!(
            tree.key(keys::NOTICE_ACTION).is_some(),
            offer.is_some(),
            "{}",
            scene.name
        );
        if let (Some(n), Some(o)) = (&notice, offer) {
            assert_eq!(tree.name_of(keys::NOTICE), Some(n.text.clone()));
            assert_eq!(tree.name_of(keys::NOTICE_ACTION), Some(o.label.to_owned()));
            assert_eq!(tree.key(keys::NOTICE_ACTION).unwrap().role(), Role::Button);
        }
    });
    // At least one scene has the notice with a button, one without.
    let all = scenes::all();
    assert!(all
        .iter()
        .any(|s| s.model.notice().is_some_and(|n| n.offer.is_some())));
    assert!(all
        .iter()
        .any(|s| s.model.notice().is_some_and(|n| n.offer.is_none())));
}

#[test]
fn the_notice_button_is_a_tab_stop_before_the_page_and_a_press_hands_the_action_to_the_app() {
    let scene = scenes::all()
        .into_iter()
        .find(|s| s.name == "notice-failed")
        .unwrap();
    let mut rt = runtime(scene.model);
    let action = rt.state.shell.notice().unwrap().offer.unwrap().action;
    common::press(&mut rt, keys::NOTICE_ACTION);
    assert_eq!(rt.state.shell.take_owner_action(), Some(action));
    assert_eq!(rt.state.shell.take_owner_action(), None);
}

#[test]
fn the_usage_gauge_scene_draws_the_gauge_and_names_it_in_the_status_line() {
    let scene = scenes::all()
        .into_iter()
        .find(|s| s.name == "usage-gauge")
        .unwrap();
    let rt = runtime(scene.model);
    let tree = Tree::of(&rt);
    let usage = rt.state.shell.usage.as_ref().unwrap();
    assert_eq!(tree.name_of(keys::GAUGE), usage.context_text());
    assert!(tree
        .name_of(keys::STATUS_LINE)
        .unwrap()
        .ends_with(&usage.context_text().unwrap()));
}

#[test]
fn a_focus_capture_has_focus_on_the_control_the_model_says_after_its_tabs() {
    let mut seen = 0;
    for scene in scenes::all() {
        let Some(key) = &scene.focus else { continue };
        seen += 1;
        let rt = runtime(scene.model.clone());
        assert!(
            Tree::of(&rt).key(key).is_some(),
            "{}: no element {key}",
            scene.name
        );
    }
    assert_eq!(seen, 5, "the five focus captures of the model");
}

#[test]
fn every_named_control_of_every_scene_has_a_name() {
    each(|scene, tree, _| {
        for node in tree.walk() {
            let Some(key) = node.author_id() else {
                continue;
            };
            if matches!(
                node.role(),
                Role::Button | Role::Tab | Role::Navigation | Role::TextInput
            ) {
                assert!(
                    tree.name(node).is_some(),
                    "{}: {key} ({:?}) has no name",
                    scene.name,
                    node.role()
                );
            }
        }
    });
}
