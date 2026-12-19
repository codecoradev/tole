//! The care route's view of a session's helpers (#1378): is one still running?

use super::Delegator;

impl crate::approvals::care::ChildProbe for Delegator {
    /// Is a helper running or queued in this workspace's delegation log?
    ///
    /// Not only the helpers of this host's own goal: the root goal is begun
    /// lazily and a resumed session (after an eviction or a restart) is a new
    /// host with no memory of the goal it began before, while the helper it
    /// started keeps running with the allow list it was given. The log does
    /// not say which session started a helper, so any non-terminal helper in
    /// it counts: a request may be refused for another session's helper, never
    /// let through for its own. A helper whose process is gone is settled
    /// first, as `delegate` does, so a dead helper does not hold it forever.
    /// An unreadable log is treated as "a helper may be running".
    fn unsettled(&self) -> bool {
        match self.log.try_exists() {
            Ok(false) => return false, // nothing was ever delegated here
            Err(_) => return true,
            Ok(true) => {}
        }
        self.locked(|d| {
            Self::recover(d)?;
            Ok(d.nodes()
                .any(|n| n.parent.is_some() && !n.status.is_terminal()))
        })
        .unwrap_or(true)
    }
}
