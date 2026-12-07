//! One task row of the sidebar.

use crate::plain::printable;
use crate::task::{phase_tone, status_row, title, Link, Phase, Run, StatusRow, Transcript};
use crate::task::{ApprovalInfo, MAX_TITLE_CHARS};
use crate::tokens::Tone;
use crate::FolderId;

use super::time::relative_time;

/// Longest preview line; a longer one is cut with an ellipsis.
pub const MAX_PREVIEW_CHARS: usize = 80;

/// A row as the driver reads it from `GET /sessions/index` (camelCase there),
/// plus what the route does not carry. The model never sees the route's type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawTaskRow {
    pub id: String,
    /// The operator's label; the route sends `null` for most sessions.
    pub name: Option<String>,
    /// The working directory the session recorded.
    pub folder: String,
    /// Milliseconds since the Unix epoch. `None` when the source has none.
    pub last_activity_ms: Option<u64>,
    pub live: bool,
    pub busy: bool,
    /// The session has entries (`entries > 0`).
    pub started: bool,
    /// The last line of the task. The index route never returns one, so this
    /// stays `None` until a source with a transcript line fills it.
    pub preview: Option<String>,
    /// Replies recorded against the task since the sidebar last showed it
    /// (`newReplies` of the index, when a source carries one). `None` is
    /// unknown: the row shows no counter, never a zero.
    pub new_replies: Option<u32>,
}

/// A task row, ready to draw by any renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    pub id: String,
    /// The task's name, cleaned and cut; `None` when it has none yet (the view
    /// shows its own word then).
    pub title: Option<String>,
    /// The folder it belongs to; `None` for a quick chat.
    pub folder: Option<FolderId>,
    /// Where the task is. A past session that left the server reads `Idle`
    /// ("Done"); only an id the approvals queue names reads `WaitingApproval`.
    pub status: StatusRow,
    pub last_activity_ms: Option<u64>,
    /// The line under the name, cleaned like transcript text, cut and never
    /// empty.
    pub preview: Option<String>,
    /// Replies recorded against the task since the sidebar last showed it.
    /// `None` is unknown and shows nothing — never a zero.
    pub new_replies: Option<u32>,
}

impl TaskRow {
    /// Builds a row. `waiting` says the approvals queue holds an OK for this
    /// task; `folder` is resolved by the caller (see [`super::group_rows`]).
    pub fn new(raw: &RawTaskRow, folder: Option<FolderId>, waiting: bool) -> Self {
        let mut run = Run::default();
        run.busy = raw.live && raw.busy;
        run.link = Link::Live;
        if waiting {
            run.approvals.push(ApprovalInfo {
                id: raw.id.clone(),
                tool: String::new(),
                summary: None,
            });
        }
        let mut status = status_row(&Transcript::default(), &run, false, false);
        status.started = raw.started || raw.live;
        TaskRow {
            id: raw.id.clone(),
            title: raw
                .name
                .as_deref()
                .map(|n| printable(n, MAX_TITLE_CHARS))
                .filter(|t| !t.is_empty()),
            folder,
            status,
            last_activity_ms: raw.last_activity_ms,
            preview: raw
                .preview
                .as_deref()
                .map(|p| printable(p, MAX_PREVIEW_CHARS))
                .filter(|p| !p.is_empty()),
            new_replies: raw.new_replies,
        }
    }

    /// An open task has its transcript: the name from its first words
    /// ([`title`]) fills in when the index gave none.
    pub fn titled_from(mut self, transcript: &Transcript) -> Self {
        if self.title.is_none() {
            self.title = title(transcript);
        }
        self
    }

    pub fn phase(&self) -> Phase {
        self.status.phase
    }

    /// The colour of the status chip, from the same rule as the task view.
    pub fn tone(&self) -> Tone {
        phase_tone(&self.status)
    }

    /// The "Needs you" chip: exactly the rows waiting for an OK.
    pub fn needs_you(&self) -> bool {
        self.status.phase == Phase::WaitingApproval
    }

    /// "2m", "1d"; `None` with no last activity. `now_ms` comes from the host.
    pub fn time_text(&self, now_ms: u64) -> Option<String> {
        self.last_activity_ms.map(|t| relative_time(now_ms, t))
    }

    /// What kind of task the row is, for the chip: a quick chat (no folder the
    /// owner added) or a task of the folder. The label text itself lives in
    /// the string table.
    pub fn kind(&self) -> RowKind {
        match self.folder {
            Some(_) => RowKind::Task,
            None => RowKind::QuickChat,
        }
    }

    /// "N new replies" as a number, when the source knows one. Unknown stays
    /// unknown (`None`), never a zero.
    pub fn replies(&self) -> Option<u32> {
        self.new_replies
    }
}

/// What kind of task a row is; the chip text is [`crate::strings`]' job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Task,
    QuickChat,
}

/// How many of `rows` need the owner (the "Needs you" tab count).
pub fn needs_you(rows: &[TaskRow]) -> usize {
    rows.iter().filter(|r| r.needs_you()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: &str) -> RawTaskRow {
        RawTaskRow {
            id: id.into(),
            folder: "/w".into(),
            started: true,
            ..RawTaskRow::default()
        }
    }

    #[test]
    fn the_phase_comes_from_live_busy_and_the_approvals_queue() {
        let done = TaskRow::new(&raw("a"), None, false);
        assert_eq!((done.phase(), done.tone()), (Phase::Idle, Tone::Good));
        let busy = RawTaskRow {
            live: true,
            busy: true,
            ..raw("b")
        };
        let busy = TaskRow::new(&busy, None, false);
        assert_eq!((busy.phase(), busy.tone()), (Phase::Working, Tone::Good));
        let waiting = TaskRow::new(&raw("c"), None, true);
        assert_eq!(waiting.phase(), Phase::WaitingApproval);
        assert_eq!(waiting.tone(), Tone::Attention);
        assert!(waiting.needs_you() && !done.needs_you() && !busy.needs_you());
    }

    #[test]
    fn waiting_wins_over_busy() {
        let r = RawTaskRow {
            live: true,
            busy: true,
            ..raw("a")
        };
        assert!(TaskRow::new(&r, None, true).needs_you());
    }

    #[test]
    fn a_session_with_no_entries_is_neutral() {
        let r = RawTaskRow {
            started: false,
            ..raw("a")
        };
        assert_eq!(TaskRow::new(&r, None, false).tone(), Tone::Neutral);
    }

    #[test]
    fn title_and_preview_are_cleaned_and_cut_and_empty_ones_are_none() {
        let r = RawTaskRow {
            name: Some("a\nb\u{202E}c".into()),
            preview: Some("x".repeat(200)),
            ..raw("a")
        };
        let row = TaskRow::new(&r, None, false);
        assert_eq!(row.title.as_deref(), Some("a bc"));
        let p = row.preview.unwrap();
        assert_eq!(p.chars().count(), MAX_PREVIEW_CHARS);
        assert!(p.ends_with('\u{2026}'));
        let blank = RawTaskRow {
            name: Some(" \n ".into()),
            preview: Some("\t".into()),
            ..raw("a")
        };
        let row = TaskRow::new(&blank, None, false);
        assert_eq!((row.title, row.preview), (None, None));
    }

    #[test]
    fn time_text_uses_the_given_clock_and_a_missing_time_has_none() {
        let r = RawTaskRow {
            last_activity_ms: Some(1_000_000),
            ..raw("a")
        };
        let row = TaskRow::new(&r, None, false);
        assert_eq!(row.time_text(1_000_000 + 125_000).as_deref(), Some("2m"));
        assert_eq!(TaskRow::new(&raw("b"), None, false).time_text(5), None);
    }

    #[test]
    fn an_open_task_names_itself_from_its_first_words() {
        let mut t = Transcript::default();
        t.apply(&crate::task::TaskEvent::UserMessage {
            seq: 1,
            text: "Sort the invoices".into(),
            images: 0,
            kind: crate::task::UserKind::Prompt,
        });
        let row = TaskRow::new(&raw("a"), None, false).titled_from(&t);
        assert_eq!(row.title.as_deref(), Some("Sort the invoices"));
        let named = RawTaskRow {
            name: Some("Mine".into()),
            ..raw("a")
        };
        let row = TaskRow::new(&named, None, false).titled_from(&t);
        assert_eq!(row.title.as_deref(), Some("Mine"));
    }

    #[test]
    fn kind_and_replies_carry_the_row_chip_and_counter() {
        let folder_row = TaskRow::new(&raw("a"), Some(crate::FolderId(1)), false);
        let quick = TaskRow::new(&raw("b"), None, false);
        assert_eq!(folder_row.kind(), RowKind::Task);
        assert_eq!(quick.kind(), RowKind::QuickChat);
        assert_eq!(
            (
                crate::strings::sidebar_row_chip(folder_row.kind()),
                crate::strings::sidebar_row_chip(quick.kind())
            ),
            ("Task", "Quick chat")
        );
        let none = TaskRow::new(&raw("c"), None, false);
        assert_eq!(none.replies(), None);
        assert_eq!(crate::strings::sidebar_replies_text(None), None);
        // Unknown never draws a zero, and the singular and plural split at one.
        assert_eq!(
            crate::strings::sidebar_replies_text(Some(0)),
            None,
            "a source that says zero stays silent"
        );
        assert_eq!(
            crate::strings::sidebar_replies_text(Some(1)).as_deref(),
            Some("1 new reply")
        );
        assert_eq!(
            crate::strings::sidebar_replies_text(Some(3)).as_deref(),
            Some("3 new replies")
        );
        let with_replies = RawTaskRow {
            new_replies: Some(3),
            ..raw("d")
        };
        assert_eq!(TaskRow::new(&with_replies, None, false).replies(), Some(3));
    }

    #[test]
    fn needs_you_counts_only_waiting_rows() {
        let rows = [
            TaskRow::new(&raw("a"), None, true),
            TaskRow::new(&raw("b"), None, false),
            TaskRow::new(&raw("c"), None, true),
        ];
        assert_eq!(needs_you(&rows), 2);
    }
}
