//! Sample requests for a window with no serve behind it, built the way the
//! server sends them (the model's `ApprovalRequest` and `ActionSummary`).
//!
//! They are data, never a rule: the card, the care level, the words and the
//! countdown are what the model works out of them.

use tole_desktop_model::approvals::{
    ActionSummary, ApprovalRequest, ApprovalsAction as A, ApprovalsState, FetchId, Scope,
};

use crate::fixtures::SAMPLE_NOW_MS;

/// The clock of every scene.
pub const NOW: u64 = SAMPLE_NOW_MS;

/// A request as the server lists it: 14 minutes left of 15.
pub fn request(
    id: &str,
    kind: &str,
    target: &str,
    effect: &str,
    inside: bool,
    preview: &[&str],
) -> ApprovalRequest {
    let mut r = ApprovalRequest::new(id, "write_file", "pending");
    r.session_id = Some("sess-1".into());
    r.created_at_ms = Some(NOW - 60_000);
    r.expires_in_secs = Some(900);
    r.summary = Some(ActionSummary {
        kind: kind.into(),
        target: target.into(),
        effect: effect.into(),
        inside_workspace: inside,
        target_truncated: false,
        preview: preview.iter().map(|l| (*l).to_owned()).collect(),
        preview_truncated: preview.iter().any(|l| l.starts_with("\u{2026} (")),
    });
    r
}

/// The five lines of the report of board S5, and the server's marker for nine
/// more.
pub fn create_report() -> ApprovalRequest {
    request(
        "apr-1",
        "create_file",
        "Weekly report.txt",
        "adds",
        true,
        &[
            "+ Weekly report, 17 to 21 November",
            "+ ",
            "+ 1. Invoices: 36 sorted into monthly folders.",
            "+ 2. Meeting notes: 4 summaries written.",
            "+ 3. Next week: review the 2 invoices without a date.",
            "+ \u{2026} (9 more lines, see the full description) \u{2026}",
        ],
    )
}

pub fn replace_notes() -> ApprovalRequest {
    request(
        "apr-2",
        "replace_file",
        "Meeting summary.txt",
        "replaces_no_backup",
        true,
        &[
            "- Meeting on Monday",
            "+ Meeting on Tuesday",
            "  Notes follow.",
        ],
    )
}

pub fn delete_invoice() -> ApprovalRequest {
    request(
        "apr-3",
        "delete_file",
        "Old invoice 2025-03.pdf",
        "cannot_be_undone",
        true,
        &[],
    )
}

pub fn run_command() -> ApprovalRequest {
    let cmd = "cp -r invoices/ archive/2025 && echo done";
    request("apr-4", "run_program", cmd, "runs_program", true, &[cmd])
}

pub fn outside_folder() -> ApprovalRequest {
    request(
        "apr-5",
        "create_file",
        "../../etc/hosts",
        "adds",
        false,
        &["+ 127.0.0.1 example.test"],
    )
}

/// A target of 1,500 characters with no space to break at: over the display
/// bound, so the model cuts it and marks the cut.
pub fn long_target() -> ApprovalRequest {
    let target = "x".repeat(1500);
    let mut r = request(
        "apr-7",
        "create_file",
        &target,
        "adds",
        true,
        &["+ short line"],
    );
    r.description = Some(format!("path: {target}"));
    r
}

/// A target with a right-to-left override, a bell, a line break, a zero-width
/// space, a word joiner, an Arabic letter mark and the line and paragraph
/// separators: what a hostile path or command could carry.
pub fn hostile_target() -> ApprovalRequest {
    let target =
        "invoice\u{202e}fdp.exe\u{7}\nsecond line\u{200b}\u{2060}\u{61c}x\u{2028}y\u{2029}z";
    let cmd = "echo ok \u{202e}; rm -rf ~ \u{2066}";
    let mut r = request("apr-8", "run_program", target, "runs_program", true, &[cmd]);
    r.description = Some(cmd.to_owned());
    r.tool = "run\u{202e}_program\u{7}".into();
    r
}

/// A tool the server could not describe: no summary at all.
pub fn unknown_tool() -> ApprovalRequest {
    let mut r = ApprovalRequest::new("apr-6", "frobnicate", "pending");
    r.description = Some("frobnicate --everything".into());
    r.created_at_ms = Some(NOW - 60_000);
    r.expires_in_secs = Some(900);
    r
}

/// A row the server sent that this app cannot keep: its id has a space and a
/// mark outside the id charset.
pub fn unreadable() -> ApprovalRequest {
    ApprovalRequest::new("bad id!", "write_file", "pending")
}

/// A request of a helper Tole started, and a notification that was sent.
pub fn from_helper() -> ApprovalRequest {
    let mut r = run_command();
    r.id = "dap-7".into();
    r.session_id = None;
    r.child_node = Some("researcher".into());
    r.fingerprint = Some("1a2b3c4d".into());
    r.notified = vec!["gateway".into()];
    r
}

/// `r` made another request, `minutes_ago` minutes old.
pub fn at(mut r: ApprovalRequest, id: &str, minutes_ago: u64) -> ApprovalRequest {
    r.id = id.into();
    r.created_at_ms = Some(NOW - minutes_ago * 60_000);
    r
}

/// `r` made another request that ended with `status`.
pub fn ended(mut r: ApprovalRequest, id: &str, status: &str, minutes_ago: u64) -> ApprovalRequest {
    r.status = status.into();
    at(r, id, minutes_ago)
}

pub fn waiting_three() -> Vec<ApprovalRequest> {
    vec![
        at(create_report(), "apr-1", 3),
        at(run_command(), "apr-4", 2),
        at(outside_folder(), "apr-5", 1),
    ]
}

pub fn decided_three() -> Vec<ApprovalRequest> {
    vec![
        ended(replace_notes(), "apr-8", "approved", 30),
        ended(run_command(), "apr-9", "denied", 40),
        ended(from_helper(), "dap-10", "expired", 50),
    ]
}

/// A queue that was fetched once: `waiting` and `decided` are what the server
/// listed.
pub fn known(waiting: Vec<ApprovalRequest>, decided: Vec<ApprovalRequest>) -> ApprovalsState {
    let mut state = ApprovalsState::new();
    state.apply(A::FetchStarted(Scope::All, FetchId(1)));
    let rows = waiting.into_iter().chain(decided).collect();
    state.apply(A::Snapshot(rows, Scope::All, FetchId(1), NOW));
    state
}
