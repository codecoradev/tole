//! Relative time text of a row ("2m", "3h", "1d", "2w").

use crate::strings;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

/// How long ago `then_ms` was, as of `now_ms` (both milliseconds since the Unix
/// epoch; the caller supplies `now_ms`). Under a minute, and a time ahead of
/// `now_ms` (clocks differ), read as "now". Units: minutes, hours, days, weeks.
pub fn relative_time(now_ms: u64, then_ms: u64) -> String {
    let age = now_ms.saturating_sub(then_ms);
    match age {
        a if a < MINUTE => strings::RELATIVE_NOW.to_owned(),
        a if a < HOUR => format!("{}m", a / MINUTE),
        a if a < DAY => format!("{}h", a / HOUR),
        a if a < WEEK => format!("{}d", a / DAY),
        a => format!("{}w", a / WEEK),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_steps_up_at_each_boundary() {
        let now = 10 * WEEK;
        let at = |age: u64| relative_time(now, now - age);
        assert_eq!(at(0), "now");
        assert_eq!(at(MINUTE - 1), "now");
        assert_eq!(at(2 * MINUTE + 5), "2m");
        assert_eq!(at(HOUR - 1), "59m");
        assert_eq!(at(HOUR), "1h");
        assert_eq!(at(DAY - 1), "23h");
        assert_eq!(at(DAY), "1d");
        assert_eq!(at(WEEK - 1), "6d");
        assert_eq!(at(WEEK), "1w");
        assert_eq!(at(9 * WEEK), "9w");
    }

    #[test]
    fn a_time_ahead_of_now_reads_now() {
        assert_eq!(relative_time(1_000, 5_000_000), "now");
    }
}
