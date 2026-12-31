use super::*;

const OK: &str = "---\nname: demo\ndescription: \"d\"\n---\nbody";

fn skill_at(dir: &crate::test_dir::TestDir, content: &str) -> PathBuf {
    let d = dir.join("demo");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("SKILL.md");
    std::fs::write(&f, content).unwrap();
    f
}

#[test]
fn a_valid_explicit_skill_passes_startup() {
    let dir = crate::test_dir::TestDir::new("tole-sf-ok");
    let f = skill_at(&dir, OK);
    assert!(ServerSkills::new(vec![f], false).is_ok());
}

#[test]
fn bad_explicit_skills_fail_startup_with_file_and_reason() {
    let dir = crate::test_dir::TestDir::new("tole-sf-bad");
    // Over the file cap.
    let big = skill_at(
        &dir,
        &format!(
            "{OK}{}",
            "x".repeat(tole_core::skills::MAX_SKILL_FILE_BYTES as usize)
        ),
    );
    let e = ServerSkills::new(vec![big.clone()], false).unwrap_err();
    assert!(
        e.contains("--skill") && e.contains(&big.display().to_string()),
        "{e}"
    );
    assert!(e.contains("is over"), "{e}");
    // Body over the character cap, file under the file cap.
    let long = skill_at(
        &dir,
        &format!("{OK}{}", "x".repeat(tole_core::skills::MAX_SKILL_CHARS)),
    );
    let e = ServerSkills::new(vec![long], false).unwrap_err();
    assert!(e.contains("cap"), "{e}");
    // A directory.
    let e = ServerSkills::new(vec![dir.join("demo")], false).unwrap_err();
    assert!(e.contains("--skill"), "{e}");
    // Missing.
    let e = ServerSkills::new(vec![dir.join("nope").join("SKILL.md")], false).unwrap_err();
    assert!(e.contains("nope"), "{e}");
    // Not a valid skill.
    let junk = skill_at(&dir, "no frontmatter");
    assert!(ServerSkills::new(vec![junk], false).is_err());
}

#[cfg(unix)]
#[test]
#[allow(unsafe_code)] // SAFETY: test-only libc call on a path or descriptor the test owns.
fn a_fifo_fails_startup_without_hanging() {
    let dir = crate::test_dir::TestDir::new("tole-sf-fifo");
    let d = dir.join("demo");
    std::fs::create_dir_all(&d).unwrap();
    let fifo = d.join("SKILL.md");
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let e = ServerSkills::new(vec![fifo], false).unwrap_err();
    assert!(e.contains("not a regular file"), "{e}");
}

#[test]
fn no_skills_does_not_read_the_files() {
    let dir = crate::test_dir::TestDir::new("tole-sf-off");
    assert!(ServerSkills::new(vec![dir.join("missing")], true).is_ok());
}

/// A file swapped for a bad one after startup is refused at session
/// creation too.
#[test]
fn a_file_gone_bad_after_startup_fails_session_creation() {
    let dir = crate::test_dir::TestDir::new("tole-sf-swap");
    let f = skill_at(&dir, OK);
    let cfg = ServerSkills::new(vec![f.clone()], false).unwrap();
    std::fs::remove_file(&f).unwrap();
    let mut reg = ToolRegistry::new();
    assert!(server_session_skills(&cfg, &dir, &mut reg).is_err());
}
