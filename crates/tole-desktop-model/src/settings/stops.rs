//! The controls of the Settings pages, in the order Tab visits them.

use super::group::Group;
use super::state::SettingsState;

/// One stop of the Settings pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsStop {
    /// An entry of the navigation.
    Group(Group),
    /// "Read again": the only press that reaches the app.
    Refresh,
    /// A helper of the list, by its place in it.
    Helper(usize),
}

impl SettingsState {
    /// The stops, first to last: the five groups, Read again, then (on the
    /// Helpers group, once the helpers were read) one per helper. Empty while
    /// the Settings are closed, so a closed page has no stop.
    pub fn stops(&self) -> Vec<SettingsStop> {
        if !self.is_open() {
            return Vec::new();
        }
        let mut stops: Vec<SettingsStop> = Group::ALL.map(SettingsStop::Group).to_vec();
        stops.push(SettingsStop::Refresh);
        if self.group() == Group::Helpers {
            stops.extend((0..self.helper_list().len()).map(SettingsStop::Helper));
        }
        stops
    }
}
