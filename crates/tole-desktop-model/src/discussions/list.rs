//! The list of discussions (`GET /discussions`): the rows the page draws and
//! what the list may be trusted for.

use super::id::DiscussionId;
use super::standing::{Liveness, Standing};
use crate::plain::{printable, Load};
use crate::skills::Badge;

/// Most rows kept. The serve lists at most this many ids (sorted, then cut,
/// with no marker that it cut): an answer of this size may be a part of the
/// owner's discussions.
pub const MAX_ROWS: usize = 200;
/// Most open rows a count is given for. The driver reads the open rows one
/// after the other, one a second, and again at least a minute after a round
/// began, so a reading is about a minute old while a round takes no longer than
/// that: past this many open rows a round takes longer than the minute, the
/// readings age with it, and no count is given. (Tied to the driver's pace by
/// a test there.)
pub const MAX_COUNTED_OPEN: usize = 60;
/// Longest question drawn on a row, in characters.
pub const MAX_QUESTION_CHARS: usize = 140;
/// Longest failure words kept.
pub const MAX_ERROR_CHARS: usize = 200;

/// A row of `GET /discussions`, field for field (`DiscussionRow` of the
/// client). The adapter copies it; this crate has no tole dependency.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawRow {
    pub id: String,
    pub status: String,
    pub rounds: Option<u64>,
    pub tokens_used: Option<u64>,
    pub budget: Option<u64>,
    pub question: Option<String>,
    pub error: Option<String>,
}

/// The groups of the page, in the order it draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Open and nothing drives it: the owner can resume or stop it.
    NeedsYou,
    Running,
    /// Open, and it is not known whether anything drives it.
    Open,
    Finished,
}

impl Group {
    pub const ALL: [Group; 4] = [
        Group::NeedsYou,
        Group::Running,
        Group::Open,
        Group::Finished,
    ];
}

/// One row, cleaned: every word from the serve is cut and made printable, and
/// the id is one the serve can have given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscussionRow {
    pub id: DiscussionId,
    pub standing: Standing,
    /// Whether anything drives it, from the discussion's own read; `None`
    /// while that was not read (the list route does not say).
    pub live: Option<Liveness>,
    /// The question, cleaned and cut; `None` when the row has none.
    pub question: Option<String>,
    pub rounds: Option<u64>,
    pub tokens_used: Option<u64>,
    pub budget: Option<u64>,
    /// Why an unreadable ledger could not be read, cleaned.
    pub error: Option<String>,
}

impl DiscussionRow {
    /// The row of `raw`; `None` for an id the serve cannot have given.
    pub fn new(raw: RawRow) -> Option<DiscussionRow> {
        let id = DiscussionId::new(&raw.id)?;
        let question = raw
            .question
            .as_deref()
            .map(|q| printable(q, MAX_QUESTION_CHARS))
            .filter(|q| !q.is_empty());
        Some(DiscussionRow {
            id,
            standing: Standing::parse(&raw.status),
            live: None,
            question,
            rounds: raw.rounds,
            tokens_used: raw.tokens_used,
            budget: raw.budget,
            error: raw
                .error
                .as_deref()
                .map(|e| printable(e, MAX_ERROR_CHARS))
                .filter(|e| !e.is_empty()),
        })
    }

    /// Whether the serve has not said, in a way the page knows, if anything
    /// drives this open discussion.
    pub fn live_unread(&self) -> bool {
        self.standing.is_open() && matches!(self.live, None | Some(Liveness::Unknown))
    }

    pub fn group(&self) -> Group {
        match (self.standing, self.live) {
            (Standing::Open, Some(Liveness::Interrupted)) => Group::NeedsYou,
            (Standing::Open, Some(Liveness::Running)) => Group::Running,
            (Standing::Open, _) => Group::Open,
            _ => Group::Finished,
        }
    }
}

/// The list as the page holds it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListState {
    pub load: Load,
    pub rows: Vec<DiscussionRow>,
    /// Rows of the answer that are not among `rows`: an id the serve cannot
    /// have given, a repeated id, or past [`MAX_ROWS`].
    pub left_out: usize,
    /// The answer held [`MAX_ROWS`] rows or more: the serve cuts its list at
    /// that size without saying so, so there may be discussions it did not
    /// send, and no count is given for a list that may be partial.
    pub maybe_cut: bool,
    /// How many reads of the list were taken in: a new one is told from the
    /// one before even when the rows read alike.
    pub reads: u32,
}

impl ListState {
    /// A fresh answer replaces the rows. A row that is open keeps what an
    /// earlier read said of whether it runs, until its own read says it
    /// again (`Self::live_read`).
    pub fn loaded(&mut self, raws: Vec<RawRow>) {
        self.loaded_more(raws, 0);
    }

    /// As [`Self::loaded`], when the adapter already left `more` rows out
    /// (past its own cap): they count as left out, so no count is given.
    pub fn loaded_more(&mut self, raws: Vec<RawRow>, more: usize) {
        let mut rows: Vec<DiscussionRow> = Vec::new();
        let mut left_out = more;
        self.maybe_cut = raws.len().saturating_add(more) >= MAX_ROWS;
        for raw in raws {
            match DiscussionRow::new(raw) {
                Some(row) if rows.len() < MAX_ROWS && !rows.iter().any(|r| r.id == row.id) => {
                    rows.push(row);
                }
                _ => left_out += 1,
            }
        }
        for row in &mut rows {
            if row.standing.is_open() {
                row.live = self
                    .rows
                    .iter()
                    .find(|old| old.id == row.id)
                    .and_then(|old| old.live);
            }
        }
        self.rows = rows;
        self.left_out = left_out;
        self.load = Load::Ready;
        self.reads = self.reads.wrapping_add(1);
    }

    /// The read failed. The old rows stay, marked by the load: they may be out
    /// of date and the page says so.
    pub fn failed(&mut self, message: &str) {
        self.load = Load::Failed(printable(message, MAX_ERROR_CHARS));
    }

    /// The read of one open discussion says whether anything drives it.
    pub fn live_read(&mut self, id: &DiscussionId, live: Liveness) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == *id) {
            if row.standing.is_open() {
                row.live = Some(live);
            }
        }
    }

    pub fn rows_in(&self, group: Group) -> impl Iterator<Item = &DiscussionRow> {
        self.rows.iter().filter(move |r| r.group() == group)
    }

    /// A probe of this open discussion failed: its last reading is no longer
    /// trusted (the count is unknown until it is read again).
    pub fn live_forget(&mut self, id: &DiscussionId) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == *id) {
            row.live = None;
        }
    }

    /// Open rows whose liveness has not been read (or was not understood).
    pub fn unread_open(&self) -> usize {
        self.rows.iter().filter(|r| r.live_unread()).count()
    }

    /// Whether the rows are all of the discussions, current, with each open
    /// one's liveness read: the only list a count may be given for.
    pub fn known(&self) -> bool {
        self.load == Load::Ready
            && self.left_out == 0
            && !self.maybe_cut
            && self.unread_open() == 0
            && self.open_rows() <= MAX_COUNTED_OPEN
    }

    /// How many rows are open.
    pub fn open_rows(&self) -> usize {
        self.rows.iter().filter(|r| r.standing.is_open()).count()
    }

    /// The count of the rail: discussions that wait for the owner (open and
    /// not driven by anything). `Unknown` while the list cannot say it, never
    /// a zero in its place. A reading of whether a discussion runs is as old
    /// as the driver's last probe of it: the driver probes the open rows one a
    /// second and starts a round at least a minute after the last began, so a
    /// reading is at most about a minute old while there are no more than
    /// [`MAX_COUNTED_OPEN`] open rows (a new list keeps what the last probe
    /// said until its own probe says it again). With more open rows a round
    /// takes longer than a minute and no count is given.
    pub fn needs_you(&self) -> Badge {
        if self.known() {
            Badge::Count(self.rows_in(Group::NeedsYou).count())
        } else {
            Badge::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn raw(id: &str, status: &str) -> RawRow {
        RawRow {
            id: id.into(),
            status: status.into(),
            question: Some(format!("question of {id}")),
            ..RawRow::default()
        }
    }

    #[test]
    fn a_hostile_id_is_left_out_and_text_is_cleaned() {
        let mut l = ListState::default();
        let mut bad = raw("ok", "open");
        bad.question = Some("a\u{202E}b\nc\u{1b}[31m".into());
        bad.error = Some("x\u{200B}y".repeat(300));
        l.loaded(vec![
            raw("A B", "open"),
            raw("ok", "open"),
            raw("ok", "open"),
            bad,
            raw("../x", "open"),
        ]);
        assert_eq!(l.rows.len(), 1);
        assert_eq!(l.left_out, 4, "two bad ids and two repeats");
        assert_eq!(l.rows[0].question.as_deref(), Some("question of ok"));
        let mut l = ListState::default();
        let mut hostile = raw("ok", "unreadable");
        hostile.question = Some("a\u{202E}b\nc\u{1b}[31m".into());
        hostile.error = Some("x\u{200B}y".repeat(300));
        l.loaded(vec![hostile]);
        let row = &l.rows[0];
        for text in [row.question.as_ref().unwrap(), row.error.as_ref().unwrap()] {
            assert!(!text.chars().any(crate::is_hidden_char), "{text:?}");
        }
        assert!(row.error.as_ref().unwrap().chars().count() <= MAX_ERROR_CHARS);
    }

    #[test]
    fn rows_are_grouped_by_whether_anything_drives_them() {
        let mut l = ListState::default();
        l.loaded(vec![
            raw("a", "open"),
            raw("b", "open"),
            raw("c", "open"),
            raw("d", "closed (report)"),
            raw("e", "closed (escalate: budget)"),
            raw("f", "unreadable"),
        ]);
        let id = |s: &str| DiscussionId::new(s).unwrap();
        l.live_read(&id("a"), Liveness::Running);
        l.live_read(&id("b"), Liveness::Interrupted);
        l.live_read(&id("d"), Liveness::Closed);
        let ids = |g| {
            l.rows_in(g)
                .map(|r| r.id.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Group::Running), ["a"]);
        assert_eq!(ids(Group::NeedsYou), ["b"]);
        assert_eq!(ids(Group::Open), ["c"]);
        assert_eq!(ids(Group::Finished), ["d", "e", "f"]);
        assert!(l.rows[3].live.is_none(), "a closed row takes no liveness");
    }

    #[test]
    fn the_count_is_unknown_until_the_list_can_say_it() {
        let mut l = ListState::default();
        assert_eq!(l.needs_you(), Badge::Unknown, "not read");
        l.loaded(vec![raw("a", "open"), raw("d", "closed (report)")]);
        assert_eq!(l.needs_you(), Badge::Unknown, "a liveness is not read");
        let a = DiscussionId::new("a").unwrap();
        l.live_read(&a, Liveness::Running);
        assert_eq!(l.needs_you(), Badge::Count(0));
        l.live_read(&a, Liveness::Interrupted);
        assert_eq!(l.needs_you(), Badge::Count(1));
        l.failed("no route");
        assert_eq!(l.needs_you(), Badge::Unknown, "a failed read");
        assert_eq!(l.rows.len(), 2, "the rows stay, marked by the load");
        l.loaded(vec![raw("a", "open"), raw("bad id", "open")]);
        assert_eq!(l.needs_you(), Badge::Unknown, "a row was left out");
    }

    #[test]
    fn no_count_is_given_past_the_open_rows_the_drivers_pace_can_keep_fresh() {
        let open = |n: usize| {
            let mut l = ListState::default();
            l.loaded((0..n).map(|i| raw(&format!("d{i}"), "open")).collect());
            for i in 0..n {
                let id = DiscussionId::new(&format!("d{i}")).unwrap();
                l.live_read(&id, Liveness::Interrupted);
            }
            l
        };
        assert_eq!(
            open(MAX_COUNTED_OPEN).needs_you(),
            Badge::Count(MAX_COUNTED_OPEN)
        );
        assert_eq!(
            open(MAX_COUNTED_OPEN + 1).needs_you(),
            Badge::Unknown,
            "a round of probes takes longer than the minute they are read in"
        );
    }

    #[test]
    fn a_state_nobody_recognised_is_not_a_reading() {
        let mut l = ListState::default();
        l.loaded(vec![raw("a", "open")]);
        let a = DiscussionId::new("a").unwrap();
        l.live_read(&a, Liveness::Unknown);
        assert!(l.rows[0].live_unread());
        assert_eq!(l.unread_open(), 1);
        assert_eq!(l.needs_you(), Badge::Unknown, "no confident count for it");
        l.live_read(&a, Liveness::Running);
        assert!(!l.rows[0].live_unread());
        l.live_forget(&a);
        assert_eq!(l.needs_you(), Badge::Unknown, "a failed probe is unknown");
    }

    #[test]
    fn a_reload_keeps_what_was_read_of_an_open_row() {
        let mut l = ListState::default();
        l.loaded(vec![raw("a", "open")]);
        let a = DiscussionId::new("a").unwrap();
        l.live_read(&a, Liveness::Interrupted);
        l.loaded(vec![raw("a", "open")]);
        assert_eq!(l.rows[0].live, Some(Liveness::Interrupted));
        l.loaded(vec![raw("a", "closed (report)")]);
        assert_eq!(l.rows[0].live, None, "a closed row is not driven");
    }

    #[test]
    fn rows_the_adapter_left_out_forbid_a_count() {
        let mut l = ListState::default();
        l.loaded_more(vec![raw("a", "closed (report)")], 3);
        assert_eq!(l.left_out, 3);
        assert_eq!(l.needs_you(), Badge::Unknown);
        l.loaded_more(vec![raw("a", "closed (report)")], 0);
        assert_eq!(l.needs_you(), Badge::Count(0));
    }

    #[test]
    fn a_list_of_the_size_the_serve_cuts_at_is_never_counted() {
        let rows = |n: usize| {
            (0..n)
                .map(|i| raw(&format!("d-{i:03}"), "closed (report)"))
                .collect()
        };
        let mut l = ListState::default();
        l.loaded(rows(MAX_ROWS - 1));
        assert_eq!(l.needs_you(), Badge::Count(0), "199 rows are all there is");
        l.loaded(rows(MAX_ROWS));
        assert_eq!(l.rows.len(), MAX_ROWS);
        assert!(l.maybe_cut && !l.known());
        assert_eq!(l.needs_you(), Badge::Unknown, "200 may be a part of them");
        l.loaded(rows(MAX_ROWS - 1));
        assert_eq!(
            l.needs_you(),
            Badge::Count(0),
            "a shorter list is whole again"
        );
        l.loaded_more(rows(MAX_ROWS), 5);
        assert_eq!(l.needs_you(), Badge::Unknown);
    }
}
