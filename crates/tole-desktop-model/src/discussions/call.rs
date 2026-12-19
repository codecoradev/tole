//! What the page asks of the app, as plain data: one value per press that is
//! not the page's own business. The host takes them once, oldest first.

use super::form::StartRequest;
use super::id::DiscussionId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscussionsCall {
    /// Read the list and the helpers again now.
    Refresh,
    /// Follow this discussion (read it, and again while it is open); `None`
    /// follows none.
    Select(Option<DiscussionId>),
    /// The cost of a request: a dry run, nothing is written and no model is
    /// called.
    Estimate(StartRequest),
    /// Start it. The request names its id. This is the owner's press of the
    /// button, taken once.
    Start(StartRequest),
    /// Stop an open discussion: it closes with the report so far.
    Stop(DiscussionId),
    /// Continue one that nobody drives.
    Resume(DiscussionId),
}

/// Why the app did not take a [`DiscussionsCall`]: nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscussionsRefused {
    /// No serve to send it to (not ready, or its drivers are being made again).
    NoServe,
    /// The driver's inbox is full, or it stopped: press again.
    Busy,
}
