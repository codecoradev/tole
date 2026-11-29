//! The two warnings a mission prints at its start and as it runs (#1335,
//! #1336). Pure classification and formatting only: `run_mission_outcome`
//! (the one runner `tole mission` and `POST /missions` share) decides when
//! to call them and prints the lines, so no face has a second copy.
//!
//! Both are warnings, never a refusal and never a change of settlement: a
//! mission without a gate is a legitimate throwaway run, and a heuristic that
//! rejected commands would fail valid ones.

/// The longest part of a gate command shown in the warning, in characters.
const SHOWN_GATE_CHARS: usize = 60;

/// The share of a ceiling (in percent) from which a resource is reported.
const NEAR_PERCENT: u128 = 80;

/// The line for a mission that has no `--verify` gate, or whose gate looks
/// like it always succeeds; `None` for any other gate. Printed once per
/// start, a resume included.
pub fn gate_warning(verify: Option<&str>) -> Option<String> {
    match verify {
        None => Some(
            "mission: no --verify gate; MISSION_COMPLETE alone will settle this mission \
             as complete"
                .to_string(),
        ),
        Some(cmd) if always_succeeds(cmd) => Some(format!(
            "mission: --verify gate {} looks like it always succeeds; MISSION_COMPLETE will \
             be accepted as verified",
            shown(cmd)
        )),
        Some(_) => None,
    }
}

/// A gate that obviously exits 0 whatever it checked. A fixed small list, not
/// a shell parser: after trimming (and a trailing `;`) the whole command is
/// empty, `true`, `:` or `exit 0`, or it ends with `|| true` / `; true`. A
/// multi-line command is judged as one text, so `true` on its first line
/// followed by real checks is not flagged. Anything cleverer passes silently.
fn always_succeeds(cmd: &str) -> bool {
    let c = cmd
        .trim()
        .trim_end_matches(|ch: char| ch == ';' || ch.is_whitespace());
    if matches!(c, "" | "true" | ":" | "exit 0") {
        return true;
    }
    c.strip_suffix("true")
        .map(str::trim_end)
        .is_some_and(|rest| rest.ends_with("||") || rest.ends_with(';'))
}

/// The command as one short, printable piece: the first non-empty line, with
/// control characters replaced and cut at [`SHOWN_GATE_CHARS`]; a marker
/// when there is none.
fn shown(cmd: &str) -> String {
    let first = cmd.lines().map(str::trim).find(|l| !l.is_empty());
    let Some(first) = first else {
        return "(an empty command)".to_string();
    };
    let more = cmd.lines().filter(|l| !l.trim().is_empty()).count() > 1;
    let mut s: String = first
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(SHOWN_GATE_CHARS + 1)
        .collect();
    let cut = s.chars().count() > SHOWN_GATE_CHARS;
    if cut {
        s = s.chars().take(SHOWN_GATE_CHARS).collect();
    }
    format!("`{s}{}`", if cut || more { " ..." } else { "" })
}

/// Which budget a reading is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Resource {
    Tokens,
    Steps,
    Minutes,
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
        let minutes_used = elapsed_secs / 60;
        let readings = [
            (
                Resource::Tokens,
                u128::from(tokens),
                u128::from(self.max_tokens),
            ),
            (
                Resource::Steps,
                u128::from(steps),
                u128::from(self.max_steps),
            ),
            (
                Resource::Minutes,
                u128::from(elapsed_secs),
                u128::from(self.max_minutes) * 60,
            ),
        ];
        let mut lines = Vec::new();
        for (i, (res, used, max)) in readings.into_iter().enumerate() {
            if self.crossed[i] || max == 0 || used * 100 < max * NEAR_PERCENT {
                continue;
            }
            self.crossed[i] = true;
            let pct = used * 100 / max;
            let tokens_s = format!("{} of {}", human(tokens), human(self.max_tokens));
            let steps_s = format!("{steps}/{}", self.max_steps);
            let min_s = format!("{minutes_used} of {} minutes", self.max_minutes);
            lines.push(match res {
                Resource::Tokens => format!(
                    "mission: token budget at {pct}% ({tokens_s}); steps {steps_s}; {min_s} used"
                ),
                Resource::Steps => format!(
                    "mission: step budget at {pct}% ({steps} of {}); tokens {tokens_s}; \
                     {min_s} used",
                    self.max_steps
                ),
                Resource::Minutes => format!(
                    "mission: time budget at {pct}% ({min_s}); steps {steps_s}; tokens {tokens_s}"
                ),
            });
        }
        lines
    }
}

/// A count as `3.3M` / `820.0k` / `42`, one decimal, rounded down.
fn human(n: u64) -> String {
    let n = u128::from(n);
    for (unit, suffix) in [(1_000_000u128, "M"), (1_000, "k")] {
        if n >= unit {
            let tenths = n * 10 / unit;
            return format!("{}.{}{suffix}", tenths / 10, tenths % 10);
        }
    }
    n.to_string()
}
