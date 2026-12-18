use super::*;
use tole_core::skill_index::{Candidate, SkillEntry};

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
}

#[test]
fn settings_default_to_local_and_reject_bad_values() {
    assert_eq!(
        RecallSettings::from_env(&env(&[])).unwrap(),
        RecallSettings::default()
    );
    let s = RecallSettings::from_env(&env(&[
        (INDEX_ENV, " uteke "),
        (PINNED_ENV, "a, b,,c"),
        (K_ENV, "3"),
        (FLOOR_ENV, "0.5"),
    ]))
    .unwrap();
    assert_eq!(s.mode, IndexMode::Uteke);
    assert_eq!(s.pinned, ["a", "b", "c"]);
    assert_eq!((s.k, s.floor), (3, 0.5));
    // Blank = unset.
    assert_eq!(
        RecallSettings::from_env(&env(&[(INDEX_ENV, " "), (K_ENV, "")])).unwrap(),
        RecallSettings::default()
    );
    for bad in [
        &[(INDEX_ENV, "cloud")][..],
        &[(K_ENV, "11")],
        &[(K_ENV, "-1")],
        &[(FLOOR_ENV, "1.5")],
        &[(FLOOR_ENV, "x")],
    ] {
        assert!(RecallSettings::from_env(&env(bad)).is_err(), "{bad:?}");
    }
}

struct Fixed(Vec<&'static str>);
impl SkillIndex for Fixed {
    fn label(&self) -> &'static str {
        "fixed"
    }
    fn search(&self, _: &str, _: &SkillFilter, k: usize) -> Result<Vec<Candidate>, String> {
        Ok(self
            .0
            .iter()
            .take(k)
            .map(|n| Candidate {
                name: n.to_string(),
                score: 0.9,
            })
            .collect())
    }
    fn upsert(&self, _: &SkillEntry) -> Result<(), String> {
        Ok(())
    }
    fn retire(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

use crate::test_dir::TestDir;
fn ws(tag: &str) -> TestDir {
    let dir = TestDir::new(&format!("tole-skrecall-{tag}"));
    for n in ["alpha", "beta", "gamma"] {
        let d = dir.join("skills").join(n);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("SKILL.md"),
            format!("---\nname: {n}\ndescription: \"{n} d\"\n---\nb"),
        )
        .unwrap();
    }
    dir
}

#[test]
fn local_mode_lists_everything_like_before() {
    let dir = ws("local");
    let mut reg = ToolRegistry::new();
    let recall = SkillRecall {
        index: Some(Arc::new(Fixed(vec!["beta"]))),
        ..SkillRecall::default()
    };
    let (block, notes) = skills_section(&recall, Some(&dir), &mut reg).unwrap();
    assert_eq!(block, tole_core::skills::index_block(Some(&dir)));
    assert!(notes.is_empty());
    assert!(reg.get("load_skill").is_some());
    assert!(reg.get("skill_search").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn uteke_mode_shows_pinned_plus_recalled_and_registers_skill_search() {
    let dir = ws("uteke");
    let mut reg = ToolRegistry::new();
    let recall = SkillRecall {
        settings: RecallSettings {
            mode: IndexMode::Uteke,
            pinned: vec!["alpha".into()],
            k: 1,
            ..RecallSettings::default()
        },
        brief: Some("ship the release".into()),
        index_note: None,
        profile: None,
        index: Some(Arc::new(Fixed(vec!["beta", "gamma"]))),
        secrets: SecretSet::default(),
        gate: Gate::Open,
        usage: None,
    };
    let (block, _) = skills_section(&recall, Some(&dir), &mut reg).unwrap();
    assert!(
        block.contains("- alpha — alpha d\n- beta — beta d\n"),
        "{block}"
    );
    assert!(!block.contains("gamma"), "K = 1: {block}");
    assert!(reg.get("skill_search").is_some());
    assert!(reg.get("load_skill").is_some());
    // An interactive session (no brief) gets the pinned core only.
    let mut reg = ToolRegistry::new();
    let no_brief = SkillRecall {
        brief: None,
        ..recall
    };
    let (block, _) = skills_section(&no_brief, Some(&dir), &mut reg).unwrap();
    assert!(
        block.contains("- alpha") && !block.contains("beta"),
        "{block}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Records every upsert; refuses one name.
struct Recording(std::sync::Mutex<Vec<SkillEntry>>);
impl SkillIndex for Recording {
    fn label(&self) -> &'static str {
        "rec"
    }
    fn search(&self, _: &str, _: &SkillFilter, _: usize) -> Result<Vec<Candidate>, String> {
        Ok(vec![])
    }
    fn upsert(&self, e: &SkillEntry) -> Result<(), String> {
        if e.name == "gamma" {
            return Err("refused".into());
        }
        self.0.lock().unwrap().push(e.clone());
        Ok(())
    }
    fn retire(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn index_all_upserts_each_discovered_skill_with_its_file_hash() {
    let dir = ws("indexall");
    let rec = Recording(Default::default());
    let (done, failed) = index_all(&rec, Some(&dir));
    assert_eq!(done, 2);
    assert_eq!(failed, ["gamma: refused"]);
    let got = rec.0.lock().unwrap().clone();
    assert_eq!(
        got.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["alpha", "beta"]
    );
    let raw = std::fs::read(dir.join("skills/alpha/SKILL.md")).unwrap();
    assert_eq!(
        got[0].content_hash,
        tole_core::skill_index::content_hash(&raw)
    );
    assert_eq!(got[0].description, "alpha d");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Records the query and filter of every search.
#[derive(Default)]
struct Queries(std::sync::Mutex<Vec<(String, Option<String>)>>);
impl SkillIndex for Queries {
    fn label(&self) -> &'static str {
        "queries"
    }
    fn search(&self, q: &str, f: &SkillFilter, _: usize) -> Result<Vec<Candidate>, String> {
        self.0
            .lock()
            .unwrap()
            .push((q.to_string(), f.profile.clone()));
        Ok(vec![])
    }
    fn upsert(&self, _: &SkillEntry) -> Result<(), String> {
        Ok(())
    }
    fn retire(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Review note on #616: an upserted entry leaves the process too; its
/// description is redacted, its content hash stays the real file's.
#[test]
fn upserted_descriptions_are_redacted_and_keep_their_hash() {
    let secret = "ghp_0123456789abcdefSECRET";
    let rec = Arc::new(Recording(Default::default()));
    let idx = RedactingIndex::new(rec.clone(), SecretSet::default().with("GH_TOKEN", secret));
    let entry = SkillEntry {
        name: "deploy".into(),
        description: format!("push with {secret}"),
        profiles: vec![],
        status: tole_core::skill_index::SkillStatus::Approved,
        content_hash: "sha256:real".into(),
    };
    idx.upsert(&entry).unwrap();
    let got = rec.0.lock().unwrap()[0].clone();
    assert!(!got.description.contains(secret), "{got:?}");
    assert!(got.description.contains("«GH_TOKEN»"), "{got:?}");
    assert_eq!(got.content_hash, "sha256:real");
    assert_eq!(got.name, "deploy");
}

/// A query may leave the process (uteke against a cloud store): the
/// brief and a model-written `skill_search` query reach the index with
/// every known secret redacted, scoped to the active profile.
#[test]
fn queries_reach_the_index_redacted_and_profile_scoped() {
    let dir = ws("redact");
    let secret = "sk-live-0123456789abcdef";
    let seen = Arc::new(Queries::default());
    let recall = SkillRecall {
        settings: RecallSettings {
            mode: IndexMode::Uteke,
            ..RecallSettings::default()
        },
        brief: Some(format!("deploy with key {secret} today")),
        index_note: None,
        profile: Some("coder".into()),
        index: Some(seen.clone()),
        secrets: SecretSet::default().with("DEPLOY_TOKEN", secret),
        gate: Gate::Open,
        usage: None,
    };
    let mut reg = ToolRegistry::new();
    skills_section(&recall, Some(&dir), &mut reg).unwrap();
    reg.get("skill_search")
        .unwrap()
        .execute(serde_json::json!({ "query": format!("auth {secret}") }))
        .unwrap();
    let got = seen.0.lock().unwrap().clone();
    assert_eq!(got.len(), 2, "{got:?}");
    for (q, profile) in &got {
        assert!(!q.contains(secret), "{q}");
        assert!(q.contains("«DEPLOY_TOKEN»"), "{q}");
        assert_eq!(profile.as_deref(), Some("coder"));
    }
    assert!(got[0].0.starts_with("deploy with key"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #591: the approval gate covers both modes. Local: the full listing
/// names unapproved skills only. Uteke: pinned, recalled and searched
/// skills that are not approved are named as unavailable, and
/// load_skill refuses them.
#[test]
fn the_approval_gate_covers_local_and_uteke_sessions() {
    use tole_core::skill_approval::{read_package, Approvals};
    let dir = ws("gate");
    let mut ok = Approvals::default();
    ok.approve(&read_package(Some(&dir), "alpha").unwrap(), 1);
    let gate = Gate::Approved(Arc::new(ok));
    // Local mode.
    let mut reg = ToolRegistry::new();
    let local = SkillRecall {
        gate: gate.clone(),
        ..SkillRecall::default()
    };
    let (block, _) = skills_section(&local, Some(&dir), &mut reg).unwrap();
    assert!(block.contains("- alpha — alpha d\n"), "{block}");
    assert!(block.contains("- beta (unavailable"), "{block}");
    assert!(!block.contains("beta d"), "{block}");
    let load = reg.get("load_skill").unwrap();
    assert!(load.execute(serde_json::json!({"name": "beta"})).is_err());
    // Uteke mode: beta is pinned and recalled, gamma recalled.
    let mut reg = ToolRegistry::new();
    let uteke = SkillRecall {
        settings: RecallSettings {
            mode: IndexMode::Uteke,
            pinned: vec!["beta".into()],
            ..RecallSettings::default()
        },
        brief: Some("task".into()),
        index: Some(Arc::new(Fixed(vec!["gamma", "alpha"]))),
        gate,
        ..SkillRecall::default()
    };
    let (block, notes) = skills_section(&uteke, Some(&dir), &mut reg).unwrap();
    assert!(block.contains("- alpha — alpha d\n"), "{block}");
    assert!(block.contains("cannot be loaded: beta, gamma"), "{block}");
    assert!(
        !block.contains("beta d") && !block.contains("gamma d"),
        "{block}"
    );
    assert!(
        notes.iter().any(|n| n.contains("not approved")),
        "{notes:?}"
    );
    let out = reg
        .get("skill_search")
        .unwrap()
        .execute(serde_json::json!({"query": "x"}))
        .unwrap();
    assert_eq!(
        out["skills"][0]["available"],
        serde_json::json!(false),
        "{out}"
    );
    assert!(!out.to_string().contains("gamma d"), "{out}");
    assert!(reg
        .get("load_skill")
        .unwrap()
        .execute(serde_json::json!({"name": "gamma"}))
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An oversized SKILL.md is left out of the session listing with a
/// startup note, and `tole skills index` never reads or indexes it.
#[test]
fn an_oversized_skill_is_noted_and_never_indexed() {
    let dir = ws("cap");
    std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("skills/beta/SKILL.md"))
        .unwrap()
        .set_len(tole_core::skills::MAX_SKILL_FILE_BYTES + 1)
        .unwrap();
    let mut reg = ToolRegistry::new();
    let (block, notes) = skills_section(&SkillRecall::default(), Some(&dir), &mut reg).unwrap();
    assert!(!block.contains("beta"), "{block}");
    assert!(
        notes.iter().any(|n| n.contains("\"beta\" skipped")),
        "{notes:?}"
    );
    let rec = Recording(Default::default());
    let (done, _) = index_all(&rec, Some(&dir));
    let got: Vec<String> = rec
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.name.clone())
        .collect();
    assert_eq!(
        got,
        ["alpha"],
        "gamma is refused by Recording, beta is skipped"
    );
    assert_eq!(done, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn uteke_mode_without_the_binary_falls_back_with_a_note() {
    let dir = ws("nobin");
    let mut reg = ToolRegistry::new();
    let recall = SkillRecall {
        settings: RecallSettings {
            mode: IndexMode::Uteke,
            ..RecallSettings::default()
        },
        ..SkillRecall::default()
    };
    let (block, notes) = skills_section(&recall, Some(&dir), &mut reg).unwrap();
    assert_eq!(block, tole_core::skills::index_block(Some(&dir)));
    assert!(notes[0].contains("not available"), "{notes:?}");
    assert!(reg.get("skill_search").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
