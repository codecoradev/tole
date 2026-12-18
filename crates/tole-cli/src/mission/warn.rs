//! The two warnings a mission prints at its start and as it runs (#1335,
//! #1336). Pure classification and formatting only: `run_mission_outcome`
//! (the one runner `tole mission` and `POST /missions` share) decides when
//! to call them and prints the lines, so no face has a second copy.
//!
//! Both are warnings, never a refusal and never a change of settlement: a
//! mission without a gate is a legitimate throwaway run, and a heuristic that
//! rejected commands would fail valid ones.

/// The share of a ceiling (in percent) from which a resource is reported.
const NEAR_PERCENT: u128 = 80;

/// The line for a mission that has no `--verify` gate, or whose gate looks
/// like it always succeeds; `None` for any other gate. Printed once per
/// start, a resume included. The line names which rule matched and never the
/// command: the command is the owner's text and may hold a credential
/// (`TOKEN=... ./check.sh || true`), and on `tole serve` stderr is a log.
pub fn gate_warning(verify: Option<&str>) -> Option<String> {
    match verify {
        None => Some(
            "mission: no --verify gate; MISSION_COMPLETE alone will settle this mission \
             as complete"
                .to_string(),
        ),
        Some(cmd) => always_succeeds(cmd).map(|rule| {
            format!(
                "mission: --verify gate looks like it always succeeds ({rule}); \
                 MISSION_COMPLETE will be accepted as verified"
            )
        }),
    }
}

/// Endings that make a command exit 0 whatever came before: `(text after the
/// separator, the separator, the rule's name, only when no `set -e` is seen)`.
/// After `;` the earlier command's failure can still abort a `set -e` script,
/// so the `;` forms are skipped there; `||` swallows the failure either way.
const ENDINGS: [(&str, &str, &str, bool); 6] = [
    ("true", "||", "it ends with `|| true`", false),
    ("true", ";", "it ends with `; true`", true),
    (":", "||", "it ends with `|| :`", false),
    ("exit 0", ";", "it ends with `; exit 0`", true),
    ("exit 0", "||", "it ends with `|| exit 0`", false),
    ("/bin/true", "||", "it ends with `|| /bin/true`", false),
];

/// Which rule says this gate obviously exits 0 whatever it checked, if any. A
/// fixed small list, not a shell parser: after trimming (and a trailing `;`)
/// the whole command is empty, `true`, `:` or `exit 0`, or it ends with one of
/// [`ENDINGS`]. A multi-line command is judged as one text, so `true` on its
/// first line followed by real checks is not flagged. Known gaps, by design:
/// a comment is not parsed (`cargo test # never || true` is judged as
/// written), `set -e` is only looked for in the `;` forms, and a wrapper
/// script that swallows the status is invisible.
fn always_succeeds(cmd: &str) -> Option<&'static str> {
    let c = cmd
        .trim()
        .trim_end_matches(|ch: char| ch == ';' || ch.is_whitespace());
    match c {
        "" => return Some("it is empty"),
        "true" => return Some("it is just `true`"),
        ":" => return Some("it is just `:`"),
        "exit 0" => return Some("it is just `exit 0`"),
        _ => {}
    }
    ENDINGS
        .iter()
        .find_map(|&(tail, sep, rule, skip_on_errexit)| {
            let rest = c.strip_suffix(tail)?.trim_end();
            (rest.ends_with(sep) && !(skip_on_errexit && sets_errexit(rest))).then_some(rule)
        })
}

/// Whether a segment of the command is `set` with an `e` flag (`set -e`,
/// `set -eu`, `set -o errexit`): the script stops at the first failure.
fn sets_errexit(text: &str) -> bool {
    text.split([';', '\n', '&', '|']).any(|seg| {
        let mut words = seg.split_whitespace();
        words.next() == Some("set")
            && words.any(|w| {
                (w.starts_with('-') && !w.starts_with("--") && w.contains('e')) || w == "errexit"
            })
    })
}

/// Remembers which resources already passed [`NEAR_PERCENT`] in this start,
/// so each is reported once however many turns follow. A resume starts a new
/// watch: a session already past the line says so once, before its first turn.
pub struct BudgetWatch {
    max_steps: u64,
    max_tokens: u64,
    max_minutes: u64,
    crossed: [bool; 3],
}

impl BudgetWatch {
    pub fn new(max_steps: u64, max_tokens: u64, max_minutes: u64) -> Self {
        Self {
            max_steps,
            max_tokens,
            max_minutes,
            crossed: [false; 3],
        }
    }

    /// The lines to print before a turn: one per resource that passed the line
    /// since the last call (tokens, steps, minutes in that order), none when
    /// nothing is new. A ceiling of 0 is never reported (there is no share of
    /// it; the loop settles it as exhausted first).
    pub fn check(&mut self, steps: u64, tokens: u64, elapsed_secs: u64) -> Vec<String> {
        // Tokens, steps, minutes (as seconds): (used, ceiling).
        let readings: [(u128, u128); 3] = [
            (tokens.into(), self.max_tokens.into()),
            (steps.into(), self.max_steps.into()),
            (elapsed_secs.into(), u128::from(self.max_minutes) * 60),
        ];
        let tokens_s = format!("{} of {}", human(tokens), human(self.max_tokens));
        let steps_s = format!("{steps}/{}", self.max_steps);
        let min_s = format!("{} of {} minutes", elapsed_secs / 60, self.max_minutes);
        let mut lines = Vec::new();
        for (i, (used, max)) in readings.into_iter().enumerate() {
            if self.crossed[i] || max == 0 || used * 100 < max * NEAR_PERCENT {
                continue;
            }
            self.crossed[i] = true;
            let pct = used * 100 / max;
            lines.push(match i {
                0 => format!(
                    "mission: token budget at {pct}% ({tokens_s}); steps {steps_s}; {min_s} used"
                ),
                1 => format!(
                    "mission: step budget at {pct}% ({steps} of {}); tokens {tokens_s}; \
                     {min_s} used",
                    self.max_steps
                ),
                _ => format!(
                    "mission: time budget at {pct}% ({min_s}); steps {steps_s}; tokens {tokens_s}"
                ),
            });
        }
        lines
    }
}

/// A count as `3.3M` / `820.0k` / `42`, one decimal, rounded down.
pub(super) fn human(n: u64) -> String {
    let n = u128::from(n);
    for (unit, suffix) in [(1_000_000u128, "M"), (1_000, "k")] {
        if n >= unit {
            let tenths = n * 10 / unit;
            return format!("{}.{}{suffix}", tenths / 10, tenths % 10);
        }
    }
    n.to_string()
}
