//! What a mission may still spend (#1494). Steps and tokens count the WHOLE
//! session (the durable usage ledger), so a resume starts at what the session
//! already used; minutes are the wall clock of this run only.

/// A `--max-steps` / `--max-tokens` value: `N` is the ceiling for the whole
/// session, `+N` leaves N more than the session already used (#1494).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag {
    pub value: u64,
    pub extend: bool,
}

impl std::str::FromStr for Flag {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let (extend, digits) = s.strip_prefix('+').map_or((false, s), |d| (true, d));
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!(
                "expected a number or +N (N more than used), got {s:?}"
            ));
        }
        let value = digits.parse().map_err(|_| format!("{s:?} is too large"))?;
        Ok(Self { value, extend })
    }
}

/// Which ceilings were given as `+N`: the value is then an increment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Extend {
    pub steps: bool,
    pub tokens: bool,
}

impl Extend {
    pub fn of(steps: Option<Flag>, tokens: Option<Flag>) -> Self {
        Self {
            steps: steps.is_some_and(|f| f.extend),
            tokens: tokens.is_some_and(|f| f.extend),
        }
    }

    /// The ceilings `(steps, tokens)` once `+N` values are added to the
    /// session's `used` counters; the others stay as given.
    pub fn apply(self, used: (u64, u64), max: (u64, u64)) -> (u64, u64) {
        let add = |on: bool, u: u64, m: u64| if on { u.saturating_add(m) } else { m };
        (
            add(self.steps, used.0, max.0),
            add(self.tokens, used.1, max.1),
        )
    }
}

/// The refusal for a resume whose ceilings are at or under what the session
/// already used: names each spent counter and the smallest flag value that
/// leaves room, instead of settling with zero turns.
pub fn refuse_spent(steps: (u64, u64), tokens: (u64, u64)) -> Result<(), String> {
    let spent: Vec<String> = [("steps", steps), ("tokens", tokens)]
        .iter()
        .filter(|(_, (used, max))| used >= max)
        .map(|(n, (used, max))| {
            let flag = format!("--max-{n}");
            format!(
                "{used}/{max} {n} used; pass {flag} >= {}",
                used.saturating_add(1)
            )
        })
        .collect();
    if spent.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} (the budgets count the whole session, not this run)",
        spent.join("; ")
    ))
}

/// How a turn that stopped the mission is named on stderr. `BudgetExhausted`
/// reaches here only as the per-turn poll limit (the step cap is handled by the
/// loop, and the mission's own budgets settle as `exhausted_*`): a wait on
/// `job_poll` / `agent_poll`, which no `--max-*` flag changes. Saying so keeps
/// it from being read as the step or token budget (#1494).
pub fn settled(outcome: &tole_core::turn::TurnOutcome) -> String {
    match outcome {
        tole_core::turn::TurnOutcome::BudgetExhausted => format!(
            "BudgetExhausted (the poll limit: {} polls in one turn; not --max-steps, \
             --max-tokens or --max-minutes)",
            tole_core::turn::POLL_LOOP_TRIP_AFTER
        ),
        other => format!("{other:?}"),
    }
}

/// `steps 26/160 (134 left); tokens 1.2M/4.0M (2.8M left); time 3/60 min (57 left)`.
pub fn remaining(steps: (u64, u64), tokens: (u64, u64), mins: (u64, u64)) -> String {
    let left = |u: u64, m: u64| m.saturating_sub(u);
    let h = super::warn::human;
    format!(
        "steps {}/{} ({} left); tokens {}/{} ({} left); time {}/{} min ({} left, this run)",
        steps.0,
        steps.1,
        left(steps.0, steps.1),
        h(tokens.0),
        h(tokens.1),
        h(left(tokens.0, tokens.1)),
        mins.0,
        mins.1,
        left(mins.0, mins.1),
    )
}

#[cfg(test)]
#[path = "../../tests/unit/mission_budget_tests.rs"]
mod tests;
