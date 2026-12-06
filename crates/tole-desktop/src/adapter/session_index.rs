//! The session index: `GET /sessions/index` pages to the model's [`IndexRead`].
//!
//! The route lists the workspace's sessions, past and live, newest first, one
//! bounded page at a time (`limit`, `cursor`). A [`Pages`] collects the pages
//! of one load: it maps each `PastSession` to a [`RawTaskRow`], follows
//! `nextCursor` while a page is full, and stops at [`MAX_PAGES`] pages, at a
//! cursor the serve repeated (a loop) and at a page with no rows but a cursor
//! (it would never end). It also bounds what it holds: a page adds at most
//! [`PAGE_LIMIT`] rows and a load at most [`MAX_ROWS`], whatever the serve
//! sent (the rows of an oversized page are never mapped). Whatever is left
//! unread or left out is `more`, which the model reads as a partial list;
//! nothing is read in its place.
//!
//! Mapping, field by field: `id` as sent (the model refuses one outside the
//! serve's charset), `name` as sent (the model cleans and cuts it), `folder` as
//! sent, `lastActivity` as the row's time, `entries > 0` as `started`, `live`
//! and `busy` as sent. The route carries no preview and no reply counter, so
//! the row has none. Text passes through raw, like every adapter: the model
//! makes it safe to draw. No I/O, no clock, no panic on server data.

use tole_client::{IndexQuery, PastSession, SessionIndex as Page};
use tole_desktop_model::{IndexRead, RawTaskRow};

/// The rows asked of each page (the route's own maximum).
pub const PAGE_LIMIT: usize = 100;
/// The most pages one load reads: with [`PAGE_LIMIT`] this is the model's
/// `MAX_INDEX_ROWS`, so a longer list is partial and says so.
pub const MAX_PAGES: usize = 5;

/// The most rows one load collects: the model's `MAX_INDEX_ROWS`.
pub const MAX_ROWS: usize = PAGE_LIMIT * MAX_PAGES;

/// A `PastSession` as the model's row.
pub fn raw_row(s: &PastSession) -> RawTaskRow {
    RawTaskRow {
        id: s.id.clone(),
        name: s.name.clone(),
        folder: s.folder.clone(),
        last_activity_ms: Some(s.last_activity),
        live: s.live,
        busy: s.busy,
        started: s.entries > 0,
        preview: None,
        new_replies: None,
    }
}

/// What to do after a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Ask for this page next.
    Cursor(String),
    /// The load is over: [`Pages::finish`].
    Done,
}

/// The pages of one load, collected.
#[derive(Debug, Default)]
pub struct Pages {
    read: IndexRead,
    pages: usize,
    /// The cursor the last page was asked with.
    asked: Option<String>,
}

impl Pages {
    pub fn new() -> Self {
        Pages::default()
    }

    /// The query for the next page (the first when no page came yet).
    pub fn query(&self) -> IndexQuery {
        IndexQuery {
            limit: Some(PAGE_LIMIT),
            cursor: self.asked.clone(),
        }
    }

    /// Whether a page was taken.
    pub fn has_pages(&self) -> bool {
        self.pages > 0
    }

    /// Take the page asked for with [`query`](Self::query).
    pub fn page(&mut self, page: &Page) -> Next {
        self.pages += 1;
        self.read.skipped = self.read.skipped.saturating_add(page.skipped);
        self.read.scan_truncated |= page.scan_truncated;
        // The serve was asked for PAGE_LIMIT rows and is not trusted to obey:
        // no page adds more than that, and a load never holds more than the
        // model keeps. What is left out is `more`, the list is partial.
        let room = MAX_ROWS
            .saturating_sub(self.read.rows.len())
            .min(PAGE_LIMIT);
        self.read
            .rows
            .extend(page.sessions.iter().take(room).map(raw_row));
        if page.sessions.len() > room {
            self.read.more = true;
        }
        let Some(next) = page.next_cursor.clone().filter(|c| !c.is_empty()) else {
            return Next::Done;
        };
        let stuck = self.asked.as_deref() == Some(next.as_str()) || page.sessions.is_empty();
        if stuck || self.pages >= MAX_PAGES {
            self.read.more = true;
            return Next::Done;
        }
        self.asked = Some(next.clone());
        Next::Cursor(next)
    }

    /// The load ends. `cut` says a later page failed: what was read stays, and
    /// the list is partial.
    pub fn finish(mut self, cut: bool) -> IndexRead {
        self.read.more |= cut;
        self.read
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(ids: &[&str], next: Option<&str>) -> Page {
        let rows: Vec<_> = ids
            .iter()
            .map(|id| {
                json!({"id": id, "name": null, "folder": "/w", "lastActivity": 5,
                       "entries": 2, "turns": 1, "parent": null, "live": false, "busy": false})
            })
            .collect();
        serde_json::from_value(json!({
            "sessions": rows, "nextCursor": next, "skipped": 0, "scanTruncated": false
        }))
        .expect("a page")
    }

    #[test]
    fn a_row_is_mapped_field_by_field_and_nothing_is_made_up() {
        let s: PastSession = serde_json::from_value(json!({
            "id": "s1", "name": "Mine", "folder": "/w/a", "lastActivity": 1700000000123u64,
            "entries": 0, "turns": 0, "parent": "p", "live": true, "busy": true
        }))
        .unwrap();
        let row = raw_row(&s);
        assert_eq!(row.id, "s1");
        assert_eq!(row.name.as_deref(), Some("Mine"));
        assert_eq!(row.folder, "/w/a");
        assert_eq!(row.last_activity_ms, Some(1_700_000_000_123));
        assert!(row.live && row.busy);
        assert!(!row.started, "no entries");
        assert_eq!((row.preview, row.new_replies), (None, None));
    }

    #[test]
    fn a_page_without_a_cursor_ends_the_load_whole() {
        let mut pages = Pages::new();
        assert_eq!(pages.query().cursor, None);
        assert_eq!(pages.page(&page(&["a", "b"], None)), Next::Done);
        let read = pages.finish(false);
        assert_eq!(read.rows.len(), 2);
        assert!(!read.more);
    }

    #[test]
    fn the_cursor_is_followed_and_the_pages_are_joined_in_order() {
        let mut pages = Pages::new();
        assert_eq!(
            pages.page(&page(&["a"], Some("c1"))),
            Next::Cursor("c1".into())
        );
        assert_eq!(pages.query().cursor.as_deref(), Some("c1"));
        assert_eq!(pages.query().limit, Some(PAGE_LIMIT));
        assert_eq!(pages.page(&page(&["b"], None)), Next::Done);
        let ids: Vec<_> = pages.finish(false).rows.into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn the_load_stops_at_the_page_cap_and_says_there_is_more() {
        let mut pages = Pages::new();
        for n in 1..MAX_PAGES {
            let cursor = format!("c{n}");
            assert_eq!(
                pages.page(&page(&["x"], Some(&cursor))),
                Next::Cursor(cursor)
            );
        }
        assert_eq!(pages.page(&page(&["x"], Some("more"))), Next::Done);
        assert!(pages.finish(false).more);
    }

    #[test]
    fn a_repeated_cursor_or_an_empty_page_with_a_cursor_never_loops() {
        let mut pages = Pages::new();
        pages.page(&page(&["a"], Some("c1")));
        assert_eq!(pages.page(&page(&["b"], Some("c1"))), Next::Done, "repeat");
        assert!(pages.finish(false).more);
        let mut pages = Pages::new();
        assert_eq!(pages.page(&page(&[], Some("c1"))), Next::Done, "empty");
        assert!(pages.finish(false).more);
    }

    #[test]
    fn what_the_serve_could_not_list_is_carried_and_a_failed_later_page_is_a_cut() {
        let mut p: Page = page(&["a"], Some("c1"));
        p.skipped = 3;
        p.scan_truncated = true;
        let mut pages = Pages::new();
        pages.page(&p);
        assert!(pages.has_pages());
        let read = pages.finish(true);
        assert_eq!(
            (read.skipped, read.scan_truncated, read.more),
            (3, true, true)
        );
        assert_eq!(read.rows.len(), 1);
    }

    #[test]
    fn a_page_the_serve_made_too_long_is_cut_and_the_list_is_partial() {
        let ids: Vec<String> = (0..PAGE_LIMIT + 50).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut pages = Pages::new();
        assert_eq!(pages.page(&page(&refs, None)), Next::Done);
        let read = pages.finish(false);
        assert_eq!(read.rows.len(), PAGE_LIMIT);
        assert!(read.more, "rows were left out");
    }

    #[test]
    fn five_full_pages_are_partial_and_a_full_last_page_at_the_cap_is_whole() {
        let ids: Vec<String> = (0..PAGE_LIMIT).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut pages = Pages::new();
        for n in 0..MAX_PAGES {
            let cursor = format!("c{n}");
            pages.page(&page(&refs, Some(&cursor)));
        }
        let read = pages.finish(false);
        assert_eq!(read.rows.len(), MAX_ROWS);
        assert!(read.more);
        // A full page that is the last one, exactly at the cap, is whole.
        let mut pages = Pages::new();
        for n in 0..MAX_PAGES - 1 {
            pages.page(&page(&refs, Some(&format!("c{n}"))));
        }
        assert_eq!(pages.page(&page(&refs, None)), Next::Done);
        let read = pages.finish(false);
        assert_eq!(read.rows.len(), MAX_ROWS);
        assert!(!read.more);
    }
}
