//! The handles of the drivers, as the UI reaches them: each call gets the
//! handle of the driver for the serve that is there now, for the call only.

use super::Backend;
use crate::driver::index::IndexView;
use crate::driver::{approvals, automations, discussions, index, skills};

impl Backend {
    /// Call `f` with the approvals driver's handle (decide, select, tab, the
    /// message box), if there is a driver for the serve that is there now:
    /// `None` otherwise. The handle lives for the call only, so a restart
    /// cannot leave the UI holding one.
    pub fn with_approvals<R>(&self, f: impl FnOnce(&approvals::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.approvals))
    }

    /// [`with_approvals`](Self::with_approvals) for the skills driver (refresh,
    /// tab).
    pub fn with_skills<R>(&self, f: impl FnOnce(&skills::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.skills))
    }

    /// [`with_approvals`](Self::with_approvals) for the automations driver
    /// (switch, select, refresh, dismiss).
    pub fn with_automations<R>(&self, f: impl FnOnce(&automations::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.automations))
    }

    /// [`with_approvals`](Self::with_approvals) for the discussions driver
    /// (read again, follow one, the owner's four calls).
    pub fn with_discussions<R>(&self, f: impl FnOnce(&discussions::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.discussions))
    }

    /// [`with_approvals`](Self::with_approvals) for the index driver (refresh).
    pub fn with_index<R>(&self, f: impl FnOnce(&index::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.index))
    }

    /// The session index as of now: what the sidebar's list of sessions is
    /// made from. Unknown (no rows, never an empty list) while there is no
    /// driver for the serve that is there now. Kept out of
    /// [`snapshot`](Self::snapshot) because it holds the rows themselves, which
    /// a read of the counts has no use for.
    pub fn session_index(&self) -> IndexView {
        self.with_index(|h| h.snapshot())
            .unwrap_or_else(IndexView::unknown)
    }
}
