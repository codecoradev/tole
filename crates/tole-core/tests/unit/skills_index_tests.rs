use super::*;
use crate::tool::Tool as _;
use std::sync::Mutex;

fn ws(tag: &str, skills: &[(&str, &str)]) -> crate::test_dir::TestDir {
    let dir = crate::test_dir::TestDir::new(&format!("tole-skillsel-{tag}"));
    for (name, desc) in skills {
        let d = dir.join("skills").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: \"{desc}\"\n---\nbody of {name}"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A scripted index that records the queries it was asked.
struct Scripted {
    result: Result<Vec<Candidate>, String>,
    asked: Mutex<Vec<(String, usize)>>,
}

impl Scripted {
    fn new(result: Result<Vec<(&str, f32)>, &str>) -> Self {
        Self {
            result: result
                .map(|v| {
                    v.into_iter()
                        .map(|(n, s)| Candidate {
                            name: n.into(),
                            score: s,
                        })
                        .collect()
                })
                .map_err(str::to_string),
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl SkillIndex for Scripted {
    fn label(&self) -> &'static str {
        "scripted"
    }
    fn search(&self, q: &str, _: &SkillFilter, k: usize) -> Result<Vec<Candidate>, String> {
        self.asked.lock().unwrap().push((q.to_string(), k));
        self.result.clone()
    }
    fn upsert(&self, _: &SkillEntry) -> Result<(), String> {
        Ok(())
    }
    fn retire(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn names(skills: &[Skill]) -> Vec<&str> {
    skills.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn select_is_pinned_core_plus_top_k_from_local_files() {
    let dir = ws(
        "sel",
        &[("a", "A"), ("b", "B"), ("c", "C"), ("d", "D"), ("e", "E")],
    );
    let idx = Scripted::new(Ok(vec![
        ("b", 0.9),     // pinned already: not counted twice
        ("ghost", 0.8), // no local skill: dropped
        ("c", 0.7),
        ("d", 0.6),
        ("e", 0.5),
    ]));
    let q = RecallQuery::new("fix the build", Some("coder")).unwrap();
    let sel = select(
        &idx,
        Some(&dir),
        &["a".into(), "b".into(), "missing".into()],
        Some(&q),
        &SkillFilter::default(),
        2,
        &Gate::Open,
    );
    assert_eq!(names(&sel.pinned), ["a", "b"]);
    let recalled: Vec<&str> = sel.recalled.iter().map(|(s, _)| s.name.as_str()).collect();
    assert_eq!(recalled, ["c", "d"], "top K after pinned and missing names");
    assert_eq!(sel.recalled[0].1, 0.7);
    assert!(
        sel.notes.iter().any(|n| n.contains("missing")),
        "{:?}",
        sel.notes
    );
    // The index is asked once, with the brief + role, for K + pinned.
    let asked = idx.asked.lock().unwrap().clone();
    assert_eq!(asked, [("coder: fix the build".to_string(), 4)]);
    let block = selection_block(&sel);
    assert!(
        block.contains("- a — A\n- b — B\n- c — C\n- d — D\n"),
        "{block}"
    );
    assert!(!block.contains("- e"), "{block}");
    assert!(block.contains("skill_search"), "{block}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn select_bounds_pins_and_k_and_degrades_on_index_errors() {
    let dir = ws(
        "bounds",
        &[
            ("a", "A"),
            ("b", "B"),
            ("c", "C"),
            ("d", "D"),
            ("e", "E"),
            ("f", "F"),
        ],
    );
    let pins: Vec<String> = ["a", "b", "c", "d", "e", "f"].map(String::from).to_vec();
    let idx = Scripted::new(Err("uteke down"));
    let q = RecallQuery::new("task", None).unwrap();
    let sel = select(
        &idx,
        Some(&dir),
        &pins,
        Some(&q),
        &SkillFilter::default(),
        50,
        &Gate::Open,
    );
    assert_eq!(sel.pinned.len(), MAX_PINNED);
    assert!(sel.recalled.is_empty());
    assert!(
        sel.notes.iter().any(|n| n.contains("only the first 5")),
        "{:?}",
        sel.notes
    );
    assert!(
        sel.notes.iter().any(|n| n.contains("uteke down")),
        "{:?}",
        sel.notes
    );
    // K is capped at MAX_RECALL_K when asking the index.
    assert_eq!(idx.asked.lock().unwrap()[0].1, MAX_RECALL_K + MAX_PINNED);
    // No brief, or K = 0: the index is not asked at all.
    let idx = Scripted::new(Ok(vec![("a", 0.9)]));
    let sel = select(
        &idx,
        Some(&dir),
        &[],
        None,
        &SkillFilter::default(),
        5,
        &Gate::Open,
    );
    assert!(sel.recalled.is_empty());
    let sel = select(
        &idx,
        Some(&dir),
        &[],
        Some(&q),
        &SkillFilter::default(),
        0,
        &Gate::Open,
    );
    assert!(sel.recalled.is_empty());
    assert!(idx.asked.lock().unwrap().is_empty());
    // Nothing selected: the block still points at skill_search.
    assert!(selection_block(&sel).contains("No skill was preselected"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recall_query_is_brief_and_role_only_and_never_flag_shaped() {
    assert_eq!(RecallQuery::new("  ", Some("coder")), None);
    assert_eq!(
        RecallQuery::new("do x", Some(" ")).unwrap().as_str(),
        "do x"
    );
    assert_eq!(
        RecallQuery::new("do x", Some("coder")).unwrap().as_str(),
        "coder: do x"
    );
    assert_eq!(
        RecallQuery::new("--rm all", None).unwrap().as_str(),
        "task --rm all"
    );
    let long = "x".repeat(5000);
    assert_eq!(
        RecallQuery::new(&long, None)
            .unwrap()
            .as_str()
            .chars()
            .count(),
        MAX_QUERY_CHARS
    );
    assert!(clean_query("-x").is_err());
    assert!(clean_query(" ").is_err());
}

#[test]
fn local_index_matches_words_of_name_and_description() {
    let dir = ws(
        "local",
        &[
            ("deploy", "Ship a release to staging"),
            ("lint", "Run the linters"),
            ("docs", "Write docs"),
        ],
    );
    let idx = LocalIndex::new(Some(dir.to_path_buf()));
    let got = idx
        .search("release to staging", &SkillFilter::default(), 5)
        .unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].name, "deploy");
    assert_eq!(got[0].score, 1.0);
    assert!(idx
        .search("nothing matches", &SkillFilter::default(), 5)
        .unwrap()
        .is_empty());
    assert!(idx
        .upsert(&SkillEntry::from_local(
            &load_skill(Some(&dir), "lint").unwrap(),
            b"x"
        ))
        .is_ok());
    assert!(idx.retire("lint").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn skill_search_tool_returns_local_descriptions_only() {
    let dir = ws("tool", &[("deploy", "Local description")]);
    let idx: Arc<dyn SkillIndex> =
        Arc::new(Scripted::new(Ok(vec![("deploy", 0.9), ("ghost", 0.8)])));
    let tool = SkillSearchTool::new(
        idx,
        Some(dir.to_path_buf()),
        SkillFilter::default(),
        Gate::Open,
    );
    assert_eq!(tool.risk(), crate::tool::Risk::ReadOnly);
    let out = tool.execute(json!({"query": "ship", "limit": 99})).unwrap();
    assert_eq!(out["index"], json!("scripted"));
    assert_eq!(
        out["skills"],
        json!([{"name": "deploy", "description": "Local description", "score": 0.9f32}])
    );
    assert!(tool.execute(json!({"query": "-x"})).is_err());
    assert!(tool.execute(json!({})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// #591: under an approval gate, a pinned, recalled or searched skill
/// that is not approved is named as unavailable (no description, no
/// body) and does not use up the K.
#[test]
fn the_gate_names_unapproved_skills_as_unavailable() {
    use crate::skill_approval::{read_package, Approvals};
    let dir = ws(
        "gate",
        &[("a", "A"), ("b", "INJECTED"), ("c", "C"), ("d", "D")],
    );
    let mut ok = Approvals::default();
    for n in ["a", "c", "d"] {
        ok.approve(&read_package(Some(&dir), n).unwrap(), 1);
    }
    let gate = Gate::Approved(Arc::new(ok));
    let idx = Scripted::new(Ok(vec![("b", 0.9), ("c", 0.8), ("d", 0.7)]));
    let q = RecallQuery::new("task", None).unwrap();
    let sel = select(
        &idx,
        Some(&dir),
        &["a".into(), "b".into()],
        Some(&q),
        &SkillFilter::default(),
        2,
        &gate,
    );
    assert_eq!(names(&sel.pinned), ["a"]);
    let recalled: Vec<&str> = sel.recalled.iter().map(|(s, _)| s.name.as_str()).collect();
    assert_eq!(
        recalled,
        ["c", "d"],
        "a refused skill does not use up the K"
    );
    assert_eq!(sel.unavailable, ["b"]);
    let block = selection_block(&sel);
    assert!(block.contains("cannot be loaded: b\n"), "{block}");
    assert!(!block.contains("INJECTED"), "{block}");
    // Recalled (not pinned) and refused: also named.
    let idx2 = Scripted::new(Ok(vec![("b", 0.9)]));
    let sel = select(
        &idx2,
        Some(&dir),
        &[],
        Some(&q),
        &SkillFilter::default(),
        2,
        &gate,
    );
    assert_eq!(sel.unavailable, ["b"]);
    assert!(selection_block(&sel).contains("No skill was preselected"));
    assert!(selection_block(&sel).contains("cannot be loaded: b"));
    // skill_search: the refused hit has no description.
    let idx3: Arc<dyn SkillIndex> = Arc::new(Scripted::new(Ok(vec![("b", 0.9), ("c", 0.8)])));
    let tool = SkillSearchTool::new(idx3, Some(dir.to_path_buf()), SkillFilter::default(), gate);
    let out = tool.execute(json!({"query": "x"})).unwrap();
    assert_eq!(out["skills"][0]["name"], json!("b"));
    assert_eq!(out["skills"][0]["available"], json!(false));
    assert!(out["skills"][0].get("description").is_none());
    assert_eq!(out["skills"][1]["description"], json!("C"));
    assert!(!out.to_string().contains("INJECTED"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn content_hash_is_sha256_hex() {
    assert_eq!(
        content_hash(b"abc"),
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
