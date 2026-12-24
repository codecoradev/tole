use super::*;

fn env(v: Option<&'static str>) -> impl Fn(&str) -> Option<String> {
    move |k| (k == APPROVAL_ENV).then(|| v.map(String::from)).flatten()
}

use crate::test_dir::TestDir;
fn ws(tag: &str) -> TestDir {
    let d = TestDir::new(&format!("tole-skapprove-cli-{tag}"));
    let s = d.join("skills").join("demo");
    std::fs::create_dir_all(&s).unwrap();
    std::fs::write(
        s.join("SKILL.md"),
        "---\nname: demo\ndescription: \"d\"\n---\nb",
    )
    .unwrap();
    d
}

#[test]
fn the_setting_is_required_by_default_and_off_is_explicit() {
    let dir = ws("env");
    let path = dir.join("approvals.json");
    // Owner decision 2026-11-11: required unless the environment opts
    // out explicitly.
    for unset in [None, Some(""), Some(" ")] {
        assert_eq!(
            gate_from(&env(unset), Some(&path)).unwrap().0,
            Gate::Approved(Arc::new(Approvals::default())),
            "{unset:?}"
        );
    }
    assert_eq!(
        gate_from(&env(Some(" off ")), Some(&path)).unwrap().0,
        Gate::Open
    );
    let (gate, notes) = gate_from(&env(Some("required")), Some(&path)).unwrap();
    assert_eq!(gate, Gate::Approved(Arc::new(Approvals::default())));
    assert!(notes.is_empty());
    // No CodeCora home: required, nothing approved, with a note.
    let (gate, notes) = gate_from(&env(Some("required")), None).unwrap();
    assert_eq!(gate, Gate::Approved(Arc::new(Approvals::default())));
    assert!(notes[0].contains("unresolvable"), "{notes:?}");
    // A bad value or a malformed file fails startup.
    assert!(gate_from(&env(Some("yes")), Some(&path)).is_err());
    std::fs::write(&path, "nope").unwrap();
    assert!(gate_from(&env(Some("required")), Some(&path)).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only the environment can opt out: no config key exists for it, and
/// the config schema refuses unknown keys, so a project config cannot
/// loosen the gate.
#[test]
fn a_project_config_cannot_turn_approval_off() {
    let p = Path::new("/repo/.tole/config.toml");
    for src in [
        "skill_approval = \"off\"\n",
        "skills_approval = \"off\"\n",
        "[skills]\napproval = \"off\"\n",
        "TOLE_SKILL_APPROVAL = \"off\"\n",
    ] {
        assert!(crate::config::parse(src, p).is_err(), "{src}");
    }
}

/// Migration UX: one note with the count and the fix, no description.
#[test]
fn unapproved_skills_get_one_note_and_a_doctor_line() {
    let dir = ws("note");
    let s = dir.join("skills").join("other");
    std::fs::create_dir_all(&s).unwrap();
    std::fs::write(
        s.join("SKILL.md"),
        "---\nname: other\ndescription: \"SECRET PLAN\"\n---\nb",
    )
    .unwrap();
    let mut a = Approvals::default();
    a.approve(&read_package(Some(&dir), "demo").unwrap(), 1);
    let gate = Gate::Approved(Arc::new(a.clone()));
    assert_eq!(unapproved_count(Some(&dir), &gate), 1);
    let note = startup_note(Some(&dir), &gate).unwrap();
    assert_eq!(
        note,
        "1 skill(s) unavailable until approved \
             (tole skills list; tole skills approve <name> --hash <h>)"
    );
    assert_eq!(startup_note(Some(&dir), &Gate::Open), None);
    a.approve(&read_package(Some(&dir), "other").unwrap(), 1);
    assert_eq!(
        startup_note(Some(&dir), &Gate::Approved(Arc::new(a.clone()))),
        None
    );
    // doctor: the same count and hint; a warning when nothing can ever
    // be approved; the explicit opt-out is reported.
    let path = dir.join("approvals.json");
    let lines = doctor_lines(&env(None), Some(&path), Some(&dir)).join("\n");
    assert!(
        lines.contains("! skills: 2 skill(s) unavailable until approved"),
        "{lines}"
    );
    assert!(!lines.contains("SECRET"), "{lines}");
    let lines = doctor_lines(&env(None), None, Some(&dir)).join("\n");
    assert!(
        lines.contains("! skills:") && lines.contains("unresolvable"),
        "{lines}"
    );
    let lines = doctor_lines(&env(Some("off")), Some(&path), Some(&dir)).join("\n");
    assert!(lines.contains("TOLE_SKILL_APPROVAL=off"), "{lines}");
    a.save(&path).unwrap();
    let lines = doctor_lines(&env(None), Some(&path), Some(&dir)).join("\n");
    assert!(
        lines.contains("all 2 discovered skill(s) approved"),
        "{lines}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review note on #617: approving without `--hash` needs an owner at
/// a terminal who says yes; a script must pass the reviewed hash.
#[test]
fn approval_needs_the_reviewed_hash_or_an_interactive_yes() {
    let h = "sha256:aa";
    let never = || -> Option<String> { panic!("must not prompt") };
    assert!(consent(h, Some(h), false, never).is_ok());
    assert!(consent(h, Some(h), true, never).is_ok());
    assert!(consent(h, Some("sha256:bb"), false, never).is_err());
    let err = consent(h, None, false, never).unwrap_err();
    assert!(err.contains("--hash"), "{err}");
    for yes in ["y", "Y", "yes", " yes\n"] {
        assert!(consent(h, None, true, || Some(yes.into())).is_ok(), "{yes}");
    }
    for no in ["", "n", "no", "maybe"] {
        assert!(consent(h, None, true, || Some(no.into())).is_err(), "{no}");
    }
    assert!(consent(h, None, true, || None).is_err(), "EOF is a no");
}

#[test]
fn approve_pins_the_reviewed_hash_and_list_shows_each_status() {
    let dir = ws("approve");
    let mut a = Approvals::default();
    assert!(status_line(Some(&dir), "demo", &a).starts_with("demo  not approved  sha256:"));
    // The reviewed hash no longer matches: refused, nothing recorded.
    let err = approve(Some(&dir), "demo", Some("sha256:00"), &mut a, 1).unwrap_err();
    assert!(err.contains("review it again"), "{err}");
    assert!(a.skills.is_empty());
    let hash = read_package(Some(&dir), "demo").unwrap().hash;
    approve(Some(&dir), "demo", Some(&hash), &mut a, 1_700_000_000).unwrap();
    assert_eq!(
        status_line(Some(&dir), "demo", &a),
        format!("demo  approved  {hash}  2023-11-14 22:13 UTC")
    );
    std::fs::write(dir.join("skills/demo/extra.md"), "x").unwrap();
    assert!(status_line(Some(&dir), "demo", &a).contains("changed since approval"));
    // A broken SKILL.md is never approved.
    std::fs::write(dir.join("skills/demo/SKILL.md"), "no frontmatter").unwrap();
    assert!(approve(Some(&dir), "demo", None, &mut a, 2).is_err());
    assert_eq!(a.skills["demo"].hash, hash);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An approval the ledger never names still loads, but is said so once
/// at load and in the audit; a torn last ledger line is repaired by the
/// next append; a hash with a newline cannot make a two-line note.
#[test]
fn unrecorded_approvals_are_reported_a_torn_tail_is_repaired_and_notes_stay_one_line() {
    let dir = ws("unrecorded");
    let path = dir.join("approvals.json");
    let mut a = Approvals::default();
    let pkg = approve_from(Some(&dir), "demo", None, &mut a, 1, None).unwrap();
    a.save_checkpointed(&path).unwrap();
    let (g, notes) = gate_from(&env(None), Some(&path)).unwrap();
    assert!(g.load(Some(&dir), "demo").is_ok(), "still loads");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("not in the skill ledger"), "{notes:?}");
    let rows = audit_rows_at(Some(&dir), &path).unwrap();
    assert!(
        rows[0]["status"]
            .as_str()
            .unwrap()
            .starts_with("approved, unrecorded"),
        "{rows:?}"
    );
    // A crash cut the ledger mid-line: the next record starts a new line.
    let ledger = dir.join(tole_core::skill_approval::LEDGER_FILE);
    std::fs::write(&ledger, "{\"v\":1,\"kind\":\"skill\",\"event\":\"app").unwrap();
    let line = tole_core::skill_approval::ledger_line("approve", "demo", &pkg.hash, None, 2);
    record(&path, &line).unwrap();
    let text = std::fs::read_to_string(&ledger).unwrap();
    assert_eq!(text.lines().count(), 2, "{text:?}");
    assert!(text.ends_with(&line), "{text:?}");
    assert!(gate_from(&env(None), Some(&path)).unwrap().1.is_empty());
    // A clean ledger gets no extra blank line.
    record(&path, &line).unwrap();
    assert_eq!(std::fs::read_to_string(&ledger).unwrap().lines().count(), 3);
    // The ledger's own hash is flattened in the note.
    std::fs::write(
        &ledger,
        tole_core::skill_approval::ledger_line("approve", "demo", "sha256:a\nb\tc", None, 3),
    )
    .unwrap();
    let notes = gate_from(&env(None), Some(&path)).unwrap().1;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(!notes[0].contains(['\n', '\t']), "{notes:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn sha() -> String {
    "c".repeat(40)
}

fn source() -> Source {
    Source {
        url: Some("https://example.test/s.git".into()),
        registry_id: Some("uteke/demo".into()),
        sha: Some(sha()),
    }
}

/// #600: a revoke recorded in the ledger beats an approvals file that
/// was edited back by hand; the gate then refuses the skill, and a fresh
/// approval lifts it. The skill also refuses once its file drifts.
#[test]
fn a_hand_edited_approvals_file_cannot_undo_a_ledger_revoke() {
    let dir = ws("ledger");
    let path = dir.join("approvals.json");
    let mut a = Approvals::default();
    let pkg = approve_from(Some(&dir), "demo", None, &mut a, 1, Some(source())).unwrap();
    a.save_checkpointed(&path).unwrap();
    record(
        &path,
        &tole_core::skill_approval::ledger_line("approve", "demo", &pkg.hash, None, 1),
    )
    .unwrap();
    let gate = |p: &Path| gate_from(&env(None), Some(p)).unwrap();
    let (g, notes) = gate(&path);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(g.load(Some(&dir), "demo").is_ok());
    // Revoked in the ledger, then the approvals file is put back by hand.
    record(
        &path,
        &tole_core::skill_approval::ledger_line("revoke", "demo", &pkg.hash, None, 2),
    )
    .unwrap();
    let (g, notes) = gate(&path);
    assert!(g.load(Some(&dir), "demo").is_err(), "must stay revoked");
    assert!(notes[0].contains("approval ignored"), "{notes:?}");
    let rows = audit_rows_at(Some(&dir), &path).unwrap();
    assert!(
        rows[0]["status"].as_str().unwrap().starts_with("refused"),
        "{rows:?}"
    );
    // A fresh approval is recorded and loads again; a drifted file does not.
    record(
        &path,
        &tole_core::skill_approval::ledger_line("approve", "demo", &pkg.hash, None, 3),
    )
    .unwrap();
    assert!(gate(&path).0.load(Some(&dir), "demo").is_ok());
    std::fs::write(dir.join("skills/demo/extra.md"), "drift").unwrap();
    assert!(gate(&path).0.load(Some(&dir), "demo").is_err());
    let rows = audit_rows_at(Some(&dir), &path).unwrap();
    assert!(rows[0]["status"]
        .as_str()
        .unwrap()
        .contains("changed since approval"));
    assert_eq!(rows[0]["source"]["sha"], serde_json::json!(sha()));
    // An unreadable ledger fails startup instead of meaning "no history".
    let bad = dir.join("bad");
    std::fs::create_dir_all(bad.join(tole_core::skill_approval::LEDGER_FILE)).unwrap();
    a.save(&bad.join("approvals.json")).unwrap();
    assert!(gate_from(&env(None), Some(&bad.join("approvals.json"))).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_source_is_validated_before_it_is_recorded_and_shown_safely() {
    let dir = ws("source");
    let mut a = Approvals::default();
    let mut bad = source();
    bad.sha = Some("abc".into());
    assert!(approve_from(Some(&dir), "demo", None, &mut a, 1, Some(bad)).is_err());
    assert!(a.skills.is_empty());
    approve_from(Some(&dir), "demo", None, &mut a, 1, Some(source())).unwrap();
    let line = status_line(Some(&dir), "demo", &a);
    assert!(
        line.contains(&format!("  pinned {}", sha())) && line.contains("registry uteke/demo"),
        "{line}"
    );
    // A file-borne source with control characters cannot forge output.
    a.skills.get_mut("demo").unwrap().source = Some(Source {
        url: Some("https://x\u{1b}[2J\n! forged".into()),
        ..Source::default()
    });
    let line = status_line(Some(&dir), "demo", &a);
    assert!(!line.contains('\u{1b}') && !line.contains('\n'), "{line:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An approved and then revoked skill, recorded the way the owner's
/// commands do (ledger first, then the checkpointed approvals file).
fn revoked_with_checkpoint(dir: &Path, path: &Path) {
    let mut a = Approvals::default();
    let pkg = approve_from(Some(dir), "demo", None, &mut a, 1, None).unwrap();
    for ev in ["approve", "revoke"] {
        record(
            path,
            &tole_core::skill_approval::ledger_line(ev, "demo", &pkg.hash, None, 1),
        )
        .unwrap();
    }
    // A hand-edit put the approval back after the revoke.
    a.save_checkpointed(path).unwrap();
}

/// #879: deleting or truncating the ledger no longer forgets a revoke:
/// every approval is blocked, with the remedy, and `audit` is an error;
/// a ledger that only grew is fine.
#[test]
fn a_ledger_that_lost_history_blocks_every_approval_with_the_remedy() {
    let dir = ws("cp-fault");
    let path = dir.join("approvals.json");
    revoked_with_checkpoint(&dir, &path);
    let ledger = dir.join(tole_core::skill_approval::LEDGER_FILE);
    // Intact (and grown): the revoke still wins, no fault.
    record(
        &path,
        &tole_core::skill_approval::ledger_line("approve", "other", "sha256:z", None, 3),
    )
    .unwrap();
    let l = load_verified(&path).unwrap();
    assert!(l.ledger_fault.is_none() && l.approvals.skills.is_empty());
    assert!(l.notes[0].contains("approval ignored"), "{:?}", l.notes);
    let saved = std::fs::read(&ledger).unwrap();

    for tamper in [None, Some(saved[..saved.len() / 2].to_vec())] {
        match tamper {
            None => std::fs::remove_file(&ledger).unwrap(),
            Some(b) => std::fs::write(&ledger, b).unwrap(),
        }
        let l = load_verified(&path).unwrap();
        let fault = l.ledger_fault.expect("fault");
        assert!(l.approvals.skills.is_empty(), "everything is blocked");
        assert!(
            fault.contains("tole skills recheckpoint") && fault.contains("skill-ledger.jsonl"),
            "{fault}"
        );
        assert_eq!(l.notes.len(), 1);
        assert!(l.notes[0].starts_with("ERROR: "), "{:?}", l.notes);
        let (g, notes) = gate_from(&env(None), Some(&path)).unwrap();
        assert!(g.load(Some(&dir), "demo").is_err());
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(audit_rows_at(Some(&dir), &path)
            .unwrap_err()
            .contains("recheckpoint"));
        let doctor = doctor_lines(&env(None), Some(&path), Some(&dir));
        assert!(
            doctor.len() == 1 && doctor[0].starts_with("  ! skills: ERROR:"),
            "{doctor:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #879: an approvals file from before the checkpoint keeps loading
/// (with one note when a ledger exists) and the first owner write adds
/// the checkpoint.
#[test]
fn an_old_approvals_file_loads_with_a_note_until_the_first_owner_write() {
    let dir = ws("cp-legacy");
    let path = dir.join("approvals.json");
    let mut a = Approvals::default();
    let pkg = approve_from(Some(&dir), "demo", None, &mut a, 1, None).unwrap();
    a.save(&path).unwrap();
    let line = tole_core::skill_approval::ledger_line("approve", "demo", &pkg.hash, None, 1);
    record(&path, &line).unwrap();
    let l = load_verified(&path).unwrap();
    assert!(l.ledger_fault.is_none() && l.approvals.skills.len() == 1);
    assert_eq!(l.notes.len(), 1, "{:?}", l.notes);
    assert!(l.notes[0].contains("no ledger checkpoint"), "{:?}", l.notes);
    // Without a ledger the file is not a downgrade candidate: no note.
    let bare = dir.join("bare");
    std::fs::create_dir(&bare).unwrap();
    a.save(&bare.join("approvals.json")).unwrap();
    assert!(load_verified(&bare.join("approvals.json"))
        .unwrap()
        .notes
        .iter()
        .all(|n| !n.contains("checkpoint")));
    a.save_checkpointed(&path).unwrap();
    assert!(load_verified(&path).unwrap().notes.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #879: `adopt` records only the approvals the ledger does not name,
/// as stored and noted, refreshes the checkpoint and is quiet after.
#[test]
fn adopt_records_unrecorded_approvals_and_leaves_recorded_ones_alone() {
    let dir = ws("adopt");
    let path = dir.join("approvals.json");
    let mut a = Approvals::default();
    let pkg = approve_from(Some(&dir), "demo", None, &mut a, 1, Some(source())).unwrap();
    // A second approval the ledger already records.
    a.skills.insert("rec".into(), a.skills["demo"].clone());
    a.save(&path).unwrap();
    let rec = tole_core::skill_approval::ledger_line("approve", "rec", &pkg.hash, None, 1);
    record(&path, &rec).unwrap();
    let ledger = dir.join(tole_core::skill_approval::LEDGER_FILE);
    let before = std::fs::read_to_string(&ledger).unwrap();

    // Unknown name: refused, nothing written.
    assert!(adopt(&path, &a, &["nope".into()], false, 7)
        .unwrap_err()
        .contains("no approval"));
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), before);
    // A recorded one: reported, left alone.
    let out = adopt(&path, &a, &["rec".into()], false, 7).unwrap();
    assert!(out[0].contains("already recorded"), "{out:?}");
    assert!(out.last().unwrap().contains("adopted 0"), "{out:?}");
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), before);
    // --all adopts the one the ledger does not name.
    let out = adopt(&path, &a, &[], true, 7).unwrap();
    assert!(out[0].starts_with("adopt demo  sha256:"), "{out:?}");
    assert!(out[0].contains("registry uteke/demo"), "{out:?}");
    assert!(out.last().unwrap().contains("adopted 1"), "{out:?}");
    let after = std::fs::read_to_string(&ledger).unwrap();
    let added = after.strip_prefix(&before).unwrap();
    assert!(
        added.lines().count() == 1
            && added.contains("\"skill\":\"demo\"")
            && added.contains("\"note\":\"adopted\"")
            && added.contains(&pkg.hash)
            && added.contains(&sha()),
        "{added}"
    );
    let l = load_verified(&path).unwrap();
    assert!(l.notes.is_empty(), "noise gone: {:?}", l.notes);
    assert_eq!(l.approvals.skills.len(), 2);
    tole_core::skill_approval::verify_checkpoint_at(&path).unwrap();
    // Nothing left to adopt: no new line.
    adopt(&path, &l.approvals, &[], true, 8).unwrap();
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), after);
    let _ = std::fs::remove_dir_all(&dir);
}
