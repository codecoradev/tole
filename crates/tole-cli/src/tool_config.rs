//! Which tools the config offers the model: `[mcp_tools]` (#1552) and
//! `verify_quote` (#1519). `verify_quote = false` leaves that tool out of
//! every session of this process. User config only: a repository must not be
//! able to take away the check of what a page says.

use crate::config::Config;
use std::sync::atomic::{AtomicBool, Ordering};
use tole_core::receipts::VerifyQuoteTool;
use tole_core::{secrets::SecretSet, tool::Tool};

static VERIFY_QUOTE_OFF: AtomicBool = AtomicBool::new(false);

/// Set both from the layered config, once at start-up.
pub fn set_from(cfg: Option<&Config>) {
    crate::mcp_tools::set_from(cfg);
    let off = cfg.and_then(|c| c.verify_quote) == Some(false);
    VERIFY_QUOTE_OFF.store(off, Ordering::Relaxed);
}

/// The `verify_quote` tool over `fetch`, unless the config turned it off.
pub fn verify_quote(fetch: Box<dyn Tool>, secrets: &SecretSet) -> Option<Box<dyn Tool>> {
    let off = VERIFY_QUOTE_OFF.load(Ordering::Relaxed);
    (!off).then(|| Box::new(VerifyQuoteTool::new(fetch).with_secrets(secrets)) as Box<dyn Tool>)
}

/// The warning printed when a project config sets `verify_quote`.
pub fn verify_quote_ignored_warning(shown: &str) -> String {
    format!(
        "ignoring `verify_quote` in project config {shown}: it can only be set in the user config"
    )
}
