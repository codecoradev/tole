//! The pure part of the mission warnings (#1335, #1336): the gate classification
//! and the budget watch, through their public functions. The module is compiled
//! from `src/mission/warn.rs` itself (it has no dependency), so these tests and
//! the binary run the same source.

#[path = "../src/mission/warn.rs"]
mod warn;
use warn::{gate_warning, BudgetWatch};

/// `SHOWN` of the module: the longest part of a command shown.
const SHOWN: usize = 60;

const NO_GATE: &str =
    "mission: no --verify gate; MISSION_COMPLETE alone will settle this mission as complete";

fn warns(cmd: &str) -> bool {
    gate_warning(Some(cmd)).is_some()
}

#[test]
fn no_gate_has_its_own_line() {
    assert_eq!(gate_warning(None).as_deref(), Some(NO_GATE));
}

#[test]
fn a_real_gate_is_not_warned_about() {
    for ok in [
        "cargo test",
        "cargo test && cargo clippy -- -D warnings",
        "test -f done.marker",
        "/usr/local/bin/mission-gate.sh",
        "set -e; cargo test; cargo build",
        // `true` or `exit 0` inside a command is not the whole command.
        "grep -q true config.toml",
        "echo not true",
        "cargo test && true",
        "cargo run -- --flag=true",
        "./exit 0",
        "xtrue",
        "cargo test; xtrue",
        "cargo test || untrue",
    ] {
        assert!(!warns(ok), "{ok:?} must not be flagged");
    }
}

#[test]
fn each_trivial_form_is_flagged_with_the_agreed_words() {
    for trivial in [
        "true",
        ":",
        "exit 0",
        "cargo test || true",
        "cargo test; true",
        "cargo test ;true",
        "cargo test||true",
        "make check ||   true",
        "cargo test || true;",
        "cargo test || true  ",
    ] {
        let w = gate_warning(Some(trivial)).unwrap_or_else(|| panic!("{trivial:?} not flagged"));
        assert!(w.starts_with("mission: --verify gate "), "{w}");
        assert!(w.contains("looks like it always succeeds"), "{w}");
        assert!(w.contains("MISSION_COMPLETE"), "{w}");
        assert!(!w.contains('\n'), "one line: {w:?}");
    }
}

#[test]
fn surrounding_whitespace_does_not_hide_a_trivial_gate() {
    for g in [
        "  true",
        "\ttrue\n",
        "\n\n  :  \n",
        "   exit 0   ",
        " \t cargo test || true \n",
    ] {
        assert!(warns(g), "{g:?}");
    }
}

#[test]
fn an_empty_or_blank_gate_always_succeeds_and_is_named_as_such() {
    for g in ["", "   ", "\n\t\n"] {
        let w = gate_warning(Some(g)).unwrap_or_else(|| panic!("{g:?} not flagged"));
        assert!(w.contains("(an empty command)"), "{w}");
    }
}

#[test]
fn a_multi_line_gate_is_judged_as_one_text() {
    // `true` first, real checks after: the script is not a no-op.
    assert!(!warns("true\ncargo test"));
    assert!(!warns("set -e\ncargo test\ncargo clippy"));
    // The last line ends the script with `|| true`.
    assert!(warns("set -x\ncargo test || true"));
    assert!(warns("cargo build\ncargo test; true\n"));
    // Only the first line is shown, marked as cut.
    let w = gate_warning(Some("cargo build\ncargo test || true\n")).unwrap();
    assert!(w.contains("`cargo build ...`"), "{w}");
    let w = gate_warning(Some("\n  true  \n")).unwrap();
    assert!(w.contains("`true`") && !w.contains("..."), "{w}");
}

#[test]
fn the_shown_command_is_short_and_printable() {
    let long = format!("{} || true", "x".repeat(200));
    let w = gate_warning(Some(&long)).unwrap();
    assert!(w.contains(&format!("`{} ...`", "x".repeat(SHOWN))), "{w}");
    assert!(w.len() < 200, "{w}");
    // Multi-byte characters are cut on a character boundary.
    let wide = format!("{} || true", "é".repeat(100));
    assert!(gate_warning(Some(&wide)).unwrap().contains("é ..."));
    // A terminal escape in the command is not echoed.
    let w = gate_warning(Some("\u{1b}[31mtrue")).unwrap_or_default();
    assert!(!w.contains('\u{1b}'), "{w:?}");
    let w = gate_warning(Some("true\u{1b}[2J; true")).unwrap();
    assert!(!w.contains('\u{1b}'), "{w:?}");
}

fn watch() -> BudgetWatch {
    // 160 steps, 4M tokens, 60 minutes: the defaults.
    BudgetWatch::new(160, 4_000_000, 60)
}

#[test]
fn nothing_below_eighty_percent() {
    let mut w = watch();
    assert!(w.check(0, 0, 0).is_empty());
    assert!(w.check(127, 3_199_999, 47 * 60 + 59).is_empty());
}

#[test]
fn the_line_names_the_crossed_budget_and_the_other_two() {
    let mut w = watch();
    assert_eq!(
        w.check(41, 3_320_000, 17 * 60),
        vec!["mission: token budget at 83% (3.3M of 4.0M); steps 41/160; 17 of 60 minutes used"]
    );
    let mut w = watch();
    assert_eq!(
        w.check(133, 100_000, 17 * 60),
        vec!["mission: step budget at 83% (133 of 160); tokens 100.0k of 4.0M; 17 of 60 minutes used"]
    );
    let mut w = watch();
    assert_eq!(
        w.check(10, 100_000, 50 * 60),
        vec!["mission: time budget at 83% (50 of 60 minutes); steps 10/160; tokens 100.0k of 4.0M"]
    );
}

#[test]
fn exactly_eighty_percent_crosses_and_one_below_does_not() {
    let mut w = BudgetWatch::new(10, 1_000, 60);
    assert!(w.check(7, 799, 0).is_empty());
    assert_eq!(w.check(8, 799, 0).len(), 1, "8 of 10 steps");
    let mut w = BudgetWatch::new(10, 1_000, 60);
    assert_eq!(w.check(0, 800, 0).len(), 1, "800 of 1000 tokens");
}

#[test]
fn each_resource_is_reported_once_however_many_turns_follow() {
    let mut w = watch();
    assert_eq!(w.check(130, 0, 0).len(), 1);
    for steps in 131..160 {
        assert!(w.check(steps, 0, 0).is_empty(), "step {steps}");
    }
    // A second resource is news: one more line, not a repeat of the first.
    let lines = w.check(150, 3_400_000, 0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("mission: token budget at 85%"),
        "{lines:?}"
    );
    // The third, and then silence.
    assert_eq!(w.check(150, 3_400_000, 49 * 60).len(), 1);
    assert!(w.check(159, 3_999_999, 59 * 60).is_empty());
}

#[test]
fn a_resume_already_past_the_line_says_so_once_per_resource() {
    let mut w = watch();
    let lines = w.check(150, 3_900_000, 0);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("token budget at 97%"), "{lines:?}");
    assert!(lines[1].contains("step budget at 93%"), "{lines:?}");
    assert!(w.check(151, 3_950_000, 0).is_empty());
}

#[test]
fn a_ceiling_of_zero_is_never_reported_and_never_divides_by_zero() {
    let mut w = BudgetWatch::new(0, 0, 0);
    assert!(w.check(0, 0, 0).is_empty());
    assert!(w.check(u64::MAX, u64::MAX, u64::MAX).is_empty());
}

#[test]
fn the_largest_values_do_not_overflow() {
    let mut w = BudgetWatch::new(u64::MAX, u64::MAX, u64::MAX / 60);
    let lines = w.check(u64::MAX, u64::MAX, u64::MAX);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains("token budget at 100%"), "{lines:?}");
    assert!(lines[1].contains("step budget at 100%"), "{lines:?}");
    assert!(lines[2].contains("time budget at 100%"), "{lines:?}");
    // `minutes * 60` would wrap in 64 bits: a huge ceiling is far from reached.
    let mut w = BudgetWatch::new(u64::MAX, u64::MAX, u64::MAX);
    assert!(w.check(u64::MAX / 2, u64::MAX / 2, u64::MAX / 2).is_empty());
    assert_eq!(w.check(u64::MAX, 0, 0).len(), 1);
}

#[test]
fn counts_read_in_the_unit_that_fits() {
    let tokens = |used: u64, max: u64| -> String {
        let l = BudgetWatch::new(1_000_000, max, 60)
            .check(0, used, 0)
            .remove(0);
        l.split(" (")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(tokens(8, 10), "8 of 10");
    assert_eq!(tokens(999, 1_000), "999 of 1.0k");
    assert_eq!(tokens(820, 1_000), "820 of 1.0k");
    assert_eq!(tokens(820_000, 1_000_000), "820.0k of 1.0M");
    assert_eq!(tokens(999_999, 999_999), "999.9k of 999.9k");
    assert_eq!(tokens(3_350_000, 4_000_000), "3.3M of 4.0M");
    assert!(tokens(u64::MAX, u64::MAX).ends_with('M'));
}
