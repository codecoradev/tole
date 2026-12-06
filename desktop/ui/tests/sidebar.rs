//! The sidebar through the accessibility tree: the groups and rows the model
//! builds, the counts it reports (the unknown mark for an unknown list, never
//! a zero), the tabs, the filter, folding, search and the actions of a group.

mod common;

use common::{focus, press, runtime, settle, Tree};
use rune::accesskit::Role;
use tole_desktop_model::task::Phase;
use tole_desktop_model::task_strings::NEW_TASK_TAB;
use tole_desktop_model::{
    strings, Action, Folder, ListNote, ShellState, SidebarTab, SidebarView, StatusFilter,
    TaskGroupKey, TaskRow, MAX_SEARCH_CHARS,
};
use tole_rune_ui::fixtures::sampled;
use tole_rune_ui::{keys, ShellModel};

fn preview() -> ShellModel {
    sampled(ShellState::placeholder())
}

fn folders(m: &ShellModel) -> Vec<Folder> {
    m.state.folders.clone()
}

/// The name a reader should hear for a row, written from the row's own fields
/// and the string table, in the order the board reads a row: the title (an
/// untitled task is called what a new task's tab is called), the kind, where
/// the task is, when, new replies, the preview. It does not use the view's
/// own helper.
fn expected_name(r: &TaskRow, now_ms: u64) -> String {
    let mut parts = vec![r.title.clone().unwrap_or_else(|| NEW_TASK_TAB.to_owned())];
    parts.push(strings::sidebar_row_chip(r.kind()).to_owned());
    parts.extend(
        match r.phase() {
            Phase::Working | Phase::Resuming | Phase::Stopping => Some(StatusFilter::Working),
            Phase::WaitingApproval => Some(StatusFilter::NeedsYou),
            Phase::Idle => Some(StatusFilter::Done),
            Phase::Offline | Phase::Closed => None,
        }
        .map(|f| strings::status_filter_label(f).to_owned()),
    );
    parts.extend(r.last_activity_ms.map(|_| r.time_text(now_ms).unwrap()));
    parts.extend(
        r.replies()
            .map(|n| strings::sidebar_replies_text(Some(n)).unwrap()),
    );
    parts.extend(r.preview.clone());
    parts.join(", ")
}

#[test]
fn the_sidebar_is_a_complementary_landmark_and_the_sample_note_is_shown_for_sample_data_only() {
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    let side = tree.key(keys::SIDEBAR).expect("the sidebar");
    assert_eq!(side.role(), Role::Complementary);
    assert!(tree.name(side).is_some());
    assert_eq!(
        tree.name_of(keys::SAMPLE_NOTE).as_deref(),
        Some(strings::FOLDERS_SAMPLE_NOTE)
    );

    let mut state = ShellState::new();
    state.apply(Action::AddFolder {
        name: "Contracts".to_owned(),
        path: "~/Contracts".to_owned(),
    });
    let rt = runtime(sampled(state));
    assert!(Tree::of(&rt).key(keys::SAMPLE_NOTE).is_none());
}

#[test]
fn a_hidden_sidebar_is_not_drawn() {
    let mut m = preview();
    m.dispatch(Action::ToggleSidebar);
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::SIDEBAR).is_none());
    assert!(tree.key(keys::SEARCH_INPUT).is_none());
    assert!(tree
        .key(&keys::section(tole_desktop_model::Section::NewTask))
        .is_some());
}

#[test]
fn every_group_and_row_of_the_models_view_is_drawn_in_its_order() {
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    let m = &rt.state.shell;
    let view = m.sidebar_view();
    let mut expected = Vec::new();
    for g in &view.groups {
        expected.push(keys::group(g.key));
        expected.extend(g.rows.iter().map(|r| keys::row(&r.id)));
    }
    let read: Vec<_> = tree
        .walk()
        .into_iter()
        .filter_map(|n| n.author_id())
        .filter(|k| k.starts_with("sidebar-group-") || k.starts_with("sidebar-row-"))
        .filter(|k| !k.starts_with("sidebar-group-new-task-"))
        .map(str::to_owned)
        .collect();
    assert_eq!(read, expected);
    // A group is named by its folder; a row by the model's words for it.
    for g in &view.groups {
        let header = tree.key(&keys::group(g.key)).unwrap();
        // A folder folds, so it is a button that says whether it is open. The
        // quick chats have nothing to fold (`ViewPrefs` folds a folder only):
        // a heading, which a reader does not announce as a button or as open.
        match g.key {
            TaskGroupKey::Folder(_) => {
                assert_eq!(header.role(), Role::Button);
                assert!(header.is_expanded().is_some());
            }
            TaskGroupKey::QuickChats => {
                assert_eq!(header.role(), Role::Heading);
                assert_eq!(header.is_expanded(), None);
            }
        }
        let name = match g.key {
            TaskGroupKey::Folder(id) => folders(m)
                .into_iter()
                .find(|f| f.id == id)
                .map(|f| f.name)
                .unwrap(),
            TaskGroupKey::QuickChats => strings::SIDEBAR_CHIP_QUICK_CHAT.to_owned(),
        };
        assert_eq!(tree.name(header), Some(name));
        for r in &g.rows {
            let row = tree.key(&keys::row(&r.id)).unwrap();
            assert_eq!(row.role(), Role::Button);
            assert_eq!(tree.name(row), Some(expected_name(r, m.now_ms)), "{}", r.id);
        }
    }
    // The sample is not vacuous: it has an untitled row, a waiting one, a
    // working one, one with new replies and one with a preview.
    let rows: Vec<&TaskRow> = view.groups.iter().flat_map(|g| &g.rows).collect();
    assert!(rows.iter().any(|r| r.title.is_none()));
    assert!(rows.iter().any(|r| r.phase() == Phase::WaitingApproval));
    assert!(rows.iter().any(|r| r.phase() == Phase::Working));
    assert!(rows.iter().any(|r| r.replies().is_some()));
    assert!(rows.iter().any(|r| r.preview.is_some()));
}

#[test]
fn an_unknown_list_shows_the_unknown_mark_and_neither_a_zero_nor_an_empty_message() {
    let mut m = ShellModel::new(ShellState::placeholder());
    m.groups = None;
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    for tab in SidebarTab::ALL {
        let node = tree.key(&keys::tab(tab)).unwrap();
        assert_eq!(node.description(), Some(strings::BADGE_UNKNOWN), "{tab:?}");
    }
    assert!(tree.key(keys::LIST_EMPTY).is_none());
    assert!(!tree
        .walk()
        .iter()
        .any(|n| n.author_id().is_some_and(|k| k.starts_with("sidebar-row-"))));
    assert!(!tree.words().iter().any(|w| w == "0"), "{:?}", tree.words());
}

#[test]
fn the_tab_counts_are_the_models() {
    let rt = runtime(preview());
    let tree = Tree::of(&rt);
    let view = rt.state.shell.sidebar_view();
    for tab in SidebarTab::ALL {
        let node = tree.key(&keys::tab(tab)).unwrap();
        assert_eq!(node.role(), Role::Tab);
        assert_eq!(
            tree.name(node).as_deref(),
            Some(strings::sidebar_tab_label(tab))
        );
        assert_eq!(
            node.description().map(str::to_owned),
            view.tab_count_text(tab)
        );
    }
    assert_eq!(
        tree.key(keys::TABS).expect("the tab strip").role(),
        Role::TabList
    );
    assert_eq!(
        tree.key(&keys::tab(SidebarTab::All)).unwrap().is_selected(),
        Some(true)
    );
}

#[test]
fn the_needs_you_tab_lists_only_the_rows_that_need_you() {
    let mut rt = runtime(preview());
    press(&mut rt, &keys::tab(SidebarTab::NeedsYou));
    let m = &rt.state.shell;
    assert_eq!(m.filter.tab, SidebarTab::NeedsYou);
    let view = m.sidebar_view();
    let rows: Vec<_> = view.groups.iter().flat_map(|g| &g.rows).collect();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|r| r.needs_you()));
    let tree = Tree::of(&rt);
    let drawn = tree
        .walk()
        .into_iter()
        .filter(|n| n.author_id().is_some_and(|k| k.starts_with("sidebar-row-")))
        .count();
    assert_eq!(drawn, rows.len());
    assert_eq!(
        tree.key(&keys::tab(SidebarTab::NeedsYou))
            .unwrap()
            .is_selected(),
        Some(true)
    );
}

#[test]
fn a_status_chip_turns_the_filter_on_and_the_same_press_turns_it_off() {
    let mut rt = runtime(preview());
    let chip = keys::status_filter(StatusFilter::Working);
    assert_eq!(
        Tree::of(&rt).name_of(&chip).as_deref(),
        Some(strings::status_filter_label(StatusFilter::Working))
    );
    press(&mut rt, &chip);
    assert_eq!(rt.state.shell.filter.status, Some(StatusFilter::Working));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.key(&chip).unwrap().toggled(),
        Some(rune::accesskit::Toggled::True)
    );
    let view = rt.state.shell.sidebar_view();
    assert!(view
        .groups
        .iter()
        .flat_map(|g| &g.rows)
        .all(|r| StatusFilter::Working.matches(r.phase())));
    press(&mut rt, &chip);
    assert_eq!(rt.state.shell.filter.status, None);
}

#[test]
fn a_filter_that_leaves_nothing_says_no_match_and_an_empty_known_list_says_no_tasks() {
    let mut m = preview();
    m.groups = Some(Vec::new());
    let rt = runtime(m);
    assert_eq!(
        Tree::of(&rt).name_of(keys::LIST_EMPTY).as_deref(),
        Some(strings::SIDEBAR_NO_TASKS)
    );

    let mut rt = runtime(preview());
    focus(&mut rt, keys::SEARCH_INPUT);
    rt.paste("zzzz-no-such-task");
    settle(&mut rt);
    assert_eq!(rt.state.shell.filter.search(), "zzzz-no-such-task");
    assert_eq!(
        Tree::of(&rt).name_of(keys::LIST_EMPTY).as_deref(),
        Some(strings::SIDEBAR_NO_MATCH)
    );
}

#[test]
fn typing_in_the_search_field_narrows_the_list_through_the_models_filter() {
    let mut rt = runtime(preview());
    let tree = Tree::of(&rt);
    let input = tree.key(keys::SEARCH_INPUT).expect("the search field");
    assert_eq!(input.role(), Role::TextInput);
    assert_eq!(
        tree.name(input).as_deref(),
        Some(strings::section_label(tole_desktop_model::Section::Search))
    );
    let before = rt.state.shell.sidebar_view();
    focus(&mut rt, keys::SEARCH_INPUT);
    rt.paste("invoices");
    settle(&mut rt);
    let m = &rt.state.shell;
    assert_eq!(m.filter.search(), "invoices");
    let after = m.sidebar_view();
    assert_eq!(
        after,
        SidebarView::build(&m.filter, m.groups.as_deref()),
        "the view is the model's"
    );
    let rows = |v: &SidebarView| v.groups.iter().map(|g| g.rows.len()).sum::<usize>();
    assert!(rows(&after) < rows(&before));
    // The tab counts are of the whole list, whatever the filter.
    assert_eq!(after.all, before.all);
}

#[test]
fn a_group_header_folds_its_group_and_says_so() {
    let mut rt = runtime(preview());
    let (key, first_row) = {
        let m = &rt.state.shell;
        let g = m
            .sidebar_view()
            .groups
            .into_iter()
            .find(|g| matches!(g.key, TaskGroupKey::Folder(_)) && !g.rows.is_empty())
            .expect("a folder with rows");
        (g.key, keys::row(&g.rows[0].id))
    };
    let header = keys::group(key);
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(&header).unwrap().is_expanded(), Some(true));
    assert!(tree.key(&first_row).is_some());

    press(&mut rt, &header);
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(&header).unwrap().is_expanded(), Some(false));
    assert!(tree.key(&first_row).is_none());
    let TaskGroupKey::Folder(id) = key else {
        unreachable!()
    };
    assert!(rt.state.shell.prefs.is_collapsed(id));

    press(&mut rt, &header);
    assert!(Tree::of(&rt).key(&first_row).is_some());
}

#[test]
fn only_a_folder_offers_new_task_and_a_press_goes_to_the_home_page_with_it_selected() {
    let mut rt = runtime(preview());
    let (folder, quick) = {
        let m = &rt.state.shell;
        let view = m.sidebar_view();
        let folder = view
            .groups
            .iter()
            .find_map(|g| match g.key {
                TaskGroupKey::Folder(id) => Some(id),
                TaskGroupKey::QuickChats => None,
            })
            .expect("a folder");
        let quick = view
            .groups
            .iter()
            .any(|g| g.key == TaskGroupKey::QuickChats);
        (folder, quick)
    };
    assert!(quick, "the sample has a quick chat");
    let tree = Tree::of(&rt);
    let button = tree.key(&keys::group_new_task(folder)).expect("new task");
    assert_eq!(button.role(), Role::Button);
    let name = tree.name(button).unwrap();
    assert!(name.starts_with(strings::SIDEBAR_GROUP_NEW_TASK), "{name}");
    // One per folder group, none for the quick chats.
    let count = tree
        .walk()
        .into_iter()
        .filter(|n| {
            n.author_id()
                .is_some_and(|k| k.starts_with("sidebar-group-new-task-"))
        })
        .count();
    assert_eq!(count, rt.state.shell.state.folders.len());

    press(
        &mut rt,
        &keys::section(tole_desktop_model::Section::Approvals),
    );
    press(&mut rt, &keys::group_new_task(folder));
    let m = &rt.state.shell;
    assert_eq!(m.state.section, tole_desktop_model::Section::NewTask);
    assert_eq!(m.state.selected_folder, Some(folder));
}

#[test]
fn pressing_a_row_asks_the_app_to_open_that_task() {
    let mut rt = runtime(preview());
    let id = rt
        .state
        .shell
        .sidebar_view()
        .groups
        .iter()
        .find_map(|g| g.rows.first().map(|r| r.id.clone()))
        .expect("a row");
    press(&mut rt, &keys::row(&id));
    assert_eq!(rt.state.shell.take_open(), Some(id));
    assert_eq!(rt.state.shell.take_open(), None);
}

#[test]
fn the_sidebar_is_as_wide_as_the_preferences_say() {
    let rt = runtime(preview());
    let want = rt.state.shell.prefs.sidebar_width();
    let tree = Tree::of(&rt);
    let side = tree.key(keys::SIDEBAR).unwrap();
    let bounds = side.bounds().expect("bounds");
    assert!(
        ((bounds.x1 - bounds.x0) - f64::from(want)).abs() < 1.0,
        "{bounds:?} vs {want}"
    );
}

#[test]
fn hostile_text_pasted_into_the_search_field_is_what_the_filter_kept() {
    let mut rt = runtime(preview());
    focus(&mut rt, keys::SEARCH_INPUT);
    let bell = '\u{7}';
    let bidi_override = '\u{202E}';
    let typed = format!("inv{bell}oice{bidi_override}s {}", "x".repeat(150));
    rt.paste(typed.clone());
    settle(&mut rt);
    let m = &rt.state.shell;
    let kept = m.filter.search().to_owned();
    assert_ne!(kept, typed, "the model cleaned and cut the text");
    assert!(kept.starts_with("invoices"), "{kept:?}");
    assert!(!kept.chars().any(|c| c.is_control() || c == bidi_override));
    assert_eq!(kept.chars().count(), MAX_SEARCH_CHARS);
    // The field shows exactly what the filter kept, in the model and in the tree.
    assert_eq!(m.search.text, kept);
    let tree = Tree::of(&rt);
    let input = tree.key(keys::SEARCH_INPUT).expect("the search field");
    assert_eq!(input.value(), Some(kept.as_str()));
}

#[test]
fn the_sentence_about_the_list_is_drawn_under_it_and_only_when_the_model_has_one() {
    let rt = runtime(preview());
    assert!(
        Tree::of(&rt).key(keys::LIST_NOTE).is_none(),
        "a list read whole says nothing"
    );
    for note in [ListNote::OnlyOpen, ListNote::Partial] {
        let mut m = preview();
        m.list_note = Some(note);
        let rt = runtime(m);
        assert_eq!(
            Tree::of(&rt).name_of(keys::LIST_NOTE).as_deref(),
            Some(strings::list_note(note))
        );
    }
}
