//! What the UI reads from the index driver: a cloned, plain-data copy of what
//! is known of the list.

use tole_desktop_model::SessionIndex;

use super::store::{Feed, Shared};

/// The session index as of one moment.
///
/// [`index`](Self::index) says how sure the list is
/// ([`IndexLoad`](tole_desktop_model::IndexLoad): unknown, ready, partial,
/// unreachable) and holds the rows the model kept. A list that was not read, or
/// whose last read failed, or that is older than twice the refresh interval, has
/// no rows: it is never an empty list that claims to be known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexView {
    pub index: SessionIndex,
    /// Failures in a row and whether a call is out.
    pub feed: Feed,
}

impl IndexView {
    /// What there is before a driver has run, and after it stopped: nothing
    /// known.
    pub fn unknown() -> Self {
        Self::of(&Shared::default())
    }

    pub(super) fn of(shared: &Shared) -> Self {
        IndexView {
            index: shared.index.clone(),
            feed: shared.feed,
        }
    }
}
