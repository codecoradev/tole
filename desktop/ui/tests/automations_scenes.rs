//! The scenes of the Automations page: registered with the shell's, each one
//! drawn in a headless Rune runtime (the page in the whole window, with the
//! rail, the list and the header), with the layout checked in numbers because
//! there is no GPU here to look at a picture.

mod common;

use std::collections::HashSet;

use common::{runtime, Tree, VIEWPORT};
use rune::accesskit::Role;
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, Section};
use tole_rune_ui::automations::{fixtures, keys, scenes::shell};
use tole_rune_ui::scenes::{self, Scene};

fn page_scenes() -> Vec<Scene> {
    scenes::all()
        .into_iter()
        .filter(|s| s.name.starts_with("automations-"))
        .collect()
}

#[test]
fn the_pages_scenes_are_registered_once_each_after_the_shells_own() {
    let all = scenes::all();
    let ours = page_scenes();
    let names: HashSet<_> = ours.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), ours.len(), "names are unique");
    for want in [
        "automations-table",
        "automations-unknown",
        "automations-empty",
        "automations-history",
        "automations-history-partial",
        "automations-history-failed",
        "automations-failed",
        "automations-stale",
        "automations-left-out",
        "automations-notice",
        "automations-busy",
        "automations-no-scheduler",
        "automations-hostile",
    ] {
        assert!(names.contains(want), "{want}");
    }
    let total: HashSet<_> = all.iter().map(|s| s.name).collect();
    assert_eq!(
        total.len(),
        all.len(),
        "no name is shared with another page"
    );
    assert!(all.len() <= 256, "the harness's scene table holds 256");
    for s in &ours {
        assert_eq!(s.board, "s6-automations.png");
        assert_eq!(s.model.state.section, Section::Automations);
        assert!(s.focus.is_none());
    }
}

#[test]
fn each_scene_draws_the_page_under_the_header_the_models_title_and_the_rails_count() {
    for scene in page_scenes() {
        let rt = runtime(scene.model.clone());
        let tree = Tree::of(&rt);
        assert!(tree.key(keys::PAGE).is_some(), "{}", scene.name);
        assert_eq!(
            tree.name_of(tole_rune_ui::keys::PAGE_TITLE).as_deref(),
            Some(strings::section_label(Section::Automations)),
            "{}",
            scene.name
        );
        let tile = tree
            .key(&tole_rune_ui::keys::section(Section::Automations))
            .unwrap();
        assert_eq!(
            tile.description().map(str::to_owned),
            rt.state.shell.state.badge_text(Section::Automations),
            "{}",
            scene.name
        );
        // The page never draws a zero it was not given, and the stand-in for
        // a table and the table are never both there.
        assert!(
            tree.key(keys::TABLE).is_some() != tree.key(keys::STAND_IN).is_some(),
            "{}",
            scene.name
        );
    }
}

#[test]
fn the_table_fits_the_window_and_each_line_holds_its_button_and_its_switch() {
    let rt = runtime(shell(fixtures::read(fixtures::jobs())));
    let rect = |key: &str| {
        rt.presented(key)
            .unwrap_or_else(|| panic!("{key} not laid out"))
            .0
    };
    let table = rect(keys::TABLE);
    assert!(
        table[0] + table[2] <= VIEWPORT.0,
        "{table:?} fits {VIEWPORT:?}"
    );
    assert!(table[2] <= size::PAGE_MAX_WIDTH, "{table:?}");
    let mut bottom = rect(keys::HEAD)[1] + rect(keys::HEAD)[3];
    for at in 0..4 {
        let line = rect(&keys::line(at));
        let pick = rect(&keys::row(at));
        let switch = rect(&keys::switch(at));
        assert!(
            line[1] >= bottom - 0.5,
            "line {at} starts under the one before"
        );
        bottom = line[1] + line[3];
        assert!(
            line[2] >= table[2] - 2.0 * size::HAIRLINE - 0.5,
            "line {at} spans the table"
        );
        // The two controls are side by side inside the line, never over each
        // other, and the button takes the room the switch leaves.
        assert!(
            pick[0] >= line[0] && pick[0] + pick[2] <= switch[0] + 0.5,
            "line {at}"
        );
        assert!(
            switch[0] + switch[2] <= line[0] + line[2] + 0.5,
            "line {at}"
        );
        assert_eq!(
            (switch[2], switch[3]),
            (size::SWITCH_WIDTH, size::SWITCH_HEIGHT)
        );
        assert!(
            pick[3] >= size::ROW_HEIGHT,
            "a row is at least a row high: {pick:?}"
        );
        assert!(pick[1] >= line[1] && pick[1] + pick[3] <= line[1] + line[3] + 0.5);
    }
}

#[test]
fn the_name_column_takes_what_is_left_and_the_others_keep_their_own_width() {
    let rt = runtime(shell(fixtures::read(fixtures::jobs())));
    let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
    for at in 0..4 {
        let pick = rect(&keys::row(at));
        let name = rect(&keys::name(at));
        assert!(
            name[2] >= size::COL_NAME_MIN - 0.5,
            "the name column is {} wide, least {}",
            name[2],
            size::COL_NAME_MIN
        );
        assert!(
            name[0] + name[2] <= pick[0] + pick[2] + 0.5,
            "the name cell stays inside its button: {name:?} in {pick:?}"
        );
        // Every column gives way together: the last one still ends inside the
        // button, and the switch's column keeps its whole width.
        let last = rect(&keys::last(at));
        assert!(
            last[0] + last[2] <= pick[0] + pick[2] + 0.5,
            "the last column overflows its button: {last:?} in {pick:?}"
        );
        let switch = rect(&keys::switch(at));
        assert!(
            last[0] + last[2] <= switch[0] + 0.5,
            "{last:?} vs {switch:?}"
        );
    }
}

#[test]
fn the_page_scrolls_inside_the_main_area_and_stays_inside_it() {
    let inside = |rt: &rune::Runtime<common::App>| {
        let main = rt.presented(tole_rune_ui::keys::MAIN).unwrap().0;
        let page = rt.presented(keys::PAGE).unwrap().0;
        assert!(page[0] >= main[0] - 0.5 && page[0] + page[2] <= main[0] + main[2] + 0.5);
        assert!(
            page[1] >= main[1] - 0.5 && page[1] + page[3] <= main[1] + main[3] + 0.5,
            "{page:?} in {main:?}"
        );
    };
    let scroll_max = |rt: &rune::Runtime<common::App>| {
        Tree::of(rt)
            .key(keys::PAGE)
            .and_then(|n| n.scroll_y_max())
            .expect("the page is a scroll area")
    };
    // A short window: the history does not fit, so the page scrolls, and it
    // does not grow past the main area to do it.
    let mut rt = runtime(shell(fixtures::with_history("nightly", fixtures::runs())));
    rt.set_viewport((VIEWPORT.0, 360.0), 1.0);
    common::settle(&mut rt);
    assert!(scroll_max(&rt) > 0.0, "{}", scroll_max(&rt));
    inside(&rt);
    // A window that holds a page of one empty line has nothing to scroll.
    let mut rt = runtime(shell(fixtures::read(Vec::new())));
    common::settle(&mut rt);
    assert_eq!(scroll_max(&rt), 0.0);
    inside(&rt);
}

#[test]
fn every_keyed_control_of_every_scene_is_named() {
    for scene in page_scenes() {
        let rt = runtime(scene.model.clone());
        let tree = Tree::of(&rt);
        for node in tree.walk() {
            let Some(key) = node.author_id() else {
                continue;
            };
            if matches!(node.role(), Role::Button | Role::Switch) {
                assert!(
                    tree.name(node).is_some_and(|n| !n.is_empty()),
                    "{}: {key} has no name",
                    scene.name
                );
            }
        }
    }
}

#[test]
fn a_zero_is_never_drawn_alone_in_any_scene_of_the_page() {
    for scene in page_scenes() {
        let rt = runtime(scene.model.clone());
        let words = Tree::of(&rt).words();
        assert!(!words.iter().any(|w| w == "0"), "{}", scene.name);
    }
}
