use super::*;
use serde_json::json;

#[test]
fn a_ledger_fault_note_joins_the_not_approved_detail_only() {
    let note = "ERROR: skill ledger x does not match the checkpoint".to_string();
    let notes = [note.clone()];
    let e = with_ledger_fault(("skill_not_approved", "d".into()), &notes);
    assert_eq!(e.1, format!("d; {note}"));
    let e = with_ledger_fault(("skill_changed", "d".into()), &notes);
    assert_eq!(e.1, "d");
    let e = with_ledger_fault(("skill_not_approved", "d".into()), &[]);
    assert_eq!(e.1, "d");
}

use crate::test_dir::TestDir;
fn tmp(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-cron-setup-{tag}"))
}

/// #864: the cron reader of the user config fails closed on a path it
/// cannot inspect, with a one-line path and the ways out (a newline in
/// `CODECORA_HOME` must not forge a stderr line); a missing file is none.
#[test]
fn user_config_at_fails_closed_with_a_single_line_path() {
    let d = tmp("ucfg");
    assert_eq!(user_config_at(None), Ok(None));
    assert_eq!(user_config_at(Some(&d.join("absent.toml"))), Ok(None));
    let file = d.join("evil\nforged: line");
    std::fs::write(&file, "x").unwrap();
    let e = user_config_at(Some(&file.join("config.toml"))).unwrap_err();
    assert_eq!(e.lines().count(), 1, "{e:?}");
    assert!(
        e.contains("cannot inspect the user config")
            && e.contains("--no-config")
            && e.contains("CODECORA_HOME")
            && e.contains("evil\\nforged"),
        "{e}"
    );
}

fn skill(root: &Path, name: &str, body: &str) -> PathBuf {
    let d = root.join("skills").join(name);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("SKILL.md");
    std::fs::write(
        &f,
        format!("---\nname: {name}\ndescription: \"d\"\n---\n{body}"),
    )
    .unwrap();
    f
}

fn job(extra: serde_json::Value) -> Job {
    Job {
        id: "j".into(),
        schedule: "@daily".into(),
        timezone: None,
        catch_up: tole_core::ledger::CatchUp::Skip,
        grace_minutes: 0,
        paused: false,
        removed: false,
        at: 0,
        extra: extra.as_object().unwrap().clone(),
    }
}

#[test]
fn skill_entries_are_names_or_files_validated_on_save() {
    let ws = tmp("skills");
    skill(&ws, "lint", "run the linters");
    let other = tmp("skills-other");
    let file = skill(&other, "deploy", "ship it");
    let (saved, hashes) = pin_skills(&["lint".into(), file.display().to_string()], &ws).unwrap();
    assert_eq!(saved, ["lint".to_string(), file.display().to_string()]);
    assert_eq!(hashes.len(), 2);
    assert!(hashes.iter().all(|h| h.starts_with("sha256:")));
    assert!(pin_skills(&["absent".into()], &ws).is_err());
    assert!(pin_skills(&["/no/such/SKILL.md".into()], &ws).is_err());
    std::fs::write(ws.join("skills/lint/SKILL.md"), "no frontmatter").unwrap();
    assert!(pin_skills(&["lint".into()], &ws).is_err());
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_run_gets_its_skills_in_the_system_prompt_and_is_blocked_when_one_is_gone() {
    let ws = tmp("run");
    skill(&ws, "lint", "run the linters");
    let (_, hashes) = pin_skills(&["lint".into()], &ws).unwrap();
    let j = job(
        json!({"workdir": ws.display().to_string(), "skills": ["lint"],
                           "skill_hashes": hashes}),
    );
    let setup = resolve_with(&j, &Gate::Open).unwrap();
    assert_eq!(
        setup.system_prompt().as_deref(),
        Some("# Skill: lint\nrun the linters")
    );
    // No skills, no profile: the run is unchanged.
    let plain = job(json!({"workdir": ws.display().to_string()}));
    assert_eq!(
        resolve_with(&plain, &Gate::Open).unwrap().system_prompt(),
        None
    );
    // Skills without pins (a hand-edited record) never run.
    let unpinned = job(json!({"workdir": ws.display().to_string(), "skills": ["lint"]}));
    assert_eq!(
        resolve_with(&unpinned, &Gate::Open).unwrap_err().0,
        "skill_changed"
    );
    // Approval required: a name entry must be an approved package.
    let mut approvals = tole_core::skill_approval::Approvals::default();
    let gate = Gate::Approved(std::sync::Arc::new(approvals.clone()));
    let (code, detail) = resolve_with(&j, &gate).unwrap_err();
    assert_eq!(code, "skill_not_approved");
    let fix = format!("tole skills approve lint --hash {}", hashes[0]);
    assert!(detail.contains(&fix), "{detail}");
    approvals.approve(
        &tole_core::skill_approval::read_package(Some(&ws), "lint").unwrap(),
        1,
    );
    assert!(resolve_with(&j, &Gate::Approved(std::sync::Arc::new(approvals))).is_ok());
    // Changed after save: blocked; gone: blocked.
    skill(&ws, "lint", "something else");
    let (code, detail) = resolve_with(&j, &Gate::Open).unwrap_err();
    assert_eq!(code, "skill_changed");
    assert!(detail.contains("cron edit"), "{detail}");
    std::fs::remove_dir_all(ws.join("skills/lint")).unwrap();
    let (code, detail) = resolve_with(&j, &Gate::Open).unwrap_err();
    assert_eq!(code, "skill_missing");
    assert!(detail.contains("lint"), "{detail}");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn a_profile_sets_persona_model_and_grants_nothing() {
    let cfg = crate::config::parse(
        "[profiles.ops]\nallow = [\"write_*\"]\ngrants = [\"GH_TOKEN\"]\n\
             [profiles.ops.models]\nstandard = \"ops-model\"\n",
        Path::new("/c.toml"),
    )
    .unwrap();
    let mut p = Profile::resolve(&cfg, "ops", None, None).unwrap();
    p.system_prompt = Some("You are ops.".into());
    let setup = AgentSetup {
        profile: Some(p),
        skills: vec![tole_core::skills::parse_skill(
            "---\nname: lint\ndescription: \"d\"\n---\nbody",
            "lint",
        )
        .unwrap()],
    };
    assert_eq!(
        setup.system_prompt().as_deref(),
        Some("You are ops.\n\n# Skill: lint\nbody")
    );
    assert_eq!(setup.model(&job(json!({}))).as_deref(), Some("ops-model"));
    assert_eq!(
        setup.model(&job(json!({"model": "pin"}))).as_deref(),
        Some("pin"),
        "the job's pin beats the profile"
    );
    assert!(
        setup.granted().is_empty(),
        "a cron run is granted no secret"
    );
}
