//! The helpers the owner can ask: the profiles of the owner's configuration
//! (`GET /profiles`), read-only. A discussion's participants are profile names.

use super::id::is_discussion_id;
use crate::plain::{printable, Load};

/// Most helpers kept.
pub const MAX_HELPERS: usize = 64;
/// Longest role line drawn, in characters.
pub const MAX_ROLE_CHARS: usize = 80;
/// Longest failure words kept.
pub const MAX_ERROR_CHARS: usize = 200;

/// A profile of `GET /profiles`: its name, the start of its persona and the
/// reason it could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawProfile {
    pub name: String,
    pub persona: Option<String>,
    pub error: Option<String>,
}

/// A helper the owner can choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Helper {
    /// The profile name, in the form the serve accepts for a participant.
    pub name: String,
    /// What it is for: the first line of its persona, cleaned and cut.
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HelpersState {
    pub load: Load,
    pub helpers: Vec<Helper>,
    /// Profiles of the answer that cannot be chosen: a name the serve does not
    /// accept for a participant, a profile that could not be read, a repeat.
    pub left_out: usize,
}

impl HelpersState {
    pub fn loaded(&mut self, profiles: Vec<RawProfile>) {
        let mut helpers: Vec<Helper> = Vec::new();
        let mut left_out = 0;
        for p in profiles {
            let usable = is_discussion_id(&p.name)
                && p.error.is_none()
                && helpers.len() < MAX_HELPERS
                && !helpers.iter().any(|h| h.name == p.name);
            if !usable {
                left_out += 1;
                continue;
            }
            let role = p
                .persona
                .as_deref()
                .and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty()))
                .map(|l| printable(l, MAX_ROLE_CHARS))
                .filter(|r| !r.is_empty());
            helpers.push(Helper { name: p.name, role });
        }
        self.helpers = helpers;
        self.left_out = left_out;
        self.load = Load::Ready;
    }

    /// The read failed: the old helpers stay (the serve checks every name
    /// again when a discussion starts), marked by the load.
    pub fn failed(&mut self, message: &str) {
        self.load = Load::Failed(printable(message, MAX_ERROR_CHARS));
    }

    pub fn has(&self, name: &str) -> bool {
        self.helpers.iter().any(|h| h.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str, persona: Option<&str>) -> RawProfile {
        RawProfile {
            name: name.into(),
            persona: persona.map(str::to_owned),
            error: None,
        }
    }

    #[test]
    fn only_names_the_serve_accepts_can_be_chosen_and_the_role_is_cleaned() {
        let mut h = HelpersState::default();
        let mut unreadable = profile("broken", None);
        unreadable.error = Some("bad toml".into());
        h.loaded(vec![
            profile(
                "planner",
                Some("\n  Puts the steps\u{202E} in order\nsecond line"),
            ),
            profile("Bad Name", None),
            profile("planner", None),
            unreadable,
            profile("skeptic", Some("   ")),
        ]);
        let names: Vec<_> = h.helpers.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["planner", "skeptic"]);
        assert_eq!(h.left_out, 3);
        assert_eq!(
            h.helpers[0].role.as_deref(),
            Some("Puts the steps in order")
        );
        assert_eq!(h.helpers[1].role, None);
        assert!(h.has("planner") && !h.has("Bad Name"));
        h.failed("no route");
        assert_eq!(h.helpers.len(), 2);
        assert!(matches!(h.load, Load::Failed(_)));
    }
}
