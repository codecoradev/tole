//! What the moments claim in words: only what the window knows, and only
//! where it is true (review of the connection moments).

use super::*;
use std::time::Duration;

fn state() -> ShellState {
    let mut s = ShellState::new();
    s.apply(crate::Action::AddFolder {
        name: "Invoices".into(),
        path: "/home/o/Invoices".into(),
    });
    s
}

fn serve_moment(serve: ServeState) -> MomentView {
    moment(MomentInput {
        state: &state(),
        serve: Some(&serve),
        reads: &Reads::none(),
        ai: None,
    })
}

fn restarting() -> ServeState {
    ServeState::Restarting {
        attempt: 1,
        retry_in: Duration::from_secs(2),
    }
}

#[test]
fn a_failed_tasks_read_is_told_nowhere_but_the_stale_card_so_the_card_promises_no_more() {
    // The premise: a failed read of the Tasks list has no rows and, with no
    // task open, no groups and so no note; the sidebar draws nothing for it.
    let failed = crate::SessionIndex::unreachable();
    let state = state();
    assert!(failed.groups(&state, &[], &[]).is_none());
    assert_eq!(Read::from(failed.load()), Read::Failed);
    // So the card cannot say that each page tells what it could not read.
    let note = words::STALE_NOTE.to_lowercase();
    assert!(!note.contains("each page"), "{note}");
    assert!(!note.contains("says what"), "{note}");
    assert!(!note.contains("tells what"), "{note}");
    // It says what a failed read means for the page: old rows, or none.
    assert!(note.contains("old") && note.contains("nothing"), "{note}");
}

#[test]
fn the_other_pages_may_not_be_current_is_said_only_where_a_page_stays() {
    // The Reconnecting card sits above a page that stays: its rows are old.
    let card = serve_moment(restarting());
    assert_eq!(card.placement(), Placement::Card);
    assert!(card.lines.contains(&words::NOT_CURRENT_NOTE.to_owned()));
    // A moment that takes the page leaves no other page on screen to describe.
    let page_moments = [
        serve_moment(ServeState::Stopping),
        serve_moment(ServeState::Failed(ServeFailure::CouldNotStop)),
        serve_moment(ServeState::Failed(ServeFailure::CredentialUnavailable)),
        serve_moment(ServeState::Stopped),
        serve_moment(ServeState::Starting),
        moment(MomentInput {
            state: &state(),
            serve: None,
            reads: &Reads::none(),
            ai: None,
        }),
    ];
    let mut unreachable = state();
    unreachable.apply(crate::Action::SetConnection(crate::Connection {
        target: crate::Target::ThisComputer,
        status: ConnectionStatus::Unreachable,
    }));
    let unreachable = moment(MomentInput {
        state: &unreachable,
        serve: None,
        reads: &Reads::none(),
        ai: None,
    });
    assert_eq!(unreachable.moment, Moment::Unreachable);
    for v in page_moments.iter().chain([&unreachable]) {
        assert_eq!(v.placement(), Placement::Page, "{:?}", v.moment);
        assert!(
            !v.lines.contains(&words::NOT_CURRENT_NOTE.to_owned()),
            "{:?} describes pages that are not on screen",
            v.moment
        );
        assert!(
            !v.lines.is_empty(),
            "{:?} keeps its own first line",
            v.moment
        );
    }
}
