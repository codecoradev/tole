//! The loader thread: runs the loads the engine asks for, one at a time. It
//! decides nothing: it blocks on calls and reports the outcome to the worker as
//! an [`Input`].
//!
//! A load is up to [`MAX_PAGES`](crate::adapter::session_index::MAX_PAGES)
//! calls of `GET /sessions/index`, joined by [`Pages`]. A failure of the first
//! page fails the load; a failure of a later one ends it with what was read,
//! which the model reads as a partial list. A panic inside a call is that
//! call's failure; a panic anywhere else is caught by `run_guarded` and ends the
//! driver (the view reads unknown).
//!
//! Between two pages the loader asks whether to go on: not after the stop
//! signal, and not for a load the engine has dropped (a sleep, aged rows, a
//! state thrown away), whose answer would be ignored. A hung serve therefore
//! holds the loader for one call, not for five, and the slot the engine waits
//! on is free sooner.

use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;

use tole_client::Error;
use tole_desktop_model::IndexRead;

use super::engine::{Input, LoadId};
use super::store::Store;
use crate::adapter::session_index::{Next, Pages};
use crate::driver::api::Api;
use crate::driver::clock::Shutdown;
use crate::driver::guard::{guarded, panicked};

/// One whole load, page after page. `go` says whether to read on: it is
/// asked before every page, and a `false` ends the load with what was read (the
/// list is partial). The caller's answer is then ignored, so a stop or a load
/// the engine dropped costs one call at most, not five.
pub(super) fn load(api: &dyn Api, go: &dyn Fn() -> bool) -> Result<IndexRead, Error> {
    let mut pages = Pages::new();
    loop {
        if !go() {
            return Ok(pages.finish(true));
        }
        let q = pages.query();
        match guarded(|| api.session_index(&q)).unwrap_or_else(|| Err(panicked())) {
            Ok(page) => match pages.page(&page) {
                Next::Cursor(_) => {}
                Next::Done => return Ok(pages.finish(false)),
            },
            Err(_) if pages.has_pages() => return Ok(pages.finish(true)),
            Err(e) => return Err(e),
        }
    }
}

/// Runs the loads the engine asks for. The answer is sent whatever it is (a
/// full inbox waits: an answer is never dropped).
pub(super) fn loader(
    api: Arc<dyn Api>,
    jobs: Receiver<LoadId>,
    inbox: SyncSender<Input>,
    stop: Shutdown,
    store: Arc<Store>,
) {
    for id in jobs {
        if stop.is_set() {
            return;
        }
        let go = || !stop.is_set() && store.trusts(id.number());
        if inbox.send(Input::Loaded(id, load(&*api, &go))).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::driver::fake::FakeApi;
    use crate::driver::index::fixtures::{page_of, session};

    fn two_pages() -> Arc<FakeApi> {
        let api = FakeApi::new();
        api.reply_index(Ok(page_of(vec![session("a", 2)], Some("c1"))));
        api.reply_index(Ok(page_of(vec![session("b", 1)], None)));
        api
    }

    #[test]
    fn a_load_that_may_go_on_reads_every_page() {
        let api = two_pages();
        let read = load(&*api, &|| true).expect("a read");
        assert_eq!(read.rows.len(), 2);
        assert!(!read.more);
    }

    #[test]
    fn a_load_that_is_told_to_stop_between_pages_reads_no_further_and_says_so() {
        let api = two_pages();
        let asked = Cell::new(0);
        let go = || {
            asked.set(asked.get() + 1);
            asked.get() == 1
        };
        let read = load(&*api, &go).expect("what was read");
        assert_eq!(api.index_calls().len(), 1, "the second page was not asked");
        assert_eq!(read.rows.len(), 1);
        assert!(read.more, "the list is partial");
    }

    #[test]
    fn a_load_told_to_stop_before_its_first_page_makes_no_call() {
        let api = two_pages();
        let read = load(&*api, &|| false).expect("an empty read");
        assert!(api.index_calls().is_empty());
        assert!(read.rows.is_empty());
    }
}
