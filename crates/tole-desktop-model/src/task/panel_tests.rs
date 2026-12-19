//! Tests of the task panel: the fixed tabs, the load and empty states, the
//! stale rule, the Files search and sort, the History jump order and the
//! Usage context line.

use super::*;
use crate::strings;

fn file(path: &str, bytes: u64, time_ms: Option<u64>) -> PanelFile {
    PanelFile {
        path: path.into(),
        bytes: Some(bytes),
        time_ms,
        action: None,
    }
}

#[test]
fn a_fresh_panel_reads_not_read_on_every_tab() {
    let p = TaskPanel::default();
    for tab in PANEL_TABS {
        assert_eq!(p.body(tab, false), PanelBody::NotRead);
        assert_eq!(p.stale(tab), None);
    }
}

#[test]
fn an_idle_tab_with_a_call_out_reads_as_reading() {
    let p = TaskPanel::default();
    assert_eq!(p.body(PanelTab::Files, true), PanelBody::Reading);
}

#[test]
fn loading_reads_reading_then_ready_splits_empty_from_rows() {
    let mut p = TaskPanel::default();
    p.files_reading();
    assert_eq!(p.body(PanelTab::Files, false), PanelBody::Reading);
    p.files_loaded(vec![]);
    assert_eq!(p.body(PanelTab::Files, false), PanelBody::Empty);
    p.files_loaded(vec![file("a.md", 10, Some(1))]);
    assert_eq!(p.body(PanelTab::Files, false), PanelBody::Rows);
    assert_eq!(p.files_summary(), "1 files");
}

#[test]
fn a_failed_read_without_rows_fails_and_with_rows_goes_stale() {
    let mut p = TaskPanel::default();
    p.files_failed("the serve is down");
    assert_eq!(
        p.body(PanelTab::Files, false),
        PanelBody::Failed("the serve is down".into())
    );
    assert_eq!(p.stale(PanelTab::Files), None, "no rows: the failure shows");
    p.files_loaded(vec![file("a.md", 10, Some(1))]);
    p.files_failed("the serve is down");
    assert_eq!(p.body(PanelTab::Files, false), PanelBody::Rows);
    assert_eq!(
        p.stale(PanelTab::Files),
        Some(StaleWhy::Failed("the serve is down".into()))
    );
}

#[test]
fn the_search_filters_without_losing_rows_and_clearing_brings_them_back() {
    let mut p = TaskPanel::default();
    p.files_loaded(vec![
        file("src/main.rs", 1, Some(3)),
        file("docs/readme.md", 2, Some(2)),
        file("src/lib.rs", 3, Some(1)),
    ]);
    p.set_files_search("src");
    assert_eq!(p.files().len(), 2);
    assert!(p.files().iter().all(|f| f.path.contains("src")));
    p.set_files_search("");
    assert_eq!(p.files().len(), 3, "clearing the search brings rows back");
    // The search text is cleaned and cut like every model text.
    p.set_files_search(&format!("{}\u{200B}x", "a".repeat(MAX_SEARCH_CHARS)));
    assert!(p.files_search().starts_with('a'));
    assert!(!p.files_search().contains('\u{200B}'));
}

#[test]
fn the_sort_walks_newest_then_path_and_the_button_cycles_it() {
    let mut p = TaskPanel::default();
    p.files_loaded(vec![
        file("a.txt", 1, Some(1)),
        file("b.txt", 1, Some(9)),
        file("c.txt", 1, None),
    ]);
    assert_eq!(
        p.files()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["b.txt", "a.txt", "c.txt"],
        "newest first, a row with no time last"
    );
    assert_eq!(p.files_sort(), FilesSort::Newest);
    p.set_files_sort(FilesSort::next(p.files_sort()));
    assert_eq!(
        p.files()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["a.txt", "b.txt", "c.txt"],
        "path order differs from the newest order on this data"
    );
    assert_eq!(p.files_sort().label(), strings::PANEL_SORT_PATH);
    p.set_files_sort(p.files_sort().next());
    assert_eq!(
        p.files()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["b.txt", "a.txt", "c.txt"],
        "cycling back to Newest restores it"
    );
    assert_eq!(p.files_sort(), FilesSort::Newest);
}

#[test]
fn changes_carry_their_summary_and_clean_text() {
    let mut p = TaskPanel::default();
    p.changes_loaded(vec![
        PanelChange {
            path: format!("src/{}\u{200B}rs", "a".repeat(200)),
            action: "edited".into(),
        },
        PanelChange {
            path: "docs/b.md".into(),
            action: "created".into(),
        },
    ]);
    assert_eq!(p.changes().len(), 2);
    assert_eq!(p.changes()[0].action, "edited");
    assert_eq!(p.changes()[0].path.chars().count(), MAX_PATH_CHARS);
    assert_eq!(p.changes_summary(), "2 changed files");
    p.changes_reading();
    assert_eq!(p.body(PanelTab::Changes, false), PanelBody::Reading);
}

#[test]
fn history_sorts_by_sequence_for_the_jump_down() {
    let mut p = TaskPanel::default();
    p.history_loaded(vec![
        PanelHistoryEntry {
            seq: 7,
            text: "second".into(),
        },
        PanelHistoryEntry {
            seq: 3,
            text: "first".into(),
        },
    ]);
    assert_eq!(
        p.history().iter().map(|h| h.seq).collect::<Vec<_>>(),
        [3, 7],
        "a jump walks down the transcript"
    );
    assert_eq!(p.history()[0].text, "first");
    p.history_failed("gone");
    assert_eq!(
        p.stale(PanelTab::History),
        Some(StaleWhy::Failed("gone".into())),
        "kept rows go stale instead of blanking"
    );
    assert_eq!(p.body(PanelTab::History, false), PanelBody::Rows);
}

#[test]
fn usage_carries_the_context_line_and_unknown_stays_none() {
    let mut p = TaskPanel::default();
    assert_eq!(p.usage(), None);
    p.usage_loaded(PanelUsage {
        prompt_tokens: Some(1_000),
        completion_tokens: Some(500),
        context_permille: Some(480),
        cost_micros: None,
    });
    assert_eq!(
        p.usage().unwrap().context_text().as_deref(),
        Some("Context 48%")
    );
    p.usage_loaded(PanelUsage {
        context_permille: None,
        ..PanelUsage::default()
    });
    assert_eq!(p.usage().unwrap().context_text(), None);
    assert_eq!(p.body(PanelTab::Usage, false), PanelBody::Rows);
}

#[test]
fn every_tab_has_a_label_from_the_string_table() {
    for tab in PANEL_TABS {
        assert!(!tab.label().is_empty());
    }
    assert_eq!(PanelTab::Files.label(), strings::PANEL_TAB_FILES);
}

#[test]
fn a_long_file_list_is_kept_to_a_bound_and_drawn_to_a_smaller_one_and_says_so() {
    let mut p = TaskPanel::default();
    let many: Vec<PanelFile> = (0..MAX_FILE_ROWS + 50)
        .map(|n| file(&format!("f{n:05}.md"), 1, Some(n as u64)))
        .collect();
    p.files_loaded(many);
    assert_eq!(p.files().len(), MAX_FILE_ROWS, "kept to the bound");
    assert_eq!(
        p.partial(PanelTab::Files),
        Some(Partial::Cut(MAX_FILE_ROWS))
    );
    let (shown, more) = p.files_shown();
    assert_eq!(shown.len(), VISIBLE_ROWS);
    assert_eq!(more, MAX_FILE_ROWS - VISIBLE_ROWS);
    assert_eq!(shown[0].path, "f01999.md", "newest first");
    // A short list is drawn whole, with nothing more.
    p.files_loaded(vec![file("a.md", 1, Some(1))]);
    assert_eq!(p.files_shown().1, 0);
    assert_eq!(p.partial(PanelTab::Files), None);
}

#[test]
fn a_list_hidden_text_in_a_file_name_is_cleaned_before_it_is_drawn() {
    let mut p = TaskPanel::default();
    p.files_loaded(vec![file("a\u{202E}b\u{200B}\nc.md", 1, Some(1))]);
    assert_eq!(p.files()[0].path, "ab c.md");
    p.files_failed("x\u{202E}y\u{1b}[31m");
    let PanelBody::Rows = p.body(PanelTab::Files, false) else {
        panic!("kept rows go stale")
    };
    assert_eq!(
        p.stale(PanelTab::Files),
        Some(StaleWhy::Failed("xy [31m".into()))
    );
}

#[test]
fn the_context_line_never_reads_past_full() {
    let said = |permille| {
        PanelUsage {
            context_permille: Some(permille),
            ..PanelUsage::default()
        }
        .context_text()
    };
    assert_eq!(said(0).as_deref(), Some("Context 0%"));
    assert_eq!(said(1000).as_deref(), Some("Context 100%"));
    assert_eq!(said(1001).as_deref(), Some("Context 100%"));
    assert_eq!(said(u16::MAX).as_deref(), Some("Context 100%"));
}
