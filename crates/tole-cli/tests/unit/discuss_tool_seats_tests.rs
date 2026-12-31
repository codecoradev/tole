//! Unit tests of `discuss::tool`: reviewers with tools, wide discussions and what
//! the prompt shows. Moved out of `tool_tests.rs` unchanged (size guard).

use super::*;

/// A stand-in `tole` child: records its argv and env, hands in a report.
/// Each record is written to a temp name and renamed into place, so a
/// reader that sees the file sees all of it (`env` leaves the process in
/// several writes; see `delegate_tests::fake_tole`, #702).
fn reviewer_bin(dir: &Path) -> PathBuf {
    let p = dir.join("reviewer-bin");
    let body = "#!/bin/sh\nprev=\"\"\nfor a in \"$@\"; do [ \"$prev\" = \"--sessions-dir\" ] && D=\"$a\"; \
        prev=\"$a\"; done\nmkdir -p \"$D\"\nprintf '%s\\n' \"$@\" > \"$D/../argv.tmp\" && mv \"$D/../argv.tmp\" \"$D/../argv\"\n\
        env > \"$D/../env.tmp\" && mv \"$D/../env.tmp\" \"$D/../env\"\n\
        printf '%s' '{\"summary\":\"the plan is sound\",\"risks\":[]}' > \"$TOLE_DELEGATION_REPORT\"\n";
    crate::test_dir::write_executable(&p, body);
    p
}

fn reviewer_input(modes: Value) -> Value {
    let mut i = input();
    i["modes"] = modes;
    i
}

fn participant_nodes(r: &Rig) -> Vec<Node> {
    nodes(r)
        .into_iter()
        .filter(|n| n.task.starts_with(crate::delegate::PARTICIPANT_MARKER))
        .collect()
}

/// #704: `modes` is a closed enum, one entry per participant; a bad one is
/// refused before anything is carved or started.
#[test]
fn modes_are_a_closed_enum_with_one_entry_per_participant() {
    let r = rig("modes-bad", &[], 100, agreeable());
    for (modes, want) in [
        (json!(["inline"]), "one entry per participant"),
        (
            json!(["inline", "inline", "inline"]),
            "one entry per participant",
        ),
        (json!(["inline", "child"]), "inline or reviewer"),
        (
            json!(["inline", {"mode": "reviewer"}]),
            "inline or reviewer",
        ),
        (json!(["inline", "Reviewer"]), "inline or reviewer"),
        (json!("reviewer"), "array"),
    ] {
        let err = r.host.start(&reviewer_input(modes.clone())).unwrap_err();
        assert!(err.contains(want), "{modes}: {err}");
    }
    assert!(discussion_nodes(&r).is_empty(), "nothing was carved");
    assert!(participant_nodes(&r).is_empty());
    assert!(!r.dir.exists(), "nothing was written");
    // The opt-in is `modes` only: other spellings stay unknown fields.
    for field in ["mode", "reviewers", "independent", "tools"] {
        let mut i = input();
        i[field] = json!(["reviewer", "reviewer"]);
        let err = r.host.start(&i).unwrap_err();
        assert!(err.contains("unknown field"), "{field}: {err}");
    }
    // The schema offers the enum, and nothing else is allowed.
    let spec = DiscussTool(r.host.clone()).spec().unwrap();
    assert_eq!(
        spec["properties"]["modes"]["items"]["enum"],
        json!(["inline", "reviewer"])
    );
    assert_eq!(spec["properties"].as_object().unwrap().len(), FIELDS.len());
}

/// Without `modes` (or with every entry inline) no process starts: the
/// default is the inline discussion of #701.
#[test]
fn inline_is_the_default_and_starts_no_child() {
    let dir = tmp("bin-inline-default");
    let r = rig_with("inline-default", &[], 100, agreeable(), reviewer_bin(&dir));
    for modes in [Value::Null, json!(["inline", "inline"])] {
        let mut i = input();
        i["modes"] = modes;
        let out = r.host.start(&i).unwrap();
        assert_eq!(out["reviewers"], json!([]));
        wait_closed(&r, &id_of(&out));
    }
    assert!(participant_nodes(&r).is_empty());
}

/// #704: a reviewer runs as a read-only `consult` child of the caller's
/// goal: the profile must be seatable, its carve comes from the caller's
/// budget, and it has no allow list, plan mode and the participant marker.
#[cfg(unix)]
#[test]
fn a_reviewer_is_a_read_only_consult_child_within_the_callers_budget() {
    let dir = tmp("bin-reviewer");
    let r = rig_with("reviewer", &[], 100, agreeable(), reviewer_bin(&dir));
    let out = r
        .host
        .start(&reviewer_input(json!(["inline", "reviewer"])))
        .unwrap();
    assert_eq!(out["reviewers"], json!(["ops"]));
    wait_closed(&r, &id_of(&out));
    let kids = participant_nodes(&r);
    assert!(!kids.is_empty(), "the reviewer started a child");
    let goal = nodes(&r).into_iter().find(|n| n.parent.is_none()).unwrap();
    for k in &kids {
        assert_eq!(k.profile.as_deref(), Some("ops"));
        assert_eq!(k.mode, tole_core::delegation::Mode::Consult);
        assert!(k.allow.is_empty(), "{:?}", k.allow);
        assert_eq!(k.parent.as_deref(), Some(goal.id.as_str()));
        assert!(k.budget.tokens >= crate::discussion_host::INDEPENDENT_MIN_TOKENS);
        assert!(k.budget.tokens <= goal.budget.tokens);
    }
    let session = PathBuf::from(kids[0].session.clone().unwrap());
    let argv = std::fs::read_to_string(session.join("argv")).unwrap();
    assert!(argv.lines().any(|a| a == "--plan-mode"), "{argv}");
    let env = std::fs::read_to_string(session.join("env")).unwrap();
    assert!(env.contains("TOLE_DISCUSSION_PARTICIPANT=1\n"), "{env}");
    // Everything the caller is charged stays within its budget.
    let root = nodes(&r).into_iter().find(|n| n.id == goal.id).unwrap();
    assert!(root.own.tokens <= goal.budget.tokens);
}

/// A reviewer must be a profile the caller may delegate to, as every
/// participant: nothing starts for a refused one.
#[cfg(unix)]
#[test]
fn a_reviewer_must_be_a_profile_the_caller_may_seat() {
    let dir = tmp("bin-reviewer-seat");
    let r = rig_with(
        "reviewer-seat",
        &["read_file"],
        100,
        agreeable(),
        reviewer_bin(&dir),
    );
    let mut i = reviewer_input(json!(["inline", "reviewer"]));
    i["participants"] = json!(["coder", "wide"]);
    let err = r.host.start(&i).unwrap_err();
    assert!(err.contains("`wide`"), "{err}");
    assert!(discussion_nodes(&r).is_empty() && participant_nodes(&r).is_empty());
}

// ---- #856: the participant count is advice, not a limit ----

fn wide_rig(tag: &str, goal_budget: u64) -> Rig {
    let mut cfg = format!("[delegation]\ngoal_budget = {goal_budget}\n");
    for i in 1..=17 {
        cfg.push_str(&format!("[profiles.voice-{i}]\n"));
    }
    rig_cfg(tag, &cfg, &[], 100, agreeable(), PathBuf::from("/bin/true"))
}

fn wide_input(n: usize, budget: u64) -> Value {
    let mut i = input();
    i["participants"] = json!((1..=n).map(|k| format!("voice-{k}")).collect::<Vec<_>>());
    i["budget_tokens"] = json!(budget);
    i["max_rounds"] = json!(1);
    i
}

#[test]
fn the_result_carries_advice_above_eight_voices_and_none_at_eight() {
    let r = wide_rig("advice", 4_000_000);
    let at_eight = r.host.start(&wide_input(8, 600_000)).unwrap();
    assert!(at_eight.get("advice").is_none(), "{at_eight}");
    wait_closed(&r, &id_of(&at_eight));
    // Twelve voices are accepted: advice, not an error, and it runs.
    let out = r.host.start(&wide_input(12, 600_000)).unwrap();
    assert_eq!(out["status"], "running", "{out}");
    let advice = out["advice"].as_array().unwrap();
    assert_eq!(advice.len(), 1, "{out}");
    let line = advice[0].as_str().unwrap();
    assert!(
        line.starts_with("12 participants: more than 8 voices mostly add cost")
            && line.contains("3 to 8 is the sweet spot"),
        "{line}"
    );
    wait_closed(&r, &id_of(&out));
}

#[test]
fn a_budget_that_cannot_fit_one_round_is_advised_not_refused() {
    let r = wide_rig("advice-tiny", 4_000_000);
    let out = r.host.start(&wide_input(12, 2_000)).unwrap();
    let advice = out["advice"].as_array().unwrap();
    assert_eq!(advice.len(), 2, "{out}");
    assert!(
        advice[1]
            .as_str()
            .unwrap()
            .contains("budget escalation in round 1"),
        "{out}"
    );
    // It still cannot spend more than carved: the budget is the hard stop.
    let v = wait_closed(&r, &id_of(&out));
    assert!(v["tokens_used"].as_u64().unwrap() <= 2_000, "{v}");
}

#[test]
fn above_the_ceiling_the_tool_refuses_before_carving_and_names_it() {
    let r = wide_rig("ceiling", 4_000_000);
    let err = r.host.start(&wide_input(17, 600_000)).unwrap_err();
    assert!(
        err.contains("at most 16") && err.contains("ledger record"),
        "{err}"
    );
    assert!(discussion_nodes(&r).is_empty(), "nothing was carved");
    assert!(r.calls.lock().unwrap().is_empty());
    let spec = DiscussTool(Arc::clone(&r.host)).spec().unwrap().to_string();
    assert!(
        !spec.contains("1 to 8") && spec.contains("3 to 8 is the sweet spot"),
        "{spec}"
    );
}

/// #1041: the approval summary of `discuss` is code-derived: a fixed kind and
/// effect, the participants as the target, the question as raw preview.
#[test]
fn the_approval_summary_of_discuss_is_derived_by_code() {
    use tole_core::action_summary::{ActionEffect, ActionKind};
    let r = rig("summary", &[], 100, agreeable());
    let s = DiscussTool(r.host.clone())
        .action_summary(&json!({
            "question": "Ship it?\nOr wait?", "participants": ["coder", "ops"],
        }))
        .unwrap();
    assert_eq!(s.kind, ActionKind::StartDiscussion);
    // The participants are names the model sent: said so, not validated.
    assert_eq!(s.target, "2 participants (requested by the model)");
    assert_eq!(s.effect, ActionEffect::StartsDiscussion);
    assert!(!s.inside_workspace);
    // One line per participant, then the budget and rounds `describe`
    // showed, then the question.
    assert_eq!(
        s.preview.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "participant (requested by the model): coder",
            "participant (requested by the model): ops",
            "budget (requested by the model): half of your remaining tokens",
            &format!(
                "rounds (requested by the model): up to {}",
                discussion::DEFAULT_MAX_ROUNDS
            ),
            "question (from the model): Ship it?",
            "question (from the model): Or wait?",
        ]
    );
    let none = DiscussTool(r.host.clone())
        .action_summary(&json!({}))
        .unwrap();
    assert_eq!(none.target, "no named participants");
}

/// A secret of 49+ characters in a model-sent participant name is redacted
/// whole before the name is cut, so no head or tail of it reaches the summary.
#[test]
fn a_secret_in_a_participant_name_leaves_no_fragment() {
    const SECRET: &str = "tole1041-participant-secret-0123456789-abcdefghijklmnopqrstuvwxyz";
    tole_core::secrets::set_process_secrets(
        tole_core::secrets::process_secrets().with("TOLE_TEST_1041_PART", SECRET),
    );
    let r = rig("summary-secret", &[], 100, agreeable());
    let many: Vec<String> = (0..9).map(|i| format!("p{i}")).collect();
    let s = DiscussTool(r.host.clone())
        .action_summary(&json!({"question": "q", "participants": [SECRET, many]}))
        .unwrap();
    let all = format!("{} {:?}", s.target, s.preview);
    assert!(!all.contains("tole1041-participant"), "{all}");
    assert!(!all.contains("abcdefghij"), "{all}");
    assert!(all.contains("«TOLE_TEST_1041_PART»"), "{all}");
    // More participants than lines: counted, flagged.
    let s = DiscussTool(r.host.clone())
        .action_summary(&json!({"question": "q", "participants": many}))
        .unwrap();
    assert!(s.preview_truncated);
    assert!(s
        .preview
        .iter()
        .any(|l| l.contains("+3 more entries, see the full description")));
}

/// `describe` holds the whole question: the summary's cut markers point at it.
#[test]
fn describe_holds_the_whole_question() {
    let r = rig("describe-long", &[], 100, agreeable());
    let long = format!("{} TAIL_MARK", "word ".repeat(1000));
    let d = DiscussTool(r.host.clone()).describe(&json!({
        "question": long, "participants": ["coder"],
    }));
    assert!(d.contains("TAIL_MARK") && d.len() > 5000, "{}", d.len());
}
