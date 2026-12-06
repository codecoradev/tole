//! The session index through the backend: read over the same api as the other
//! drivers, unknown whenever there is no driver for the serve that is there now.

use tole_desktop_model::{IndexLoad, ServeState};

use super::fake::{restarting, running, FakeLink};
use super::rig::{known_api, Rig};

#[test]
fn a_ready_serve_gives_the_list_and_a_serve_that_is_not_ready_gives_none() {
    let link = FakeLink::new(ServeState::Starting);
    link.queue_api(known_api(0, 0));
    let rig = Rig::start(link.clone());
    let view = rig.backend().session_index();
    assert_eq!(view.index.load(), IndexLoad::Unknown);
    assert!(!view.index.has_rows(), "not an empty list");
    assert!(rig.backend().with_index(|_| ()).is_none());
    link.set(running("1"));
    rig.wait_ticking("the index is known", |b| b.session_index().index.has_rows());
    let view = rig.backend().session_index();
    assert_eq!(view.index.load(), IndexLoad::Ready);
    let ids: Vec<_> = view.index.rows().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["s2", "s1"]);
}

#[test]
fn leaving_the_ready_state_reads_unknown_before_the_worker_has_looked() {
    let link = FakeLink::ready();
    link.queue_api(known_api(0, 0));
    let rig = Rig::start(link.clone());
    rig.wait("the index is known", |b| b.session_index().index.has_rows());
    // The clock stands still: the worker has not had a tick to notice.
    link.set(restarting());
    let view = rig.backend().session_index();
    assert_eq!(view.index.load(), IndexLoad::Unknown);
    assert!(!view.index.has_rows(), "never the old serve's list");
    assert!(rig.backend().with_index(|_| ()).is_none());
}
