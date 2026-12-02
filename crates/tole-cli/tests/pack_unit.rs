//! #1394: the one edit `tole pack apply` makes to the user config, on files in
//! a scratch directory (no environment, no user config): the table is
//! appended by text, and everything that does not load as `tole` loads it is
//! refused without writing.
#![cfg(feature = "shell-tools")]

mod common;
use common::TestDir;
use tole_cli::pack::{add_profile, prepared};

fn config(text: &str) -> (TestDir, std::path::PathBuf) {
    let d = TestDir::new("tole-pack-unit");
    let p = d.join("config.toml");
    std::fs::write(&p, text).unwrap();
    (d, p)
}

const OLD: &str = "# mine\nmodel = \"m\" # keep this\n";

#[test]
fn the_table_is_appended_and_nothing_else_changes() {
    let (_d, p) = config(OLD);
    add_profile(&p, "demo", "demo", "/h/profiles/demo.md", Some("room-1")).unwrap();
    let new = std::fs::read_to_string(&p).unwrap();
    assert_eq!(
        new,
        format!(
            "{OLD}\n# written by `tole pack apply` (pack demo): persona and memory room only; no \
             allow, grants or models\n[profiles.demo]\nsystem_prompt_file = \
             \"/h/profiles/demo.md\"\nmemory_room = \"room-1\"\n"
        )
    );
    let again = add_profile(&p, "demo", "demo", "/h/profiles/demo.md", None).unwrap_err();
    assert!(again.to_string().contains("already in"), "{again}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), new);
}

#[test]
fn a_missing_config_is_created_with_the_table_alone() {
    let d = TestDir::new("tole-pack-unit");
    let p = d.join("nested/config.toml");
    add_profile(&p, "demo", "demo", "/h/p.md", None).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.starts_with("# written by"), "{text}");
    assert!(
        text.ends_with("[profiles.demo]\nsystem_prompt_file = \"/h/p.md\"\n"),
        "{text}"
    );
}

#[test]
fn a_file_without_a_final_newline_gets_one_before_the_table() {
    let (_d, p) = config("model = \"m\"");
    let new = prepared(&p, "demo", "demo", "/h/p.md", None).unwrap();
    assert!(new.starts_with("model = \"m\"\n\n# written by"), "{new}");
}

#[test]
fn what_tole_would_not_load_is_refused_and_nothing_is_written() {
    // A secret-like key (here the profile name) is refused by the config guard.
    let (_d, p) = config(OLD);
    let e = add_profile(&p, "x", "my-token", "/h/p.md", None).unwrap_err();
    assert!(e.to_string().contains("forbidden key"), "{e}");
    // A memory room the profile checks refuse.
    let e = add_profile(&p, "x", "demo", "/h/p.md", Some("-bad")).unwrap_err();
    assert!(e.to_string().contains("memory_room"), "{e}");
    // A config that does not parse is not edited.
    let (_d2, broken) = config("this is = not toml [");
    assert!(add_profile(&broken, "x", "demo", "/h/p.md", None).is_err());
    assert_eq!(
        std::fs::read_to_string(&broken).unwrap(),
        "this is = not toml ["
    );
    // `profiles` written another way: the appended table would clash.
    let inline = "profiles = { a = { system_prompt_file = \"x\" } }\n";
    let (_d3, p3) = config(inline);
    assert!(add_profile(&p3, "x", "demo", "/h/p.md", None).is_err());
    assert_eq!(std::fs::read_to_string(&p3).unwrap(), inline);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), OLD);
}

#[test]
fn a_result_over_64_kib_is_refused_and_so_is_an_already_oversize_config() {
    let pad = format!("# {}\n", "x".repeat(64 * 1024 - 100));
    let (_d, p) = config(&pad);
    let e = add_profile(&p, "demo", "demo", "/h/p.md", None).unwrap_err();
    assert!(e.to_string().contains("over the 64 KiB limit"), "{e}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), pad);
    let (_d2, big) = config(&format!("# {}\n", "x".repeat(64 * 1024 + 10)));
    let e = prepared(&big, "demo", "demo", "/h/p.md", None).unwrap_err();
    assert!(e.to_string().contains("already over"), "{e}");
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_is_not_followed() {
    let (d, p) = config(OLD);
    let link = d.join("link.toml");
    std::os::unix::fs::symlink(&p, &link).unwrap();
    let e = add_profile(&link, "demo", "demo", "/h/p.md", None).unwrap_err();
    assert!(e.to_string().contains("the user config"), "{e}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), OLD);
}

#[test]
fn a_failed_write_is_an_error_that_leaves_no_file_and_no_temp_file() {
    use std::io::Write;
    use tole_cli::pack::{create_new, create_new_with};
    let d = TestDir::new("tole-pack-unit");
    let p = d.join("sub/SKILL.md");
    // The writer gets part of the bytes in and then fails, like a full disk.
    let full = |f: &mut std::fs::File, _: &str| {
        f.write_all(b"partial")?;
        Err(std::io::Error::other("disk full"))
    };
    let e = create_new_with(&p, "text", &full).unwrap_err();
    assert!(format!("{e:#}").contains("disk full"), "{e:#}");
    assert!(!p.exists(), "a partial file was left at the final name");
    let left: Vec<_> = std::fs::read_dir(d.join("sub"))
        .unwrap()
        .flatten()
        .collect();
    assert!(left.is_empty(), "a temporary file was left: {left:?}");
    // Only a name that exists is `Ok(false)`, and it is left as it was.
    assert!(create_new(&p, "first").unwrap());
    assert!(!create_new(&p, "second").unwrap());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "first");
}
