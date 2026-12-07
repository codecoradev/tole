//! Tests of the status line and its badges.

use super::*;
use tole_desktop_model::{Action, Badge, ServeFailure};

fn status(serve: ServeState) -> Status {
    Status {
        serve,
        skills_unknown: false,
        actionable: true,
    }
}

fn running() -> ServeState {
    ServeState::Running {
        version: "1.2".into(),
    }
}

#[test]
fn a_ready_serve_has_no_notice() {
    assert_eq!(status(running()).notice(), None);
    let attached = ServeState::Attached {
        version: "1.2".into(),
    };
    assert_eq!(status(attached).notice(), None);
}

#[test]
fn a_serve_that_is_not_ready_says_so_in_the_models_words() {
    let restarting = ServeState::Restarting {
        attempt: 2,
        retry_in: Duration::from_secs(4),
    };
    for serve in [
        ServeState::Starting,
        restarting,
        ServeState::Stopping,
        ServeState::Stopped,
        ServeState::Failed(ServeFailure::BinaryNotFound),
    ] {
        let notice = status(serve.clone()).notice().expect("a notice");
        assert_eq!(notice.text, strings::serve_state_label(&serve));
        assert_eq!(notice.tone, serve.connection_status().tone());
    }
}

#[test]
fn the_button_is_the_one_the_failure_calls_for_and_only_then() {
    let gave_up = ServeState::Failed(ServeFailure::GaveUp {
        attempts: 6,
        detail: "exit 1".into(),
    });
    let offer = status(gave_up).notice().unwrap().offer.expect("a button");
    assert_eq!(offer.action, OwnerAction::Retry);
    assert_eq!(offer.label, "Try again");

    let mismatch = ServeState::Failed(ServeFailure::VersionMismatch {
        found: Some(1),
        expected: 2,
    });
    let offer = status(mismatch).notice().unwrap().offer.expect("a button");
    assert_eq!(offer.action, OwnerAction::RestartServe);
    assert_eq!(offer.label, "Restart Tole");

    // Nothing for the owner to press: starting, or a missing binary.
    for serve in [
        ServeState::Starting,
        ServeState::Failed(ServeFailure::BinaryNotFound),
    ] {
        assert_eq!(status(serve).notice().unwrap().offer, None);
    }
}

#[test]
fn an_app_that_could_not_start_is_a_failed_serve_the_owner_is_told_about() {
    let s = Status::failed_to_start("no threads".into());
    let notice = s.notice().expect("a notice");
    assert!(notice.text.contains("no threads"), "{}", notice.text);
    assert_eq!(notice.tone, Tone::Bad);
    assert_eq!(notice.offer, None, "there is no app to press it on");
    assert!(s.skills_unknown);
}

#[test]
fn an_unknown_skills_count_shows_the_mark_and_never_a_zero() {
    // Every other row has a known count, so only the Status flag can put a
    // mark on the skills row, and a leak of the flag to another row shows.
    let mut shell = ShellState::new();
    shell.apply(Action::SetApprovalsPending(Badge::Count(0)));
    shell.apply(Action::SetSkillsNew(Badge::Count(0)));
    shell.apply(Action::SetAutomationsOn(Badge::Count(0)));
    shell.apply(Action::SetDiscussionsNeedYou(Badge::Count(0)));
    let unknown = Status {
        serve: running(),
        skills_unknown: true,
        actionable: true,
    };
    let mark = Some(strings::BADGE_UNKNOWN.to_owned());
    assert_ne!(
        shell.badge_text(Section::SkillsAndTools),
        mark,
        "a known count"
    );
    assert_eq!(
        badge_text(Some(&unknown), &shell, Section::SkillsAndTools),
        mark
    );
    for section in [
        Section::Approvals,
        Section::Automations,
        Section::Discussions,
        Section::NewTask,
        Section::Search,
        Section::Settings,
    ] {
        assert_eq!(
            badge_text(Some(&unknown), &shell, section),
            shell.badge_text(section),
            "{section:?} says what the shell says"
        );
    }
    // A shell that does not know says its own unknown on each row.
    let mut unsure = ShellState::new();
    unsure.apply(Action::SetApprovalsPending(Badge::Unknown));
    for section in [
        Section::Approvals,
        Section::Automations,
        Section::Discussions,
    ] {
        assert_eq!(badge_text(Some(&unknown), &unsure, section), mark);
    }
}

#[test]
fn a_known_count_and_a_preview_read_as_the_shell_says() {
    let mut shell = ShellState::new();
    shell.apply(Action::SetSkillsNew(Badge::Count(3)));
    let known = status(running());
    let three = shell.badge_text(Section::SkillsAndTools);
    assert!(three.is_some());
    assert_eq!(
        badge_text(Some(&known), &shell, Section::SkillsAndTools),
        three
    );
    assert_eq!(badge_text(None, &shell, Section::SkillsAndTools), three);
}
