//! How each list was last read, for the first-setup and recovery moments.
//!
//! The moments say "some of what you see may be out of date" only about a list
//! the app knows it read badly: a read that failed (a read that came in part is
//! reported too, as a fact, and raises no card). This asks
//! each driver what it already holds (`Source::session_index`,
//! `Source::approvals`, `Source::automations`, `Source::skills_page`) and maps
//! it with the model's own rules ([`Read::from`]); it asks nothing of the serve.
//!
//! - **Only on a change.** The reads change when the app says something changed,
//!   so the hook runs then and never on a quiet pump (the host calls it with the
//!   pump's `changed`), and only while the serve is ready: the moment ignores
//!   the reads of a serve that is not.
//! - **A source that cannot report is left out, never guessed.** A source with
//!   no Skills page is not in the reads; a list nobody has read yet is
//!   [`Read::NotRead`], which says nothing.
//! - **Nothing is made up for the others.** A read that failed is `Failed`,
//!   whatever the page shows; a count the driver could not take whole is
//!   `Partial`.

use tole_desktop::driver::approvals::ApprovalsView;
use tole_desktop::driver::automations::AutomationsView;
use tole_desktop::ui::Source;
use tole_desktop_model::{Badge, Load, Read, ReadSource, Reads, SkillsPane};

use crate::hooks::Frame;

/// The reads of this pump: none while the serve is not ready.
pub fn of(frame: &Frame<'_>) -> Reads {
    if !frame.shell.serve.as_ref().is_some_and(|s| s.is_ready()) {
        return Reads::none();
    }
    from_source(frame.source)
}

/// The reads the source can report.
pub fn from_source(source: &dyn Source) -> Reads {
    let mut reads = Reads::none()
        .with(ReadSource::Tasks, Read::from(source.session_index().load()))
        .with(ReadSource::Approvals, approvals(&source.approvals()))
        .with(ReadSource::Automations, automations(&source.automations()));
    if let Some(pane) = source.skills_page() {
        reads = reads.with(ReadSource::SkillsAndTools, skills(&pane));
    }
    reads
}

/// The queue: a fetch of the whole list that failed is a failed read, a count
/// that is known is a current one, and anything else says nothing (the first
/// read may be on its way).
fn approvals(view: &ApprovalsView) -> Read {
    match (view.fetch_failures, view.badge) {
        (0, Badge::Count(_)) => Read::Current,
        (0, Badge::Unknown) => Read::NotRead,
        _ => Read::Failed,
    }
}

/// The jobs: the driver's load, and rows it left out make a read that came in
/// part.
fn automations(view: &AutomationsView) -> Read {
    match Read::from(&view.page.load) {
        Read::Current if view.left_out > 0 => Read::Partial,
        read => read,
    }
}

/// The two tabs as one list: either failing is a failure, a server that said it
/// could only read part is a partial read, and the list is current only when
/// both tabs were read.
fn skills(pane: &SkillsPane) -> Read {
    let page = &pane.page;
    let (skills, tools) = (Read::from(&page.skills_load), Read::from(&page.tools_load));
    let partial = (page.skills_load == Load::Ready && page.skills.is_partial())
        || (page.tools_load == Load::Ready && !page.tools_notes.is_empty());
    if skills == Read::Failed || tools == Read::Failed {
        Read::Failed
    } else if partial {
        Read::Partial
    } else if skills == Read::Reading || tools == Read::Reading {
        Read::Reading
    } else if skills == Read::Current && tools == Read::Current {
        Read::Current
    } else {
        Read::NotRead
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(skills: Load, tools: Load) -> SkillsPane {
        let mut pane = SkillsPane::default();
        pane.page.skills_load = skills;
        pane.page.tools_load = tools;
        pane
    }

    #[test]
    fn two_tabs_read_as_one_list_by_the_worse_of_them() {
        let failed = || Load::Failed("down".into());
        assert_eq!(skills(&pane(Load::Ready, Load::Ready)), Read::Current);
        assert_eq!(skills(&pane(Load::Ready, failed())), Read::Failed);
        assert_eq!(skills(&pane(failed(), Load::Loading)), Read::Failed);
        assert_eq!(skills(&pane(Load::Ready, Load::Loading)), Read::Reading);
        assert_eq!(skills(&pane(Load::Ready, Load::Idle)), Read::NotRead);
        assert_eq!(skills(&pane(Load::Idle, Load::Idle)), Read::NotRead);
    }

    #[test]
    fn a_server_that_could_read_only_part_is_a_partial_read() {
        let mut p = pane(Load::Ready, Load::Ready);
        p.page.tools_notes = vec!["one tool could not be read".into()];
        assert_eq!(skills(&p), Read::Partial);
        // A note on a tab that was not read says nothing about it.
        let mut idle = pane(Load::Ready, Load::Idle);
        idle.page.tools_notes = vec!["old".into()];
        assert_eq!(skills(&idle), Read::NotRead);
    }

    #[test]
    fn a_queue_is_failed_current_or_silent() {
        let mut view = ApprovalsView::unknown();
        assert_eq!(approvals(&view), Read::NotRead);
        view.badge = Badge::Count(2);
        assert_eq!(approvals(&view), Read::Current);
        view.fetch_failures = 3;
        assert_eq!(approvals(&view), Read::Failed, "the last fetch failed");
        view.badge = Badge::Unknown;
        assert_eq!(approvals(&view), Read::Failed);
    }

    #[test]
    fn jobs_left_out_make_a_partial_read_and_a_failed_load_stays_failed() {
        let mut view = AutomationsView::not_loaded();
        assert_eq!(automations(&view), Read::NotRead);
        view.page.load = Load::Ready;
        assert_eq!(automations(&view), Read::Current);
        view.left_out = 3;
        assert_eq!(automations(&view), Read::Partial);
        view.page.load = Load::Failed("down".into());
        assert_eq!(automations(&view), Read::Failed);
    }
}
