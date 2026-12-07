//! Sample automations for a window with no serve behind it: the four jobs of
//! board S6, their runs, and a hostile corpus. They are data, never a rule:
//! the switch, the tones, the notes and every word come out of the model.

use tole_desktop_model::{
    AutomationId, AutomationsView, HistoryStanding, Load, RawJob, RawRun, Scheduler, ToggleResult,
};

/// A sample job. `state` is the word the serve gives (`active`, `paused`).
pub fn job(id: &str, name: &str, schedule: &str, state: &str, last: Option<&str>) -> RawJob {
    RawJob {
        id: id.into(),
        name: name.into(),
        schedule: schedule.into(),
        timezone: "UTC".into(),
        state: state.into(),
        next_run: (state == "active").then_some(1_795_000_000),
        next: "2026-11-25 02:00 UTC".into(),
        last: last.map(str::to_owned),
        missed: 0,
        blocked: 0,
        created_by: "cli".into(),
        awaiting_review: false,
        folder: Some("/home/me/Reports".into()),
    }
}

/// Four jobs: one that passed, one that failed and is paused, one that stopped
/// to ask with missed runs, and one Tole made that waits for the owner.
pub fn jobs() -> Vec<RawJob> {
    let mut asking = job(
        "backups",
        "Check backups",
        "30 3 * * *",
        "active",
        Some("awaiting_approval"),
    );
    asking.missed = 2;
    let mut made = job("sorter", "Inbox sorter", "0 8 * * 1-5", "paused", None);
    made.created_by = "agent".into();
    made.awaiting_review = true;
    vec![
        job(
            "nightly",
            "Nightly report",
            "0 2 * * *",
            "active",
            Some("ok"),
        ),
        job(
            "cleanup",
            "Weekly cleanup",
            "0 9 * * 1",
            "paused",
            Some("error"),
        ),
        asking,
        made,
    ]
}

/// A list that was read, with the scheduler running inside the serve.
pub fn read(jobs: Vec<RawJob>) -> AutomationsView {
    let mut view = AutomationsView::default();
    view.page.loaded(jobs, Scheduler::new(true, Some("serve")));
    view
}

/// A sample run.
pub fn run(fire: &str, at: i64, status: &str, approval: Option<&str>, output: &str) -> RawRun {
    RawRun {
        fire_id: fire.into(),
        scheduled_for: at,
        status: Some(status.into()),
        session_id: Some("sess-1".into()),
        approval_id: approval.map(str::to_owned),
        output: output.into(),
        output_truncated: false,
    }
}

/// A list that was read, with the history of `id` selected and read.
pub fn with_history(id: &str, runs: Vec<RawRun>) -> AutomationsView {
    let mut view = read(jobs());
    let id = AutomationId::new(id);
    assert!(view.select(&id));
    view.page.history_loaded(&id, runs);
    view.history = HistoryStanding {
        load: Load::Ready,
        ..HistoryStanding::default()
    };
    view
}

/// Three runs: one that passed and was cut short, one that stopped to ask and
/// whose request is known, and one that failed.
pub fn runs() -> Vec<RawRun> {
    let mut passed = run(
        "f1",
        1_795_000_000,
        "ok",
        None,
        "Moved 12 files into folders.",
    );
    passed.output_truncated = true;
    vec![
        passed,
        run(
            "f2",
            1_794_900_000,
            "awaiting_approval",
            Some("apr-1"),
            "Stopped to ask: delete 3 old files.",
        ),
        run(
            "f3",
            1_794_800_000,
            "error",
            None,
            "The folder was not found.",
        ),
    ]
}

/// A history read only in part: older runs were not kept and the link of the
/// run that asked could not be looked up.
pub fn partial_history() -> AutomationsView {
    let mut view = with_history(
        "backups",
        vec![run("f4", 1_795_000_000, "awaiting_approval", None, "")],
    );
    view.history.links_known = false;
    view.history.more_at_least = 5;
    view
}

/// A first read that failed: no rows to show, so the failure stands where the
/// table would be.
pub fn failed() -> AutomationsView {
    let mut view = AutomationsView::default();
    view.page.load_failed("connection refused");
    view
}

/// A selected automation whose history could not be read.
pub fn history_failed() -> AutomationsView {
    let mut view = with_history("backups", Vec::new());
    view.history.load = Load::Failed("connection refused".into());
    view
}

/// A list the last read of which failed, with the rows of the read before it.
pub fn stale() -> AutomationsView {
    let mut view = read(jobs());
    view.page.load_failed("connection refused");
    view
}

/// A list read in part: three jobs of the answer have no room in the table.
pub fn left_out() -> AutomationsView {
    let mut view = read(jobs());
    view.left_out = 3;
    view
}

/// A refused switch: the job Tole made cannot be turned on from the window.
pub fn refused() -> AutomationsView {
    let mut view = read(jobs());
    let _ = view.page.request_toggle(&AutomationId::new("sorter"));
    view
}

/// A switch whose call waits for the serve.
pub fn busy() -> AutomationsView {
    let mut view = read(jobs());
    view.toggling = Some(AutomationId::new("nightly"));
    view
}

/// A list that was read while no scheduler runs.
pub fn no_scheduler() -> AutomationsView {
    let mut view = AutomationsView::default();
    view.page.loaded(jobs(), Scheduler::NotRunning);
    view
}

/// Text from outside, the way a hostile serve or a hostile model could write
/// it: bidirectional overrides, zero-width marks, control and escape
/// characters, line breaks, and far too long.
pub fn hostile_text(what: &str) -> String {
    format!("{what}\u{202E}\u{200B}reversed\u{1b}[31m\nsecond line\u{0}\u{7}\u{2028}end")
}

/// An id that reads the same as the first hostile job's once cleaned and is
/// another id: two jobs a window must not mix up.
pub fn twin_id() -> String {
    format!("{}\u{200B}", hostile_text("id-odd"))
}

/// A name that is only zero-width, bidirectional and control characters: it
/// cleans to nothing.
pub const BLANK_NAME: &str = "\u{200B}\u{202E}\u{7}\u{2060}\u{061C}\n";
/// The id of the row with that name: plain, so the model shows it as the name.
pub const BLANK_ID: &str = "blank-id";
/// An id that cleans to nothing as well.
pub const NAMELESS_ID: &str = "\u{200B}\u{202E}\u{2060}";

/// A page whose every word came from outside: names, ids, schedules, zones,
/// folders, the server's next-run text, run lines, output and the words of a
/// failed read and a refused switch.
pub fn hostile() -> AutomationsView {
    let long = "x".repeat(5_000);
    let mut odd = job(
        &hostile_text("id-odd"),
        &hostile_text("Name"),
        &hostile_text("0 2 * * *"),
        "active",
        Some("ok"),
    );
    odd.timezone = hostile_text("Zone");
    odd.folder = Some(hostile_text("/folder"));
    odd.next = hostile_text("Next");
    let mut tole = job(&long, &long, &long, "paused", Some("odd\u{202E}word"));
    tole.created_by = "agent".into();
    tole.awaiting_review = true;
    tole.folder = Some(long.clone());
    let mut twin = job(&twin_id(), &hostile_text("Twin"), "@daily", "paused", None);
    twin.created_by = "plugin\u{1b}".into();
    twin.awaiting_review = true;
    // A name of nothing but hidden characters: the model shows the id instead,
    // and, when the id is hidden too, its word for an automation without a name.
    let blank = job(BLANK_ID, BLANK_NAME, "0 3 * * *", "paused", None);
    let nameless = job(NAMELESS_ID, BLANK_NAME, "0 4 * * *", "paused", None);
    let mut view = read(vec![odd, tole, twin, blank, nameless]);
    let id = AutomationId::new(&hostile_text("id-odd"));
    assert!(view.select(&id));
    let mut asked = run(
        &hostile_text("fire"),
        1_795_000_000,
        "awaiting_approval",
        Some("apr\u{202E}-1"),
        &hostile_text("Output"),
    );
    asked.session_id = Some(hostile_text("session"));
    view.page.history_loaded(
        &id,
        vec![
            asked,
            run("f9", 0, "weird\u{1b}[0m", None, &long),
            run("f8", i64::MAX, "ok", None, ""),
        ],
    );
    view.history.load = Load::Ready;
    view.history.more_at_least = 1;
    // A refused switch: the server's own words, cleaned by the model.
    let _ = view
        .page
        .request_toggle(&AutomationId::new(&hostile_text("id-odd")));
    view.page.finish_toggle(ToggleResult::Refused {
        status: 500,
        message: hostile_text("Server"),
    });
    view
}
