//! Unit tests of how `session::assemble` wires skills in.

use super::*;

#[test]
fn apply_skills_loads_explicit_skill_files_and_registers_tool() {
    let dir = crate::test_dir::TestDir::new("tole-skills-wire");
    std::fs::create_dir_all(dir.join("skills").join("demo")).unwrap();
    std::fs::write(
        dir.join("skills").join("demo").join("SKILL.md"),
        "---\nname: demo\ndescription: \"d\"\n---\nbody",
    )
    .unwrap();
    let mut reg = ToolRegistry::new();
    let skill_file = dir.join("skills").join("demo").join("SKILL.md");
    let sections = apply_skills(
        &[skill_file],
        Some(&dir.to_string_lossy().to_string()),
        false,
        &mut reg,
        None,
    )
    .unwrap();
    assert!(sections.contains("# Skill: demo"));
    assert!(sections.contains("body"));
    assert!(reg.get("load_skill").is_some(), "load_skill registered");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_skills_no_skills_short_circuits() {
    let dir = crate::test_dir::TestDir::new("tole-skills-off");
    std::fs::create_dir_all(dir.join("skills").join("demo")).unwrap();
    std::fs::write(
        dir.join("skills").join("demo").join("SKILL.md"),
        "---\nname: demo\ndescription: \"d\"\n---\nbody",
    )
    .unwrap();
    let mut reg = ToolRegistry::new();
    let sections = apply_skills(
        &[],
        Some(&dir.to_string_lossy().to_string()),
        true,
        &mut reg,
        None,
    )
    .unwrap();
    assert!(sections.is_empty());
    assert!(
        reg.get("load_skill").is_none(),
        "--no-skills must not register"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// F4 (2026-10-05): discovery must work from the RESOLVED root —
/// `apply_skills` with no --workspace now feeds the cwd in here, the
/// same default the file-tools jail uses. Pin the resolved-root
/// path (no explicit --skill files, discovery only).
#[test]
fn apply_skills_in_discovers_from_resolved_root() {
    let dir = crate::test_dir::TestDir::new("tole-skills-cwd");
    std::fs::create_dir_all(dir.join("skills").join("demo")).unwrap();
    std::fs::write(
        dir.join("skills").join("demo").join("SKILL.md"),
        "---\nname: demo\ndescription: \"d\"\n---\nbody",
    )
    .unwrap();
    let mut reg = ToolRegistry::new();
    let sections = apply_skills_in(
        &[],
        Some(dir.to_path_buf()),
        false,
        &mut reg,
        &Default::default(),
    )
    .unwrap();
    assert!(
        sections.contains("demo"),
        "discovery index must list the skill: {sections}"
    );
    assert!(reg.get("load_skill").is_some(), "load_skill registered");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_workspace_root_none_defaults_to_cwd() {
    let root = resolve_workspace_root(None).unwrap();
    assert_eq!(root, std::env::current_dir().unwrap());
}
