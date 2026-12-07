//! "Copy the command" on the Skills and Connected tools page. The page stays
//! read-only: the button puts a terminal command on the clipboard and records
//! nothing for the host, so nothing is approved, trusted or sent from the
//! window. The commands and which cards get one are the model's
//! (`SkillsPane::copy_offers`); these tests read the buttons through the
//! accessibility tree and the clipboard write a press makes.

mod common;

use common::{focus as focus_on, press, runtime, tab, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings::skills as words;
use tole_desktop_model::{CopyOffer, CopyPlace, RawSkill, RawTool, SkillsPageState, Tab};
use tole_rune_ui::focus::{self, Stop};
use tole_rune_ui::skills::keys;
use tole_rune_ui::{scenes, ShellModel};

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn offers(m: &ShellModel) -> Vec<CopyOffer> {
    m.skills.pane.copy_offers()
}

#[test]
fn each_offer_is_a_button_named_by_its_card_and_command_and_nothing_else_is() {
    for (name, want) in [("skills-tab-review", 2), ("tools-tab-table", 1)] {
        let m = scene(name);
        let list = offers(&m);
        assert!(list.len() >= want, "{name}: {list:?}");
        let rt = runtime(m);
        let tree = Tree::of(&rt);
        for (at, offer) in list.iter().enumerate() {
            let node = tree.key(&keys::copy(at)).expect("a button for the offer");
            assert_eq!(node.role(), Role::Button, "{name}");
            assert_eq!(
                tree.name(node),
                Some(words::copy_label(&offer.subject, &offer.command, false)),
                "{name}"
            );
        }
        let drawn = tree
            .walk()
            .into_iter()
            .filter(|n| n.author_id().is_some_and(|k| k.starts_with("skills-copy-")))
            .count();
        assert_eq!(
            drawn,
            list.len(),
            "{name}: one button for each offer, no more"
        );
    }
}

#[test]
fn a_press_puts_the_command_on_the_clipboard_once_and_the_button_says_copied() {
    let m = scene("skills-tab-review");
    let first = offers(&m).remove(0);
    let mut rt = runtime(m);
    press(&mut rt, &keys::copy(0));
    assert_eq!(
        rt.copy_request.take().as_deref(),
        Some(first.command.as_str())
    );
    assert!(rt.copy_request.take().is_none(), "one press, one write");
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(&keys::copy(0)),
        Some(words::copy_label(&first.subject, &first.command, true))
    );
    // Only that button changed.
    assert_eq!(
        tree.name_of(&keys::copy(1)),
        Some(words::copy_label(
            &offers(&rt.state.shell)[1].subject,
            &offers(&rt.state.shell)[1].command,
            false
        ))
    );
    // Nothing for the host: no refresh, and the page holds no other press.
    assert!(!rt.state.shell.take_skills_refresh());
}

#[test]
fn the_copied_mark_goes_with_a_tab_a_refresh_or_a_page_that_no_longer_offers_it() {
    let mut rt = runtime(scene("skills-tab-review"));
    press(&mut rt, &keys::copy(0));
    assert!(rt
        .state
        .shell
        .skills_copied_is(&offers(&rt.state.shell)[0].command));
    // The same read again (the host adopts one on any change of the app).
    let same = rt.state.shell.skills.pane.clone();
    rt.state.shell.adopt_skills(same);
    assert!(rt
        .state
        .shell
        .skills_copied_is(&offers(&rt.state.shell)[0].command));
    // A read that no longer offers the command: the mark goes with it. The
    // command is the one the button really copied, not a string typed here.
    let copied = offers(&rt.state.shell)[0].command.clone();
    assert_eq!(copied, "tole skills drafts show d-weekly-report-format");
    let mut gone = rt.state.shell.skills.pane.clone();
    gone.page.skills_loaded(vec![], vec![], vec![], vec![]);
    assert!(!gone.copy_offers().iter().any(|o| o.command == copied));
    rt.state.shell.adopt_skills(gone);
    assert!(!rt.state.shell.skills_copied_is(&copied));
    // A tab and a refresh.
    let mut m = scene("skills-tab-review");
    let c = offers(&m)[0].command.clone();
    m.skills_copied(&c);
    m.select_skills_tab(Tab::ConnectedTools);
    assert!(!m.skills_copied_is(&c));
    m.skills_copied(&c);
    m.request_skills_refresh();
    assert!(!m.skills_copied_is(&c));
}

#[test]
fn a_tab_that_is_not_drawn_with_rows_has_no_button() {
    for name in [
        "skills-tab-failed",
        "skills-tab-not-read",
        "tools-tab-failed",
        "tools-tab-reading",
    ] {
        let m = scene(name);
        assert!(offers(&m).is_empty(), "{name}");
        let rt = runtime(m);
        assert!(Tree::of(&rt).key(&keys::copy(0)).is_none(), "{name}");
    }
}

#[test]
fn the_buttons_are_stops_after_refresh_and_tab_and_the_keyboard_reach_them() {
    let m = scene("skills-tab-review");
    let n = offers(&m).len();
    let order = focus::order(&m);
    let copies: Vec<usize> = order
        .iter()
        .filter_map(|s| match s {
            Stop::SkillsCopy(at) => Some(*at),
            _ => None,
        })
        .collect();
    assert_eq!(copies, (0..n).collect::<Vec<_>>());
    let refresh = order
        .iter()
        .position(|s| *s == Stop::Page(tole_desktop_model::FocusTarget::SkillsRefresh))
        .unwrap();
    assert!(order[refresh + 1..]
        .iter()
        .all(|s| matches!(s, Stop::SkillsCopy(_))));
    // Real Tab presses reach the first button, and the focus action lands on it.
    let mut rt = runtime(m);
    for _ in 0..order.len() {
        tab(&mut rt, false);
    }
    let walked = Tree::of(&rt).focused_key();
    assert_eq!(walked, focus::key(order.last().unwrap(), &rt.state.shell));
    focus_on(&mut rt, &keys::copy(0));
    assert_eq!(
        Tree::of(&rt).focused_key().as_deref(),
        Some(keys::copy(0).as_str())
    );
}

/// A page of short names that are hostile in the ways a command line cares
/// about, with one good name last, on the Skills tab (on disk, not approved)
/// and on the Connected tools tab (not trusted).
fn hostile_but_short() -> (ShellModel, usize) {
    const BAD: [&str; 12] = [
        "good\u{200b}",
        "\u{202e}good",
        " good",
        "good\n",
        "good\t",
        "x;y",
        "a$(b)",
        "it's",
        "two words",
        "-rf",
        "..",
        "a`b`",
    ];
    let mut m = scene("skills-count-shown");
    let mut page = SkillsPageState::default();
    let raw_skill = |name: &str| RawSkill {
        name: name.into(),
        state: "not_approved".into(),
        status: "not approved".into(),
        source_text: String::new(),
        approved_at: None,
        hash: None,
    };
    let raw_tool = |name: &str| RawTool {
        trust: "not_trusted".into(),
        name: name.into(),
        state: "unapproved".into(),
        tier: "user".into(),
        source: None,
        version: None,
        approved_at: None,
        secrets: vec![],
        sandbox: "strict".into(),
    };
    let names: Vec<&str> = BAD.iter().copied().chain(["good"]).collect();
    page.skills_loaded(
        names.iter().map(|n| raw_skill(n)).collect(),
        vec![],
        vec![],
        vec![],
    );
    page.tools_loaded(names.iter().map(|n| raw_tool(n)).collect(), vec![], false);
    m.skills.pane.page = page;
    (m, names.len())
}

#[test]
fn of_many_short_hostile_names_only_the_plain_one_gets_a_button_and_its_text_is_exact() {
    for (tab, command) in [
        (Tab::Skills, "tole skills approve good"),
        (Tab::ConnectedTools, "tole plugin approve good"),
    ] {
        let (mut m, n) = hostile_but_short();
        m.select_skills_tab(tab);
        let list = offers(&m);
        assert_eq!(list.len(), 1, "{tab:?}: {list:?}");
        let place = match tab {
            Tab::Skills => CopyPlace::Review(n - 1),
            Tab::ConnectedTools => CopyPlace::Tool(n - 1),
        };
        assert_eq!(
            list[0].place, place,
            "{tab:?}: the last card, not a lookalike"
        );
        let mut rt = runtime(m);
        let tree = Tree::of(&rt);
        let buttons = tree
            .walk()
            .into_iter()
            .filter(|n| n.author_id().is_some_and(|k| k.starts_with("skills-copy-")))
            .count();
        assert_eq!(buttons, 1, "{tab:?}: no button on a card with a bad name");
        press(&mut rt, &keys::copy(0));
        assert_eq!(rt.copy_request.take().as_deref(), Some(command), "{tab:?}");
    }
}

#[test]
fn the_hostile_corpus_scenes_draw_no_hidden_character_on_or_beside_a_copy_row() {
    for name in ["skills-tab-hostile", "tools-tab-hostile"] {
        let rt = runtime(scene(name));
        for w in Tree::of(&rt).words() {
            assert!(
                !w.chars().any(tole_desktop_model::is_hidden_char),
                "{name}: {w:?}"
            );
        }
    }
}
