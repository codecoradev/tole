//! The key of every element of a moment. Constants and positions only: no word
//! from outside (a serve's last words, a folder name) is ever part of a key.

/// The full page of a moment.
pub const PAGE: &str = "moment-page";
/// The card of a moment above a page.
pub const CARD: &str = "moment-card";
/// The title of a moment.
pub const TITLE: &str = "moment-title";
/// The checklist of setup steps.
pub const STEPS: &str = "moment-steps";
/// The one button of a moment.
pub const ACTION: &str = "moment-action";
/// The step only the owner can take, in words (no button).
pub const WORDS: &str = "moment-next-words";

/// A step of the checklist, by its place in it.
pub fn step(at: usize) -> String {
    format!("moment-step-{at}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_never_collide_and_a_step_is_a_position() {
        let mut keys = vec![
            PAGE.to_owned(),
            CARD.to_owned(),
            TITLE.to_owned(),
            STEPS.to_owned(),
            ACTION.to_owned(),
            WORDS.to_owned(),
        ];
        keys.extend((0..4).map(step));
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
        assert_eq!(step(2), "moment-step-2");
    }
}
