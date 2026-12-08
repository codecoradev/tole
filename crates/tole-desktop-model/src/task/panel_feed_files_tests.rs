//! Tests of the Files tab's rows as the panel takes them from a feed: the files
//! the history says Tole wrote when the serve lists none, and a listing when it
//! gives one.

use super::panel_feed_tests::{call, feed_of, said, state};
use super::*;

#[test]
fn files_the_serve_cannot_list_are_the_ones_the_history_says_tole_wrote_never_a_folder() {
    let mut panel = TaskPanel::default();
    // A task that wrote nothing: loaded and empty, said as that.
    panel.adopt(&feed_of(&state([said(1, "go")])), false);
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Empty);
    assert!(panel.files_derived() && !panel.files_controls());
    // Two files written and one edited, one written and then deleted: the
    // latest change first, and none that is gone.
    let mut events = vec![said(1, "go")];
    events.extend(call(10, "write_file", Some("a.md"), true));
    events.extend(call(12, "edit_file", Some("sub/b.md"), true));
    events.extend(call(14, "write_file", Some("gone.md"), true));
    events.extend(call(16, "delete_file", Some("gone.md"), true));
    let t = state(events);
    panel.adopt(&feed_of(&t), false);
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Rows);
    let rows: Vec<_> = panel
        .files()
        .iter()
        .map(|f| (f.path.as_str(), f.action.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [("sub/b.md", Some("edited")), ("a.md", Some("written"))]
    );
    assert!(panel.files_derived() && panel.files_controls());
    assert_eq!(panel.partial(PanelTab::Files), None);
    // Sorted by path, then back: the history gives no times, so the newest
    // order is the order of the changes.
    panel.set_files_sort(FilesSort::Path);
    assert_eq!(panel.files()[0].path, "a.md");
    panel.set_files_sort(FilesSort::Newest);
    assert_eq!(panel.files()[0].path, "sub/b.md");
    // A history still being read says so under the rows, as Changes does.
    let mut reading = feed_of(&t);
    reading.complete = false;
    panel.adopt(&reading, true);
    assert_eq!(panel.partial(PanelTab::Files), Some(Partial::Reading));
    // A listing, when a serve gives one, replaces them and says it is not the
    // history's.
    let listed = PanelFeed {
        files: Some(vec![
            PanelFile {
                path: "b.md".into(),
                bytes: Some(1),
                time_ms: Some(2),
                action: None,
            },
            PanelFile {
                path: "a.md".into(),
                bytes: None,
                time_ms: None,
                action: None,
            },
        ]),
        complete: true,
        ..PanelFeed::default()
    };
    panel.adopt(&listed, false);
    assert_eq!(panel.body(PanelTab::Files, false), PanelBody::Rows);
    assert!(panel.files_controls() && !panel.files_derived());
    // Its owner's search survives the next, identical feed and a new one.
    panel.set_files_search("a.");
    panel.adopt(&listed, false);
    assert_eq!(panel.files().len(), 1);
    let mut changed = listed.clone();
    changed.complete = false;
    panel.adopt(&changed, false);
    assert_eq!(panel.files_search(), "a.");
}
