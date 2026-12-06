//! The owner's list checked against the rounds of a report.

use super::report::{Check, Report};

impl Report {
    /// The criteria, each with how the latest round that checked the list
    /// judged it (`None` for a criterion that round has no judgement for).
    /// Every criterion has `None` while no round has checked the list.
    pub fn criteria_status(&self) -> Vec<(&str, Option<&Check>)> {
        let latest = self.rounds.iter().rev().find(|r| !r.checks.is_empty());
        self.criteria
            .iter()
            .enumerate()
            .map(|(at, c)| (c.as_str(), latest.and_then(|r| r.checks.get(at))))
            .collect()
    }

    /// Whether any round has checked the list: only then is it "checked".
    pub fn list_checked(&self) -> bool {
        self.rounds.iter().any(|r| !r.checks.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::super::report::fixtures;
    use super::*;

    #[test]
    fn a_list_no_round_checked_is_not_called_checked() {
        let mut raw = fixtures::raw("a");
        raw.criteria = vec!["one".into(), "two".into()];
        for round in &mut raw.rounds {
            round.checklist.clear();
        }
        let report = Report::new(raw).expect("a report");
        assert!(!report.list_checked());
        assert!(report.criteria_status().iter().all(|(_, c)| c.is_none()));
    }

    #[test]
    fn the_latest_round_that_checked_judges_each_criterion_by_place() {
        let mut raw = fixtures::raw("a");
        raw.criteria = vec!["one".into(), "two".into(), "three".into()];
        raw.rounds[0].checklist.clear();
        let report = Report::new(raw).expect("a report");
        assert!(report.list_checked());
        let status = report.criteria_status();
        assert_eq!(status.len(), 3);
        assert_eq!(status[0].0, "one");
        assert_eq!(status[0].1.map(|c| c.met), Some(true));
        assert_eq!(status[1].1.map(|c| c.met), Some(false));
        assert!(status[2].1.is_none(), "no judgement for the third");
    }
}
