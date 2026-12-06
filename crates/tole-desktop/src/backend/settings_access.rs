//! The settings driver's handle, by the same look as the other drivers'.

use super::Backend;
use crate::driver::settings;

impl Backend {
    /// [`with_approvals`](Self::with_approvals) for the settings driver (the
    /// read, on request).
    pub fn with_settings<R>(&self, f: impl FnOnce(&settings::Handle) -> R) -> Option<R> {
        let look = self.link.look();
        let attached = self.shared.current(&look)?;
        Some(f(&attached.settings))
    }
}
