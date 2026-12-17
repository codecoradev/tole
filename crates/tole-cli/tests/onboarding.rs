//! `tole config onboard` and the first-run hint (#1490): nothing is written
//! without a `y` (or `--yes`), nothing blocks, an existing file is never
//! touched, and what is written validates.

mod common;
use common::{hermetic_command, TestDir};
use std::io::Cursor;
use std::process::Stdio;
use tole_cli::onboarding::{default_config, hint, onboard};

fn run(input: &str, tty: bool, yes: bool, path: &std::path::Path) -> (bool, String) {
    let mut out = Vec::new();
    let wrote = onboard(
        path,
        tty,
        yes,
        &mut Cursor::new(input.to_string()),
        &mut out,
    )
    .unwrap();
    (wrote, String::from_utf8(out).unwrap())
}

#[cfg(feature = "shell-tools")]
#[test]
fn the_default_file_sets_no_key_and_a_later_always_can_still_edit_it() {
    let d = TestDir::new("onboard-default");
    let p = d.path().join("config.toml");
    let text = default_config();
    let cfg = tole_cli::config::parse(&text, &p).unwrap();
    // a key written here would apply to serve, mission, mcp and cron too
    assert_eq!(cfg, tole_cli::config::Config::default(), "no key is set");
    assert!(
        text.lines().all(|l| l.starts_with('#')),
        "comments only:\n{text}"
    );
    std::fs::write(&p, &text).unwrap();
    tole_cli::approval_grant::add_allow(&p, None, "todo_write").unwrap();
    let after = tole_cli::config::parse(&std::fs::read_to_string(&p).unwrap(), &p).unwrap();
    assert_eq!(after.allow, Some(vec!["todo_write".to_string()]));
}

#[test]
fn a_y_at_a_terminal_writes_the_file_once() {
    let d = TestDir::new("onboard-y");
    let p = d.path().join("tole/config.toml");
    let (wrote, out) = run("y\n", true, false, &p);
    assert!(wrote, "{out}");
    assert!(
        out.contains("delete_file always asks") && out.contains("[y/N]"),
        "{out}"
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), default_config());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // the second run finds the file and leaves it alone
    std::fs::write(&p, "model = \"mine\"\n").unwrap();
    let (wrote, out) = run("y\n", true, true, &p);
    assert!(!wrote && out.contains("exists"), "{out}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "model = \"mine\"\n");
}

#[test]
fn anything_but_a_y_writes_nothing() {
    let d = TestDir::new("onboard-n");
    let p = d.path().join("config.toml");
    for input in ["", "n\n", "\n", "yy\n", "sure\n"] {
        let (wrote, out) = run(input, true, false, &p);
        assert!(!wrote && out.contains("nothing written"), "{input:?} {out}");
        assert!(!p.exists());
    }
}

#[test]
fn without_a_terminal_it_hints_and_writes_nothing_unless_yes() {
    let d = TestDir::new("onboard-notty");
    let p = d.path().join("config.toml");
    let (wrote, out) = run("y\n", false, false, &p);
    assert!(!wrote && out.trim() == hint(), "{out}");
    assert!(!p.exists());
    let (wrote, _) = run("", false, true, &p);
    assert!(wrote && p.exists());
}

#[test]
fn a_symlink_or_an_unreadable_path_is_never_followed_or_overwritten() {
    let d = TestDir::new("onboard-link");
    let target = d.path().join("elsewhere.toml");
    let p = d.path().join("config.toml");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, &p).unwrap();
        // a dangling link is not "absent": nothing is written through it
        let r = onboard(
            &p,
            true,
            true,
            &mut Cursor::new(String::new()),
            &mut Vec::new(),
        );
        assert!(r.is_err() || !target.exists());
        assert!(!target.exists());
    }
    let _ = (target, p);
}

fn tole(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    hermetic_command(env!("CARGO_BIN_EXE_tole"), home, &[])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn the_binary_never_blocks_and_the_written_file_passes_config_check() {
    let d = TestDir::new("onboard-bin");
    let home = d.path().join("home");
    let o = tole(&home, &["config", "onboard"]);
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("no user config yet"));
    assert!(!home.join("tole/config.toml").exists());
    let o = tole(&home, &["config", "onboard", "--yes"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(home.join("tole/config.toml").exists());
    let o = tole(&home, &["config", "check"]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{out}");
    assert!(
        !out.contains("run_command:"),
        "the file must set no allow list: {out}"
    );
    assert!(out.contains("built-in allow defaults"), "{out}");
}
