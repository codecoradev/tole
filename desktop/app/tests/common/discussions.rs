//! The discussions part of the double: what the driver says, what the host
//! asked of it, and how it answers a call.
#![allow(dead_code)]

use tole_desktop_model::discussions::{DiscussionsCall, DiscussionsRefused, DiscussionsView};

/// What the double says of the discussions driver and what it was asked.
#[derive(Default)]
pub struct Disc {
    /// The driver's view (`Source::discussions`).
    pub view: DiscussionsView,
    /// What `discussions_call` answers (`None`: taken).
    pub refuse: Option<DiscussionsRefused>,
    /// The calls handed over, in order, whether or not they were taken.
    pub calls: Vec<DiscussionsCall>,
}
