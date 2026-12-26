//! Tests for the existing `GET /profiles` route (`state_views::profiles`,
//! since v0.13.0): the user-config profiles as display rows, for a chat
//! client's persona picker (`/persona list` in the gateway). Read-only,
//! re-read per call; a broken profile is a row with an `error`, never a list
//! failure; no user config is no rows.

use super::support::test_state;
use crate::serve::*;
fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tole-profiles-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn state_with_user_config(root: &std::path::Path, sessions_dir: &std::path::Path) -> State {
    let mut st = test_state(root.to_path_buf(), sessions_dir.to_path_buf());
    st.profiles.config = Some(root.join("user.toml"));
    st
}

/// #1599: a secret across the 200th character is cut after it is redacted.
#[test]
fn a_secret_across_the_cut_of_the_persona_line_does_not_leak_its_start() {
    let root = temp("cut");
    let secret = "zq7Hc2LmX9vRt4Kp";
    let line = format!("{} {secret} tail", "x".repeat(190));
    std::fs::write(root.join("coder.md"), &line).unwrap();
    std::fs::write(
        root.join("user.toml"),
        "[profiles.coder]\nsystem_prompt_file = \"coder.md\"\n",
    )
    .unwrap();
    let st = state_with_user_config(&root, &root);
    let secrets = tole_core::secrets::SecretSet::default().with("MY_TOKEN", secret);
    let rows = st.profiles.list(&secrets).map_err(|_| "list").unwrap();
    let shown = rows[0]["persona"].as_str().unwrap();
    assert_eq!(shown.chars().count(), 200, "{shown}");
    assert!(!shown.contains(&secret[..4]), "{shown}");
    assert_eq!(rows[0]["persona_chars"], line.chars().count());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn lists_the_user_config_profiles_with_their_persona_first_line() {
    let root = temp("rows");
    std::fs::write(
        root.join("user.toml"),
        r#"
[profiles.coder]
system_prompt_file = "coder.md"

[profiles.coder.models]
light = "small-model"
default = "light"

[profiles.reviewer]
system_prompt_file = "reviewer.md"
"#,
    )
    .unwrap();
    std::fs::write(root.join("coder.md"), "You write code.\nSecond line.\n").unwrap();
    std::fs::write(root.join("reviewer.md"), "You review.\n").unwrap();

    let st = state_with_user_config(&root, &root);
    let (status, v) = route(&st, "GET", "/profiles", "");
    assert_eq!(status, 200, "{v}");

    let rows = v["profiles"].as_array().expect("profiles array");
    let names: Vec<&str> = rows
        .iter()
        .map(|r| r["name"].as_str().unwrap_or("?"))
        .collect();
    assert_eq!(names, vec!["coder", "reviewer"], "sorted as in the config");

    let coder = &rows[0];
    assert_eq!(coder["persona"].as_str().unwrap(), "You write code.");
    assert!(coder["persona_chars"].as_u64().unwrap() > 0);
    assert_eq!(coder["models"]["default"].as_str().unwrap(), "light");
    let reviewer = &rows[1];
    assert_eq!(reviewer["persona"].as_str().unwrap(), "You review.");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_broken_profile_is_an_error_row_and_the_list_still_answers() {
    let root = temp("broken");
    std::fs::write(
        root.join("user.toml"),
        r#"
[profiles.good]
system_prompt_file = "good.md"

[profiles.bad]
system_prompt_file = "missing-on-purpose.md"
"#,
    )
    .unwrap();
    std::fs::write(root.join("good.md"), "Fine.\n").unwrap();

    let st = state_with_user_config(&root, &root);
    let (status, v) = route(&st, "GET", "/profiles", "");
    assert_eq!(status, 200, "{v}");

    let rows = v["profiles"].as_array().expect("profiles array");
    assert_eq!(rows.len(), 2);
    let good = rows
        .iter()
        .find(|r| r["name"].as_str() == Some("good"))
        .expect("the loadable row");
    let bad = rows
        .iter()
        .find(|r| r["name"].as_str() == Some("bad"))
        .expect("the broken row");
    assert!(good["error"].is_null(), "the loadable one has no error");
    assert!(
        bad["error"].as_str().is_some(),
        "the missing persona file is an error row: {bad}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn no_user_config_means_no_rows_but_a_200() {
    let root = temp("empty");
    let st = test_state(root.clone(), root.clone());
    let (status, v) = route(&st, "GET", "/profiles", "");
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["profiles"].as_array().unwrap().len(), 0);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The rows are re-read per call: an edit to the user config applies to the
/// next request without a restart (the same rule as profile selection).
#[test]
fn an_edit_applies_to_the_next_call() {
    let root = temp("edit");
    std::fs::write(root.join("user.toml"), "").unwrap();
    let st = state_with_user_config(&root, &root);
    let (_, v) = route(&st, "GET", "/profiles", "");
    assert_eq!(v["profiles"].as_array().unwrap().len(), 0);

    std::fs::write(
        root.join("user.toml"),
        "[profiles.late]\nsystem_prompt_file = \"late.md\"\n",
    )
    .unwrap();
    std::fs::write(root.join("late.md"), "Late.\n").unwrap();
    let (_, v) = route(&st, "GET", "/profiles", "");
    let rows = v["profiles"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"].as_str().unwrap(), "late");
    std::fs::remove_dir_all(&root).unwrap();
}
