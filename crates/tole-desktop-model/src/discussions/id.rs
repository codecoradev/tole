//! The id of a discussion and the name of a helper: the one form the serve
//! accepts (`tole_core::discussion::id_ok`), checked here before an id reaches
//! an element key or a request.

/// Longest id or helper name the serve accepts, in bytes.
pub const MAX_ID_LEN: usize = 48;

/// `true` for `[a-z0-9-]{1,48}` that does not start with a hyphen: what the
/// serve gives a discussion and what it accepts as a helper's (profile) name.
/// Anything else is not drawn, not keyed and never sent back.
pub fn is_discussion_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The id of a discussion, only ever made from a string that passed
/// [`is_discussion_id`]: it is what a request names and what a key is built
/// from, so a cleaned or cut copy of a hostile id can never stand for another
/// discussion.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DiscussionId(String);

impl DiscussionId {
    /// `None` for a string that is not a discussion id.
    pub fn new(id: &str) -> Option<DiscussionId> {
        is_discussion_id(id).then(|| DiscussionId(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_serves_own_form_is_an_id() {
        for good in ["a", "pick-an-invoice-tool", "d-1k2j3h-1", &"a".repeat(48)] {
            assert!(is_discussion_id(good), "{good}");
            assert_eq!(DiscussionId::new(good).unwrap().as_str(), good);
        }
        for bad in [
            "",
            "-a",
            "A",
            "a b",
            "a_b",
            "a/b",
            "a\u{202E}b",
            "a\nb",
            "é",
            &"a".repeat(49),
        ] {
            assert!(!is_discussion_id(bad), "{bad:?}");
            assert!(DiscussionId::new(bad).is_none());
        }
    }
}
