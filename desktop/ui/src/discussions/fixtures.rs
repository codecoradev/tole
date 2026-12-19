//! Sample data for a window with no serve behind it: the discussions, helpers
//! and reports of boards S14 and S15, and a hostile corpus. They are data,
//! never a rule: the groups, the tags, the gate and every word come out of the
//! model.

use tole_desktop_model::discussions::{
    CallResult, DiscussionId, DiscussionsView, EstimateSlot, RawCheck, RawDigest, RawDiscussion,
    RawEstimate, RawOutcome, RawProfile, RawRound, RawRow, RawSummary, StartRequest,
};

/// What an owner typed in the question box of board S15.
pub const QUESTION: &str =
    "Which invoice tool should we use next year? We send about 40 invoices a month.";
/// What an owner typed in the criteria box: one line each.
pub const CRITERIA: &str = "It names one tool and says why\nIt says what it costs per month";
/// The reason a failed read gives.
pub const NO_ANSWER: &str = "the server did not answer";
/// The reason a failed read of the helpers gives.
pub const NO_PROFILES: &str = "no route to profiles";

/// The id of the discussion the report scenes open.
pub const OPEN_ID: &str = "which-layout";

/// A discussion's id as the page holds it.
pub fn id(s: &str) -> DiscussionId {
    DiscussionId::new(s).expect("a sample id")
}

/// The helpers of board S15.
pub fn profiles() -> Vec<RawProfile> {
    [
        ("planner", "Puts the steps in order"),
        ("skeptic", "Looks for what could go wrong"),
        ("reviewer", "Checks it reads well"),
        ("bookkeeper", "Numbers"),
    ]
    .map(|(name, persona)| RawProfile {
        name: name.into(),
        persona: Some(persona.into()),
        error: None,
    })
    .to_vec()
}

fn row(id: &str, status: &str, question: &str, rounds: u64, used: u64) -> RawRow {
    RawRow {
        id: id.into(),
        status: status.into(),
        rounds: Some(rounds),
        tokens_used: Some(used),
        budget: Some(60_000),
        question: Some(question.into()),
        error: None,
    }
}

/// Four discussions: one open and paused, one running, two finished.
pub fn rows() -> Vec<RawRow> {
    vec![
        row(OPEN_ID, "open", "Which report layout?", 2, 24_000),
        row(
            "pick-tool",
            "open",
            "Which invoice tool should we use next year?",
            1,
            9_000,
        ),
        row(
            "sort-photos",
            "closed (report)",
            "Sort photos by year or by event?",
            3,
            31_000,
        ),
        row(
            "tone-email",
            "closed (escalate: budget)",
            "Tone for the client email",
            2,
            60_000,
        ),
    ]
}

/// A view with the list read, the helpers read and each open one's liveness
/// read (`which-layout` is paused, `pick-tool` runs).
pub fn read() -> DiscussionsView {
    let mut view = DiscussionsView::default();
    view.helpers.loaded(profiles());
    view.list.loaded(rows());
    view.list.live_read(
        &id(OPEN_ID),
        tole_desktop_model::discussions::Liveness::Interrupted,
    );
    view.list.live_read(
        &id("pick-tool"),
        tole_desktop_model::discussions::Liveness::Running,
    );
    view
}

fn round(n: u32, gate: &str, summary: RawSummary, met: bool) -> RawRound {
    RawRound {
        round: n,
        speakers: vec!["planner".into(), "skeptic".into()],
        summary,
        checklist: vec![
            RawCheck {
                met,
                evidence: "Found in the Reports folder.".into(),
            },
            RawCheck {
                met: false,
                evidence: "Nobody showed where this comes from.".into(),
            },
        ],
        gate: Some(gate.into()),
        tokens: 12_000,
        retries: u64::from(n == 2),
    }
}

fn digest() -> RawSummary {
    RawSummary::Digest(RawDigest {
        decisions: vec!["Start with invoices (planner, 3)".into()],
        claims: vec!["3 of the last 8 reports had unpaid invoices (planner, 2)".into()],
        disagreements: vec![(
            "Which section first".into(),
            vec![
                "Invoices (planner, 3)".into(),
                "Meetings (skeptic, 4)".into(),
            ],
        )],
        open_questions: vec!["Who reads it on Monday?".into()],
        actions: vec!["Draft both layouts (planner, 5)".into()],
    })
}

/// The discussion of board S14: two rounds, paused, nobody drives it.
pub fn paused() -> RawDiscussion {
    RawDiscussion {
        id: OPEN_ID.into(),
        status: "open".into(),
        question: "Should the weekly report start with invoices or with meetings?\nIt is read by the owner on Monday morning.".into(),
        criteria: vec![
            "It names one layout".into(),
            "It is backed by evidence from the folder".into(),
        ],
        participants: vec!["planner".into(), "skeptic".into(), "reviewer".into()],
        budget: 60_000,
        max_rounds: 5,
        tokens_used: 24_000,
        open_calls: 0,
        rounds: vec![
            round(1, "continue", digest(), true),
            round(2, "continue", RawSummary::Verbatim { speakers: vec!["planner".into()] }, true),
        ],
        outcome: None,
        state: "interrupted".into(),
    }
}

/// The same discussion while a thread of the serve runs it.
pub fn running() -> RawDiscussion {
    let mut raw = paused();
    raw.state = "running".into();
    raw
}

/// A discussion that finished with a report.
pub fn finished() -> RawDiscussion {
    let mut raw = paused();
    raw.id = "sort-photos".into();
    raw.status = "closed (report)".into();
    raw.state = "closed".into();
    raw.rounds.push(round(3, "report", digest(), true));
    raw.outcome = Some(RawOutcome {
        gate: "report".into(),
        why: "The helpers' answer meets your list.".into(),
        text: "Option A: sort by year.\nIt is how the owner already looks for photos.\n\nOption B: sort by event, with years inside.".into(),
    });
    raw
}

/// A view with `raw` open as the report of the discussion it names.
pub fn with_report(mut view: DiscussionsView, raw: RawDiscussion) -> DiscussionsView {
    view.select(Some(id(&raw.id)));
    view.report_loaded(raw);
    view
}

/// What the cost check says for `request`.
pub fn estimate(view: &mut DiscussionsView, request: StartRequest) {
    view.estimate = EstimateSlot::answered(
        request,
        CallResult::Done(RawEstimate {
            plan: "About 6 model calls a round for 2 helpers.\nThe note-taker adds one.".into(),
            advice: vec!["The reviewer works on its own copy and costs more.".into()],
            max_calls: 28,
            round_floor_tokens: 3_000,
        }),
    );
}

/// Text meant to break a window: bidirectional marks, control characters, a
/// run with no space to break at, markup and an escape sequence.
pub const HOSTILE: &str = "Evil\u{202E}gnp.exe \u{200B}zero\u{0007}bell \u{1b}[31mred AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// A list, helpers and a report made of [`HOSTILE`] text.
pub fn hostile() -> (DiscussionsView, RawDiscussion) {
    hostile_of(1)
}

/// As [`hostile`], with each text `times` over: long enough to reach every cut
/// the model makes.
pub fn hostile_of(times: usize) -> (DiscussionsView, RawDiscussion) {
    let hostile = HOSTILE.repeat(times);
    let mut view = DiscussionsView::default();
    view.helpers.loaded(vec![RawProfile {
        name: "planner".into(),
        persona: Some(hostile.clone()),
        error: None,
    }]);
    let mut hostile_row = row("hostile", "open", &hostile, 1, 1_000);
    hostile_row.error = None;
    view.list.loaded(vec![hostile_row]);
    view.list.live_read(
        &id("hostile"),
        tole_desktop_model::discussions::Liveness::Interrupted,
    );
    let lines = || vec![hostile.clone()];
    let raw = RawDiscussion {
        id: "hostile".into(),
        status: "closed (report)".into(),
        question: hostile.clone(),
        criteria: lines(),
        participants: vec!["planner".into()],
        budget: 60_000,
        max_rounds: 4,
        tokens_used: 1_000,
        open_calls: 0,
        rounds: vec![RawRound {
            round: 1,
            speakers: vec!["planner".into()],
            summary: RawSummary::Digest(RawDigest {
                decisions: lines(),
                claims: lines(),
                disagreements: vec![(hostile.clone(), lines())],
                open_questions: lines(),
                actions: lines(),
            }),
            checklist: vec![RawCheck {
                met: true,
                evidence: hostile.clone(),
            }],
            gate: Some("report".into()),
            tokens: 1_000,
            retries: 0,
        }],
        outcome: Some(RawOutcome {
            gate: "report".into(),
            why: hostile.clone(),
            text: hostile.clone(),
        }),
        state: "closed".into(),
    };
    (view, raw)
}

/// A request as a start would have sent it.
pub fn request() -> StartRequest {
    StartRequest {
        question: "Which invoice tool should we use next year?".into(),
        criteria: vec!["It names one tool and says why".into()],
        participants: vec!["planner".into(), "skeptic".into()],
        budget_tokens: 60_000,
        max_rounds: 4,
        id: Some("d-sample-1".into()),
    }
}

/// The cost check for exactly the request `form` makes against the helpers of
/// `view` (a sample form is always complete).
pub fn estimate_for(view: &mut DiscussionsView, form: &tole_desktop_model::discussions::NewForm) {
    if let Ok(request) = form.request(&view.helpers) {
        estimate(view, request);
    }
}
