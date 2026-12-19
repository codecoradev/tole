//! The lock of a press that is waiting for its answer.

/// A press that is waiting for its answer: when it was pressed, what the
/// driver's slot said then (the answer of an EARLIER attempt may still stand
/// in it) and whether the slot has shown this attempt in flight since. The
/// answer counts only if it is a new one (the view's count moved, or the slot
/// changed, or it was seen in flight), so a retry cannot unlock itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Held<S> {
    pub(super) since: u64,
    prior: S,
    count: u32,
    seen: bool,
}

impl<S: Clone + PartialEq> Held<S> {
    pub(super) fn new(since: u64, prior: &S, count: u32) -> Self {
        Held {
            since,
            prior: prior.clone(),
            count,
            seen: false,
        }
    }

    /// Whether `slot` now holds the answer of this attempt (`answers`); `count`
    /// is the view's number of answers put in it so far.
    pub(super) fn answered(
        &mut self,
        slot: &S,
        count: u32,
        in_flight: bool,
        answers: bool,
    ) -> bool {
        self.seen |= in_flight;
        answers && (self.seen || count != self.count || *slot != self.prior)
    }
}
