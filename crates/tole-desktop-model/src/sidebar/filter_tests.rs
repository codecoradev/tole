use super::*;
use crate::prefs::PrefsAction;
use crate::skills::Badge;
use crate::task::Phase;
use crate::{Action, ShellState, ViewPrefs};

fn raw(id: &str, folder: &str, title: &str, preview: Option<&str>) -> RawTaskRow {
    RawTaskRow {
        id: id.into(),
        name: Some(title.into()),
        folder: folder.into(),
        last_activity_ms: Some(1),
        started: true,
        preview: preview.map(str::to_owned),
        ..RawTaskRow::default()
    }
}

fn shell() -> ShellState {
    let mut s = ShellState::new();
    s.apply(Action::AddFolder {
        name: "A".into(),
        path: "/a".into(),
    });
    s.apply(Action::AddFolder {
        name: "B".into(),
        path: "/b".into(),
    });
    s
}

fn groups(s: &ShellState) -> Vec<TaskGroup> {
    let raws = [
        raw("1", "/a", "Sort Invoices", Some("done with March")),
        raw("2", "/a", "Fix the printer", None),
        raw(
            "3",
            "/b",
            "Quarterly report",
            Some("needs the INVOICES total"),
        ),
        raw("4", "/zzz", "Quick question", None),
    ];
    let busy = RawTaskRow {
        live: true,
        busy: true,
        ..raw("5", "/b", "Photos", None)
    };
    let mut all = raws.to_vec();
    all.push(busy);
    s.task_groups(&all, &["2".to_owned(), "4".to_owned()])
}

fn ids(v: &SidebarView) -> Vec<&str> {
    v.groups
        .iter()
        .flat_map(|g| &g.rows)
        .map(|r| r.id.as_str())
        .collect()
}

fn sorted(mut v: Vec<&str>) -> Vec<&str> {
    v.sort();
    v
}

#[test]
fn with_no_filter_every_row_and_every_folder_header_shows() {
    let s = shell();
    let g = groups(&s);
    let v = SidebarView::build(&SidebarFilter::default(), Some(&g));
    assert_eq!(v.groups.len(), 3);
    assert_eq!(sorted(ids(&v)), ["1", "2", "3", "4", "5"]);
    assert_eq!((v.all, v.needs_you), (Badge::Count(5), Badge::Count(2)));
}

#[test]
fn the_needs_you_tab_lists_only_waiting_rows_and_counts_ignore_the_filter() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    assert!(f.apply(FilterAction::SetTab(SidebarTab::NeedsYou)));
    assert!(!f.apply(FilterAction::SetTab(SidebarTab::NeedsYou)));
    let v = SidebarView::build(&f, Some(&g));
    assert_eq!(sorted(ids(&v)), ["2", "4"]);
    assert!(v.groups.iter().all(|g| !g.rows.is_empty()));
    assert_eq!(v.tab_count_text(SidebarTab::All).as_deref(), Some("5"));
    assert_eq!(v.tab_count_text(SidebarTab::NeedsYou).as_deref(), Some("2"));
}

#[test]
fn a_folder_filter_keeps_one_group_and_quick_chats_can_be_chosen() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetFolder(Some(TaskGroupKey::Folder(
        s.folders[1].id,
    ))));
    assert_eq!(sorted(ids(&SidebarView::build(&f, Some(&g)))), ["3", "5"]);
    f.apply(FilterAction::SetFolder(Some(TaskGroupKey::QuickChats)));
    assert_eq!(ids(&SidebarView::build(&f, Some(&g))), ["4"]);
    f.apply(FilterAction::SetFolder(None));
    assert_eq!(ids(&SidebarView::build(&f, Some(&g))).len(), 5);
}

#[test]
fn a_status_filter_keeps_the_rows_of_that_phase() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    let pick = |f: &SidebarFilter| -> Vec<String> {
        let v = SidebarView::build(f, Some(&g));
        let mut out: Vec<String> = ids(&v).into_iter().map(str::to_owned).collect();
        out.sort();
        out
    };
    f.apply(FilterAction::SetStatus(Some(StatusFilter::Working)));
    assert_eq!(pick(&f), ["5"]);
    f.apply(FilterAction::SetStatus(Some(StatusFilter::NeedsYou)));
    assert_eq!(pick(&f), ["2", "4"]);
    f.apply(FilterAction::SetStatus(Some(StatusFilter::Done)));
    assert_eq!(pick(&f), ["1", "3"]);
}

#[test]
fn search_matches_title_and_preview_ignoring_case_and_needs_every_word() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetSearch("invoices".into()));
    assert_eq!(sorted(ids(&SidebarView::build(&f, Some(&g)))), ["1", "3"]);
    f.apply(FilterAction::SetSearch("  MARCH  sort ".into()));
    assert_eq!(ids(&SidebarView::build(&f, Some(&g))), ["1"]);
    f.apply(FilterAction::SetSearch("march printer".into()));
    assert!(SidebarView::build(&f, Some(&g)).is_empty_result());
}

#[test]
fn filters_combine_and_clear_filters_keeps_the_tab() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetTab(SidebarTab::NeedsYou));
    f.apply(FilterAction::SetFolder(Some(TaskGroupKey::Folder(
        s.folders[0].id,
    ))));
    f.apply(FilterAction::SetSearch("printer".into()));
    assert_eq!(ids(&SidebarView::build(&f, Some(&g))), ["2"]);
    assert!(f.is_narrowed());
    assert!(f.apply(FilterAction::ClearFilters));
    assert!(!f.is_narrowed() && f.tab == SidebarTab::NeedsYou);
}

#[test]
fn an_empty_result_is_not_an_unknown_list_and_keeps_the_counts() {
    let s = shell();
    let g = groups(&s);
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetSearch("zzzz".into()));
    let v = SidebarView::build(&f, Some(&g));
    assert!(v.groups.is_empty() && v.is_empty_result());
    assert_eq!(v.all, Badge::Count(5));
    let none = SidebarView::build(&SidebarFilter::default(), Some(&[]));
    assert!(none.is_empty_result());
    assert_eq!(
        none.tab_count_text(SidebarTab::NeedsYou),
        None,
        "a real zero shows nothing"
    );
}

#[test]
fn an_unknown_list_draws_the_unknown_mark_never_zero() {
    let v = SidebarView::build(&SidebarFilter::default(), None);
    assert_eq!(v, SidebarView::unknown());
    for tab in SidebarTab::ALL {
        assert_eq!(
            v.tab_count_text(tab).as_deref(),
            Some(crate::strings::BADGE_UNKNOWN)
        );
    }
    assert!(!v.is_empty_result(), "unknown is not 'no match'");
}

#[test]
fn the_search_text_is_cleaned_and_cut() {
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetSearch(format!(
        "a\nb\u{202E}{}",
        "x".repeat(500)
    )));
    assert!(f.search().chars().count() <= MAX_SEARCH_CHARS);
    assert!(f.search().starts_with("a b"));
    assert!(!f.search().contains('\u{2026}'), "a cut adds no ellipsis");
    assert_eq!(f.search().chars().count(), MAX_SEARCH_CHARS);
}

#[test]
fn the_keyboard_order_is_search_filter_tabs_then_groups_with_their_rows() {
    let s = shell();
    let g = groups(&s);
    let v = SidebarView::build(&SidebarFilter::default(), Some(&g));
    let stops = v.stops(&ViewPrefs::default());
    assert_eq!(
        stops[..4],
        [
            SidebarStop::Search,
            SidebarStop::Filter,
            SidebarStop::Tab(SidebarTab::All),
            SidebarStop::Tab(SidebarTab::NeedsYou)
        ]
    );
    assert_eq!(
        stops[4],
        SidebarStop::Group(TaskGroupKey::Folder(s.folders[0].id))
    );
    assert!(matches!(stops[5], SidebarStop::Row(_)));
    assert_eq!(stops.len(), 4 + 3 + 5);
    let mut prefs = ViewPrefs::default();
    prefs.apply(PrefsAction::ToggleGroup(s.folders[0].id));
    assert_eq!(
        v.stops(&prefs).len(),
        4 + 3 + 3,
        "a collapsed group's rows are no stops"
    );
}

#[test]
fn a_stopping_turn_is_still_working_and_a_lost_task_matches_no_status() {
    assert!(StatusFilter::Working.matches(Phase::Stopping));
    assert!(StatusFilter::Working.matches(Phase::Resuming));
    for s in StatusFilter::ALL {
        assert!(!s.matches(Phase::Offline) && !s.matches(Phase::Closed));
    }
}

#[test]
fn a_trailing_space_is_kept_so_a_bound_field_can_take_the_next_word() {
    let mut f = SidebarFilter::default();
    f.apply(FilterAction::SetSearch("foo ".into()));
    assert_eq!(f.search(), "foo ");
    f.apply(FilterAction::SetSearch("   ".into()));
    assert_eq!(f.search(), "");
    assert!(!f.is_narrowed());
}
