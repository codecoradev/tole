//! #1490: the built-in `routine` defaults on a real terminal (the TUI, and
//! `tole run` on a pty), through the real binary: an ordinary source path is
//! written without a prompt, a guarded one (Makefile) still asks, and
//! `trust = none` (TOLE_TRUST) turns the defaults off.

use crate::mock::spawn_mock;
use crate::pty::{workdir, Pty};

#[test]
fn the_tui_writes_a_source_file_unasked_and_still_asks_for_a_guarded_one() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let mut t = Pty::spawn(&dir, &url);
    t.expect("effort:");
    t.send("srcwrite\r");
    t.expect("WROTE-OK");
    t.idle();
    assert!(dir.join("src/a.rs").exists(), "routine allows src/a.rs");
    t.send("write it\r");
    t.expect("create the file Makefile");
    assert!(!dir.join("Makefile").exists(), "a guarded path still asks");
    t.answer("n");
    t.idle();
    assert!(!dir.join("Makefile").exists());
    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}

#[test]
fn trust_none_turns_the_defaults_off_in_the_tui() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let mut t = Pty::spawn_full(&dir, &url, &[], &[("TOLE_TRUST", "none")]);
    t.expect("effort:");
    t.send("srcwrite\r");
    t.expect("create the file src/a.rs");
    assert!(!dir.join("src/a.rs").exists());
    t.answer("n");
    t.idle();
    t.send("/quit\r");
    assert_eq!(t.wait_exit(), Some(0));
}

#[test]
fn run_at_a_terminal_gets_the_defaults() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let mut t = Pty::spawn_with(&dir, &url, &["run".into(), "srcwrite".into()]);
    // a human at a terminal with no user config gets the one-line hint
    t.expect("no user config yet");
    t.expect("WROTE-OK");
    assert_eq!(t.wait_exit(), Some(0));
    assert!(dir.join("src/a.rs").exists());
}

/// #1516: a line typed before the plain prompt is shown never accepts its
/// "always" offer; an answer typed at the prompt does.
#[test]
fn a_typed_ahead_a_does_not_accept_the_always_offer_of_the_plain_prompt() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let config = dir.with_extension("home").join("tole/config.toml");
    let args = ["run".to_string(), "srcwrite".to_string()];
    let mut t = Pty::spawn_full(&dir, &url, &args, &[("TOLE_TRUST", "none")]);
    t.send("a\na\n");
    t.expect("[y/a/N]");
    // Nothing answered it: the run is still waiting.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(!dir.join("src/a.rs").exists());
    assert!(!config.exists());
    t.send("a\n");
    t.expect("WROTE-OK");
    assert_eq!(t.wait_exit(), Some(0));
    assert!(dir.join("src/a.rs").exists());
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(saved.contains("write_file@workspace"), "{saved}");
}

/// A Ctrl+D typed ahead denies, as it does at the prompt: it is not dropped,
/// so a script that ends its input is not left waiting.
#[test]
fn a_typed_ahead_end_of_file_still_denies() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let args = ["run".to_string(), "srcwrite".to_string()];
    let mut t = Pty::spawn_full(&dir, &url, &args, &[("TOLE_TRUST", "none")]);
    t.send("a\n\x04");
    assert_ne!(t.wait_exit(), Some(0));
    assert!(!dir.join("src/a.rs").exists());
    assert!(!dir.with_extension("home").join("tole/config.toml").exists());
}

/// `tole <args>` with stdin at /dev/null and output piped: not a terminal.
fn headless(dir: &std::path::Path, url: &str, args: &[&str]) -> std::process::Output {
    let mut c = crate::common::hermetic_command(
        env!("CARGO_BIN_EXE_tole"),
        &dir.with_extension("home"),
        &[],
    );
    c.args(args)
        .current_dir(dir)
        .env("TOLE_BASE_URL", url)
        .env("TOLE_MODEL", "m")
        .env("TOLE_API_KEY", "k")
        .env("TOLE_NO_UPDATE_CHECK", "1")
        .env("PATH", "/usr/bin:/bin")
        .env_remove("TOLE_TRUST")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    c.output().unwrap()
}

#[test]
fn a_run_without_a_terminal_gets_no_defaults_and_nothing_is_written() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let o = headless(&dir, &url, &["run", "srcwrite"]);
    assert!(!dir.join("src/a.rs").exists(), "routine must not apply");
    // no terminal: no first-run hint either (CI, cron, delegated children)
    assert!(
        !String::from_utf8_lossy(&o.stderr).contains("no user config yet"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        !o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("approval denied for 'write_file'"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!dir.join("src/a.rs").exists());
}

#[test]
fn trust_routine_is_how_a_headless_run_opts_in_and_a_user_allow_is_additive() {
    let (url, dir) = (spawn_mock(), workdir());
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let o = headless(&dir, &url, &["--trust", "routine", "run", "srcwrite"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(dir.join("src/a.rs").exists());
    // the guarded path still asks (EOF: denied) ...
    let o = headless(&dir, &url, &["--trust", "routine", "run", "write it"]);
    assert!(!o.status.success());
    assert!(!dir.join("Makefile").exists());
    // ... until the user's own `allow` adds it: the lists are summed
    let home = dir.with_extension("home");
    std::fs::create_dir_all(home.join("tole")).unwrap();
    std::fs::write(home.join("tole/config.toml"), "allow = [\"write_file\"]\n").unwrap();
    let o = headless(&dir, &url, &["--trust", "routine", "run", "write it"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(dir.join("Makefile").exists(), "the user allow adds to it");
    std::fs::remove_file(dir.join("src/a.rs")).unwrap();
    let o = headless(&dir, &url, &["--trust", "routine", "run", "srcwrite"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(dir.join("src/a.rs").exists(), "and routine is still there");
}
