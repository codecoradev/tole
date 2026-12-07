//! The Skills and Connected tools page (boards S7 and S8) through the
//! accessibility tree: every state of each tab from the model's data (not
//! read, reading, failed, partial, empty, with rows), the groups and cards, the
//! trust state, the tab and Refresh presses and the sidebar count.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::{Role, Toggled};
use tole_desktop_model::strings::{self, skills as words};
use tole_desktop_model::{Section, SkillsBody, SkillsPageState, Tab, ToolTrust};
use tole_rune_ui::skills::keys::{self, Group};
use tole_rune_ui::{scenes, ShellModel};

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

fn page(m: &ShellModel) -> &SkillsPageState {
    &m.skills.pane.page
}

/// The names of the cards of a role in the tree, in reading order.
fn cards(tree: &Tree) -> Vec<String> {
    tree.with_role(Role::ListItem)
        .into_iter()
        .filter_map(|n| tree.name(n))
        .collect()
}

#[test]
fn every_scene_of_the_page_draws_both_tabs_named_by_the_model_with_one_selected() {
    let all: Vec<_> = scenes::all()
        .into_iter()
        .filter(|s| s.model.state.section == Section::SkillsAndTools)
        .collect();
    assert!(all.len() > 20, "the page has its scenes: {}", all.len());
    for scene in all {
        let rt = runtime(scene.model.clone());
        let tree = Tree::of(&rt);
        let page = page(&rt.state.shell);
        let list = tree.key(keys::TABS).expect("the tab list");
        assert_eq!(list.role(), Role::TabList, "{}", scene.name);
        for tab in Tab::ALL {
            let node = tree.key(&keys::tab(tab)).expect("a tab");
            assert_eq!(node.role(), Role::Tab);
            assert_eq!(
                tree.name(node),
                Some(words::tab_label(tab, page.tab_badge(tab))),
                "{} {tab:?}",
                scene.name
            );
            assert_eq!(
                node.is_selected().unwrap_or(false),
                page.tab == tab,
                "{}",
                scene.name
            );
        }
        assert_eq!(
            tree.name_of(keys::TITLE).as_deref(),
            Some(words::TITLE),
            "{}",
            scene.name
        );
    }
}

/// The body of each scene is what the model says it is: a line for a tab that
/// was not read or is being read, the failure for one that failed (and none of
/// the rows the page state still holds), the rows otherwise.
#[test]
fn each_scene_draws_the_body_the_model_picks_and_never_rows_under_a_failure() {
    for scene in scenes::all()
        .into_iter()
        .filter(|s| s.model.state.section == Section::SkillsAndTools)
    {
        let rt = runtime(scene.model.clone());
        let tree = Tree::of(&rt);
        let pane = &rt.state.shell.skills.pane;
        let body = pane.page.body(pane.page.tab, pane.call_out(pane.page.tab));
        let note = tree.name_of(keys::NOTE);
        let failed = tree.key(keys::FAILED);
        match &body {
            SkillsBody::NotLoaded => {
                assert_eq!(note.as_deref(), Some(words::NOT_LOADED), "{}", scene.name);
            }
            SkillsBody::Loading => {
                assert_eq!(note.as_deref(), Some(words::LOADING), "{}", scene.name);
            }
            SkillsBody::Failed(why) => {
                let node = failed.expect("the failure");
                assert_eq!(node.role(), Role::Alert);
                assert_eq!(tree.name(node).as_deref(), Some(words::LOAD_FAILED));
                assert_eq!(node.description(), Some(why.as_str()));
            }
            SkillsBody::Rows => assert!(failed.is_none(), "{}", scene.name),
        }
        if !matches!(body, SkillsBody::Rows) {
            assert!(
                cards(&tree).is_empty(),
                "{}: rows under {body:?}: {:?}",
                scene.name,
                cards(&tree)
            );
            assert!(tree.key(keys::PARTIAL).is_none(), "{}", scene.name);
        }
    }
}

#[test]
fn the_skills_tab_draws_the_models_groups_in_order_with_their_counts() {
    let rt = runtime(scene("skills-tab-review"));
    let tree = Tree::of(&rt);
    let skills = &page(&rt.state.shell).skills;
    let groups = [
        (Group::Review, words::GROUP_REVIEW, skills.review.len()),
        (
            Group::Approved,
            words::GROUP_APPROVED,
            skills.approved.len(),
        ),
        (Group::Blocked, words::GROUP_BLOCKED, skills.blocked.len()),
        (
            Group::Archived,
            words::GROUP_ARCHIVED,
            skills.archived.len(),
        ),
    ];
    // The groups' headings, in the order the page draws them (the page's
    // heading and the sidebar's own are other headings of the window).
    let headings: Vec<_> = Group::ALL
        .iter()
        .map(|g| tree.name_of(&keys::group_heading(*g)))
        .collect();
    let want: Vec<_> = groups
        .iter()
        .map(|(_, l, n)| Some(words::group_caption(l, *n)))
        .collect();
    assert_eq!(headings, want);
    assert_eq!(tree.name_of(keys::TITLE).as_deref(), Some(words::TITLE));
    for (group, label, count) in groups {
        assert!(count > 0, "the board has every group");
        let list = tree.key(&keys::group_list(group)).expect("a list");
        assert_eq!(list.role(), Role::List);
        assert_eq!(
            tree.name(list),
            Some(words::group_caption(label, count)),
            "{group:?}"
        );
        for at in 0..count {
            assert!(tree.key(&keys::card(group, at)).is_some(), "{group:?} {at}");
        }
        assert!(tree.key(&keys::card(group, count)).is_none());
    }
    let names: Vec<String> = skills
        .review
        .iter()
        .map(|i| i.name.clone())
        .chain(skills.approved.iter().map(|s| s.name.clone()))
        .chain(skills.blocked.iter().map(|s| s.name.clone()))
        .chain(skills.archived.iter().map(|s| s.name.clone()))
        .collect();
    assert_eq!(cards(&tree), names);
}

#[test]
fn a_card_says_what_state_it_is_in_and_a_draft_is_quoted_never_the_pages_own_words() {
    let rt = runtime(scene("skills-tab-review"));
    let tree = Tree::of(&rt);
    let skills = &page(&rt.state.shell).skills;
    for (at, item) in skills.review.iter().enumerate() {
        let node = tree.key(&keys::card(Group::Review, at)).unwrap();
        assert_eq!(node.description(), Some(words::review_tag(item.reason)));
    }
    let draft = skills
        .review
        .iter()
        .find(|i| i.draft_id.is_some())
        .expect("a draft");
    let own = draft.description.as_deref().expect("its words");
    let words_all = tree.words();
    assert!(words_all.contains(&words::quoted(own)), "quoted");
    assert!(!words_all.iter().any(|w| w == own), "never bare");
    assert!(words_all.iter().any(|w| w == words::DRAFT_WORDS_LABEL));
    assert!(words_all.iter().any(|w| w == words::DRAFT_SUGGESTED));
    // The session that wrote it read outside text, and the checks warned.
    assert!(draft.tainted && draft.needs_care());
    assert!(words_all.iter().any(|w| w == words::TAINTED_WARNING));
    for w in &draft.warnings {
        assert!(words_all.contains(w));
    }
    // An approval missing from the history says so on its card.
    assert!(skills.approved.iter().any(|s| s.unrecorded));
    assert!(words_all.iter().any(|w| w == words::UNRECORDED_NOTE));
    // The review step: how to read a draft and how to read a skill on disk.
    for hint in words::skills_hints(&skills.review) {
        assert!(words_all.iter().any(|w| w == hint), "{hint}");
    }
    assert!(words_all.iter().any(|w| w == words::OWNER_ONLY_SKILLS));
    assert!(words_all.iter().any(|w| w == words::TIDY_UP_NOTE));
}

#[test]
fn nothing_is_waiting_is_said_only_after_a_complete_empty_read() {
    let says = |name: &str| {
        let rt = runtime(scene(name));
        Tree::of(&rt)
            .words()
            .iter()
            .any(|w| w == words::NOTHING_TO_REVIEW)
    };
    assert!(says("skills-tab-empty"));
    for name in [
        "skills-tab-partial",
        "skills-tab-failed",
        "skills-tab-reading",
        "skills-tab-not-read",
        "skills-tab-failed-with-rows",
    ] {
        assert!(!says(name), "{name}");
    }
    // Something waiting: the groups say so, not the empty line.
    assert!(!says("skills-tab-review"));
}

#[test]
fn a_partial_read_shows_the_notes_above_the_rows_and_never_an_empty_line() {
    for (name, tab) in [
        ("skills-tab-partial", Tab::Skills),
        ("tools-tab-partial", Tab::ConnectedTools),
    ] {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        let notes = match tab {
            Tab::Skills => &page(&rt.state.shell).skills.notes,
            Tab::ConnectedTools => &page(&rt.state.shell).tools_notes,
        };
        assert!(!notes.is_empty(), "{name}");
        let node = tree.key(keys::PARTIAL).expect("the partial note");
        assert_eq!(tree.name(node).as_deref(), Some(words::PARTIAL), "{name}");
        let all = tree.words();
        for note in notes {
            assert!(all.contains(note), "{name}: {note}");
        }
        assert!(!all.iter().any(|w| w == words::TOOLS_EMPTY), "{name}");
        assert!(!all.iter().any(|w| w == words::NOTHING_TO_REVIEW), "{name}");
    }
    let rt = runtime(scene("skills-tab-review"));
    assert!(
        Tree::of(&rt).key(keys::PARTIAL).is_none(),
        "a complete read"
    );
}

#[test]
fn the_tools_tab_says_each_trust_state_in_words_and_only_a_trusted_tool_is_trusted() {
    let rt = runtime(scene("tools-tab-table"));
    let tree = Tree::of(&rt);
    let page = page(&rt.state.shell);
    assert_eq!(page.tab, Tab::ConnectedTools);
    assert_eq!(page.tools.len(), 4);
    let list = tree.key(keys::TOOLS_LIST).expect("the list");
    assert_eq!(tree.name(list).as_deref(), Some(words::TAB_TOOLS));
    let words_all = tree.words();
    for (at, tool) in page.tools.iter().enumerate() {
        let node = tree.key(&keys::tool_card(at)).expect("a card");
        assert_eq!(tree.name(node), Some(tool.name.clone()));
        assert_eq!(node.description(), Some(words::trust_label(tool.trust)));
        assert!(
            words_all
                .iter()
                .any(|w| *w == words::trust_line(tool.trust, page.tools_probed)),
            "{:?}",
            tool.trust
        );
        assert_eq!(
            node.description().is_some_and(|d| d.starts_with("Trusted")),
            tool.trust == ToolTrust::Trusted,
            "{}",
            tool.name
        );
        if let Some(change) = &tool.change {
            assert!(words_all.contains(&words::change_text(change)));
        }
    }
    // The saved approval, not a live check, and what the owner does elsewhere.
    for line in [
        words::TOOLS_LIVE_CHECK,
        words::OWNER_ONLY_TOOLS,
        words::HINT_TOOLS,
    ] {
        assert!(words_all.iter().any(|w| w == line), "{line}");
    }
    let trusted = page.tools.iter().filter(|t| t.trust == ToolTrust::Trusted);
    assert_eq!(trusted.count(), 1);
    assert!(words_all.iter().any(|w| w == words::TRUSTED_SAVED));
    // The column titles are decoration: the cards carry the names.
    assert!(tree.key(keys::TOOLS_COLUMNS).is_none());
}

#[test]
fn no_connected_tools_is_said_only_after_a_complete_empty_read() {
    let says = |name: &str| {
        let rt = runtime(scene(name));
        Tree::of(&rt)
            .words()
            .iter()
            .any(|w| w == words::TOOLS_EMPTY)
    };
    assert!(says("tools-tab-empty"));
    for name in [
        "tools-tab-partial",
        "tools-tab-failed",
        "tools-tab-not-read",
        "tools-tab-reading",
        "tools-tab-failed-with-rows",
    ] {
        assert!(!says(name), "{name}");
    }
}

#[test]
fn pressing_a_tab_shows_the_other_tab_and_moves_the_selection() {
    let mut rt = runtime(scene("skills-tab-review"));
    let tab_key = keys::tab(Tab::ConnectedTools);
    assert!(Tree::of(&rt)
        .key(&keys::group_list(Group::Review))
        .is_some());
    press(&mut rt, &tab_key);
    assert_eq!(page(&rt.state.shell).tab, Tab::ConnectedTools);
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(&tab_key).unwrap().is_selected(), Some(true));
    // The tab that is not shown says it is not selected through `checked`
    // (a toggled state of false, which Rune maps to `aria-selected="false"`
    // for a tab). Its `selected` property stays unset: Rune sets it to false
    // only inside a `focus_group`, which would make the two tabs one Tab stop
    // and contradict the model's order (`FocusTarget::SkillsTab` for each, and
    // Shift+Tab from Refresh going back to the last tab).
    let other = tree.key(&keys::tab(Tab::Skills)).unwrap();
    assert_eq!(other.toggled(), Some(Toggled::False));
    assert_eq!(other.is_selected(), None);
    assert_eq!(
        tree.key(&tab_key).unwrap().toggled(),
        Some(Toggled::True),
        "and the shown one says it is on"
    );
    assert!(tree.key(&keys::group_list(Group::Review)).is_none());
    // The tools were never read in this scene: the tab says so, with no rows.
    assert_eq!(tree.name_of(keys::NOTE).as_deref(), Some(words::NOT_LOADED));
    press(&mut rt, &keys::tab(Tab::Skills));
    assert_eq!(page(&rt.state.shell).tab, Tab::Skills);
    assert!(Tree::of(&rt)
        .key(&keys::group_list(Group::Review))
        .is_some());
}

#[test]
fn refresh_records_one_request_for_the_app_and_says_when_a_call_is_out() {
    let mut rt = runtime(scene("skills-tab-review"));
    let tree = Tree::of(&rt);
    let node = tree.key(keys::REFRESH).expect("refresh");
    assert_eq!(node.role(), Role::Button);
    assert_eq!(tree.name(node).as_deref(), Some(words::REFRESH));
    assert!(
        !rt.state.shell.take_skills_refresh(),
        "choosing nothing asks nothing"
    );
    press(&mut rt, keys::REFRESH);
    press(&mut rt, keys::REFRESH);
    assert!(rt.state.shell.take_skills_refresh());
    assert!(!rt.state.shell.take_skills_refresh(), "taken once");

    let rt = runtime(scene("skills-tab-refreshing"));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::REFRESH).as_deref(),
        Some(words::REFRESHING)
    );
    assert!(
        !tree.key(keys::REFRESH).unwrap().is_disabled(),
        "still a button"
    );
}

#[test]
fn the_sidebar_count_is_shown_above_zero_and_unknown_is_never_a_zero() {
    let count = |name: &str| {
        let rt = runtime(scene(name));
        let tree = Tree::of(&rt);
        let tile = tree
            .key(&tole_rune_ui::keys::section(Section::SkillsAndTools))
            .expect("the tile");
        let shown = tile.description().map(str::to_owned);
        assert!(
            !tree.words().iter().any(|w| w == "0"),
            "{name}: a zero is drawn"
        );
        (
            shown,
            rt.state.shell.state.badge_text(Section::SkillsAndTools),
        )
    };
    // Both tabs read, one thing waits on each: the sum, in the model's words.
    let (shown, text) = count("skills-count-shown");
    assert_eq!(
        shown,
        Some(strings::badge_label(Section::SkillsAndTools, 2))
    );
    assert_eq!(shown, text);
    // Both read, nothing waits: a real zero draws nothing.
    assert_eq!(count("skills-count-zero").0, None);
    // Only one tab read, or a failed, partial or unread one: the unknown mark.
    for name in [
        "skills-tab-review",
        "skills-tab-failed",
        "skills-tab-partial",
        "skills-tab-not-read",
        "tools-tab-failed",
        "tools-tab-partial",
    ] {
        assert_eq!(
            count(name).0.as_deref(),
            Some(strings::BADGE_UNKNOWN),
            "{name}"
        );
    }
}

#[test]
fn adopting_a_fresh_read_redraws_the_page_and_the_count_and_keeps_the_tab() {
    let mut rt = runtime(scene("skills-tab-not-read"));
    press(&mut rt, &keys::tab(Tab::ConnectedTools));
    let fresh = scene("skills-count-shown").skills.pane;
    rt.state.shell.adopt_skills(fresh);
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(
        page(&rt.state.shell).tab,
        Tab::ConnectedTools,
        "the owner's tab"
    );
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::tool_card(1)).is_some(), "the new rows");
    let tile = tree
        .key(&tole_rune_ui::keys::section(Section::SkillsAndTools))
        .unwrap();
    assert_eq!(
        tile.description(),
        Some(strings::badge_label(Section::SkillsAndTools, 2).as_str())
    );
}
