//! The key of every element of the Settings pages.
//!
//! Built from places (a group's index, a card's and a row's position, a
//! helper's place in the list) and holding no word and no text from outside: a
//! helper's name never reaches a key. What an owner reads is each element's
//! label.

use tole_desktop_model::settings::{Group, SettingsStop};

pub const PAGE: &str = "settings-page";
pub const NAV: &str = "settings-nav";
pub const NAV_TITLE: &str = "settings-nav-title";
pub const REFRESH: &str = "settings-refresh";
pub const CONTENT: &str = "settings-content";
pub const TITLE: &str = "settings-title";
pub const HELPERS: &str = "settings-helpers";
pub const HELPER_LIST: &str = "settings-helper-list";
pub const HELPER_NOTE: &str = "settings-helper-note";
pub const HELPER_STANDING: &str = "settings-helper-standing";
pub const DETAIL: &str = "settings-helper-detail";
pub const DETAIL_NAME: &str = "settings-helper-name";

/// The control in the rail that opens the Settings.
pub const OPEN: &str = "rail-settings";

/// An entry of the navigation.
pub fn group(group: Group) -> String {
    format!("settings-group-{}", group.index())
}

/// A card of the group's page.
pub fn card(at: usize) -> String {
    format!("settings-card-{at}")
}

/// A row of a card of the group's page.
pub fn card_row(card: usize, at: usize) -> String {
    format!("settings-card-{card}-row-{at}")
}

/// A card of the picked helper.
pub fn helper_card(at: usize) -> String {
    format!("settings-helper-card-{at}")
}

/// A row of a card of the picked helper.
pub fn helper_row(card: usize, at: usize) -> String {
    format!("settings-helper-card-{card}-row-{at}")
}

/// An entry of the helper list.
pub fn helper(at: usize) -> String {
    format!("settings-helper-{at}")
}

/// The element key of a stop.
pub fn of_stop(stop: SettingsStop) -> String {
    match stop {
        SettingsStop::Group(g) => group(g),
        SettingsStop::Refresh => REFRESH.to_owned(),
        SettingsStop::Helper(at) => helper(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_of_the_same_kind_never_collide() {
        let mut keys: Vec<String> = Group::ALL.iter().map(|g| group(*g)).collect();
        for c in 0..3 {
            keys.push(card(c));
            keys.push(helper_card(c));
            for r in 0..3 {
                keys.push(card_row(c, r));
                keys.push(helper_row(c, r));
            }
        }
        keys.extend((0..3).map(helper));
        keys.extend([REFRESH, OPEN, PAGE, NAV, CONTENT, TITLE].map(str::to_owned));
        let unique: HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn a_stop_has_the_key_of_its_element() {
        assert_eq!(of_stop(SettingsStop::Refresh), REFRESH);
        assert_eq!(
            of_stop(SettingsStop::Group(Group::Safety)),
            group(Group::Safety)
        );
        assert_eq!(of_stop(SettingsStop::Helper(2)), helper(2));
    }
}
