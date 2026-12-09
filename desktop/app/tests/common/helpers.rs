//! Helpers over the double: the Approvals page, hostile text, index rows.

use super::*;
use tole_desktop_model::FolderTarget;
use tole_rune_app::opener::FolderOpener;

/// The window goes to the Approvals page, as a press on the rail does.
pub fn open_page(host: &mut LiveHost) {
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::Approvals));
}

/// The ids on a tab of the page's own queue.
pub fn ids(host: &LiveHost, tab: Tab) -> Vec<String> {
    let q = &host.shell().approvals.queue;
    q.rows(tab, host.shell().now_ms)
        .into_iter()
        .map(|r| r.id)
        .collect()
}

/// The answers among the calls the double was given.
pub fn decides(calls: &[ApprovalsCall]) -> Vec<(String, Decision)> {
    calls
        .iter()
        .filter_map(|c| match c {
            ApprovalsCall::Decide { id, decision } => Some((id.clone(), *decision)),
            _ => None,
        })
        .collect()
}

/// A window on the Approvals page with `a1` and `a2` waiting, read once.
pub fn two_waiting() -> (LiveHost, Handle, Rc<std::cell::Cell<u64>>) {
    let (mut host, app, clock) = paged();
    {
        let mut a = app.borrow_mut();
        a.queue = known(vec![request("a1"), request("a2")]);
        a.approvals = Badge::Count(2);
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    (host, app, clock)
}

/// No character of `text`, a string the page shows, is one the owner must never
/// be shown (the model's own predicate). Asserts on the string itself: a Debug
/// rendering escapes exactly the characters this looks for.
pub fn assert_clean(what: &str, text: &str) {
    assert!(
        !text.chars().any(is_hidden_char),
        "{what} holds a hidden character: {text:?}"
    );
}

/// [`assert_clean`] over several texts of one thing.
pub fn assert_all_clean<'a>(what: &str, texts: impl IntoIterator<Item = &'a str>) {
    for text in texts {
        assert_clean(what, text);
    }
}

/// A row of the index as the adapter maps it: a session of `/w/Invoices` last
/// active at `at`, with `entries`.
pub fn past(id: &str, at: u64) -> tole_desktop_model::RawTaskRow {
    tole_desktop_model::RawTaskRow {
        id: id.into(),
        folder: "/w/Invoices".into(),
        last_activity_ms: Some(at),
        started: true,
        ..tole_desktop_model::RawTaskRow::default()
    }
}

/// An index the driver read whole: `rows`, newest first.
pub fn listed(rows: Vec<tole_desktop_model::RawTaskRow>) -> SessionIndex {
    SessionIndex::from_read(tole_desktop_model::IndexRead {
        rows,
        ..tole_desktop_model::IndexRead::default()
    })
}

/// The opener double: records what it was asked to show and answers what the
/// test scripted, so no test opens a window on the machine it runs on. While
/// `open_folder_answer` is `None` it answers nothing, until the test sets one.
pub struct FakeOpener(pub Handle);

impl FolderOpener for FakeOpener {
    fn start(&self, ticket: u64, target: &FolderTarget) {
        let mut s = self.0.borrow_mut();
        s.folders_opened.push(target.path().to_owned());
        s.open_folder_held.push(ticket);
    }

    fn finished(&self) -> Vec<(u64, OpenOutcome)> {
        let mut s = self.0.borrow_mut();
        let Some(answer) = s.open_folder_answer else {
            return Vec::new();
        };
        s.open_folder_held.drain(..).map(|t| (t, answer)).collect()
    }
}
