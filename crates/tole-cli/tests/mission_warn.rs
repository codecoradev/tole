//! The pure part of the mission warnings (#1335, #1336): the gate classification
//! and the budget watch, through their public functions. The module is compiled
//! from `src/mission/warn.rs` itself (it has no dependency), so these tests and
//! the binary run the same source.

#[path = "../src/mission/warn.rs"]
mod warn;
use warn::{gate_warning, BudgetWatch};

const NO_GATE: &str =
    "mission: no --verify gate; MISSION_COMPLETE alone will settle this mission as complete";

fn warning(cmd: &str) -> Option<String> {
    gate_warning(Some(cmd))
}

fn warns(cmd: &str) -> bool {
    warning(cmd).is_some()
}

/// The exact line for a gate that matched `rule`.
fn line(rule: &str) -> String {
    format!(
        "mission: --verify gate looks like it always succeeds ({rule}); \
         MISSION_COMPLETE will be accepted as verified"
    )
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
        "cargo test && exit 0",
        "cargo run -- --flag=true",
        "./exit 0",
        "xtrue",
        "cargo test; xtrue",
        "cargo test || untrue",
        "cargo test || exit 10",
        "cargo test || /usr/bin/true2",
        "cargo test || :x",
    ] {
        assert!(!warns(ok), "{ok:?} must not be flagged");
    }
}

#[test]
fn each_trivial_form_is_flagged_and_names_the_rule_that_matched() {
    for (gate, rule) in [
        ("true", "it is just `true`"),
        (":", "it is just `:`"),
        ("exit 0", "it is just `exit 0`"),
        ("cargo test || true", "it ends with `|| true`"),
        ("cargo test; true", "it ends with `; true`"),
        ("cargo test ;true", "it ends with `; true`"),
        ("cargo test||true", "it ends with `|| true`"),
        ("make check ||   true", "it ends with `|| true`"),
        ("cargo test || true;", "it ends with `|| true`"),
        ("cargo test || :", "it ends with `|| :`"),
        ("cargo test || exit 0", "it ends with `|| exit 0`"),
        ("cargo test; exit 0", "it ends with `; exit 0`"),
        ("cargo test || /bin/true", "it ends with `|| /bin/true`"),
    ] {
        assert_eq!(warning(gate), Some(line(rule)), "{gate:?}");
    }
    let w = line("it is just `true`");
    assert!(w.contains("looks like it always succeeds") && !w.contains('\n'));
}

#[test]
fn surrounding_whitespace_and_crlf_do_not_hide_a_trivial_gate() {
    for g in [
        "  true",
        "\ttrue\n",
        "\n\n  :  \n",
        "   exit 0   ",
        " \t cargo test || true \n",
        "true\r\n",
        "cargo test || true\r\n",
        "cargo build\r\ncargo test || true\r\n",
    ] {
        assert!(warns(g), "{g:?}");
    }
    assert!(!warns("set -e\r\ncargo test\r\n"));
}

#[test]
fn an_empty_or_blank_gate_always_succeeds_and_is_named_as_such() {
    for g in ["", "   ", "\n\t\n", ";", " ; \n"] {
        assert_eq!(warning(g), Some(line("it is empty")), "{g:?}");
    }
}

#[test]
fn a_multi_line_gate_is_judged_as_one_text() {
    // `true` first, real checks after: the script is not a no-op.
    assert!(!warns("true\ncargo test"));
    assert!(!warns("set -e\ncargo test\ncargo clippy"));
    // The last line ends the script with `|| true`.
    assert_eq!(
        warning("set -x\ncargo test || true"),
        Some(line("it ends with `|| true`"))
    );
    assert!(warns("cargo build\ncargo test; true\n"));
}

#[test]
fn set_e_keeps_the_sequential_forms_quiet_but_not_the_or_forms() {
    // Under `set -e` a failing command stops the script before `; true`.
    for ok in [
        "set -e; cargo test; true",
        "set -eu; cargo test; exit 0",
        "set -o errexit; cargo test; true",
        "set -e\ncargo test\ntrue",
        "set -e\ncargo test; true",
        "echo hi && set -euo pipefail; cargo test; exit 0",
    ] {
        assert!(!warns(ok), "{ok:?} must not be flagged");
    }
    // `||` swallows the failure whether or not the script stops on errors.
    for bad in [
        "set -e; cargo test || true",
        "set -e; cargo test || :",
        "set -e; cargo test || exit 0",
        "set -e; cargo test || /bin/true",
    ] {
        assert!(warns(bad), "{bad:?} must be flagged");
    }
    // `set` without an `e` flag does not stop on errors.
    assert!(warns("set -x; cargo test; true"));
    assert!(warns("set -o pipefail; cargo test; true"));
}

#[test]
fn a_comment_is_not_parsed_it_is_judged_as_written() {
    // Known limits of a fixed list, pinned so a change is a decision:
    // the text ends with `|| true` although a shell reads it as a comment ...
    assert_eq!(
        warning("cargo test # never || true"),
        Some(line("it ends with `|| true`"))
    );
    // ... and a real `|| true` followed by a comment is missed.
    assert!(!warns("cargo test || true # why"));
}

#[test]
fn the_command_is_never_echoed_only_the_rule() {
    let secrets = [
        "TOKEN=abc123 ./check.sh || true",
        "API_KEY=sk-live-0123456789 cargo test; true",
        "curl -H 'Authorization: Bearer s3cr3t' https://x || :",
        "\u{1b}[31mSECRET=hunter2\u{1b}[0m make || exit 0",
        "cargo test\nPASSWORD=hunter2 ./gate.sh || true\n",
        "cargo test || true\nPASSWORD=hunter2 true",
    ];
    for g in secrets {
        let Some(w) = warning(g) else {
            // Not every sample is a flagged gate: those print nothing at all.
            continue;
        };
        for needle in [
            "abc123", "sk-live", "s3cr3t", "hunter2", "check.sh", "cargo", "curl",
        ] {
            assert!(!w.contains(needle), "{needle} echoed: {w:?}");
        }
        assert!(!w.contains('\u{1b}') && !w.contains('\n'), "{w:?}");
    }
    // The samples that are flagged name only the rule.
    assert_eq!(
        warning("TOKEN=abc123 ./check.sh || true"),
        Some(line("it ends with `|| true`"))
    );
    assert_eq!(
        warning("\u{1b}[31mSECRET=hunter2\u{1b}[0m make || exit 0"),
        Some(line("it ends with `|| exit 0`"))
    );
    assert_eq!(
        warning("curl -H 'Authorization: Bearer s3cr3t' https://x || :"),
        Some(line("it ends with `|| :`"))
    );
    // A flagged gate that is mostly control characters and secrets.
    let w = warning("\u{1b}]0;SECRET\u{7}TOKEN=abc123 \u{1b}[2J; true").unwrap();
    assert_eq!(w, line("it ends with `; true`"));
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
