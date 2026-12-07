//! The Settings pages' state: whether they are open, the group shown, the
//! helper picked, and what the serve said (cleaned).
//!
//! The window owns two things: the group and the helper the owner chose. The
//! rest is the serve's, replaced whole by every read ([`SettingsState::adopt`]),
//! so a page never mixes two reads. Nothing here writes to the serve: the
//! desktop has no route that changes configuration, so the pages hold no draft
//! and no "Save".

use super::facts::{Helper, ModelFacts, ServeFacts, MAX_HELPERS};
use super::group::Group;
use super::read::{Read, SettingsFeed};

/// The Settings pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsState {
    open: bool,
    group: Group,
    /// The helper picked: its place and its cleaned name. The place tells two
    /// helpers apart whose names are the same once cleaned (or both hidden);
    /// the name keeps the pick on the same helper when a read reorders the list.
    picked: Option<(usize, String)>,
    pub(super) serve: Read<ServeFacts>,
    pub(super) models: Read<ModelFacts>,
    pub(super) helpers: Read<Vec<Helper>>,
    /// Helpers past [`MAX_HELPERS`] that were left out.
    pub(super) helpers_cut: usize,
    pub(super) reading: bool,
}

impl SettingsState {
    /// Closed, on General, nothing read.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the Settings take the main area.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The group shown.
    pub fn group(&self) -> Group {
        self.group
    }

    /// Open the Settings on `group` (the last one when `None`).
    pub fn open(&mut self, group: Option<Group>) {
        self.open = true;
        if let Some(group) = group {
            self.group = group;
        }
    }

    /// Give the main area back. The group and the pick stay for next time.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Show another group.
    pub fn select_group(&mut self, group: Group) {
        self.group = group;
    }

    /// Pick the helper at `index` of [`SettingsState::helper_list`]; a place
    /// that is not there is ignored. Returns whether it picked.
    pub fn pick_helper(&mut self, index: usize) -> bool {
        match self.helper_list().get(index) {
            Some(helper) => {
                self.picked = Some((index, helper.name.clone()));
                true
            }
            None => false,
        }
    }

    /// The helpers, when they were read.
    pub fn helper_list(&self) -> &[Helper] {
        self.helpers.ready().map_or(&[], Vec::as_slice)
    }

    /// The place of the helper the page shows: the one picked, else the first.
    pub fn picked_helper(&self) -> Option<usize> {
        let list = self.helper_list();
        if list.is_empty() {
            return None;
        }
        let at = self.picked.as_ref().and_then(|(at, name)| {
            if list.get(*at).is_some_and(|h| &h.name == name) {
                Some(*at)
            } else {
                list.iter().position(|h| &h.name == name)
            }
        });
        Some(at.unwrap_or(0))
    }

    /// Helpers the answer had that the page has no room for.
    pub fn helpers_cut(&self) -> usize {
        self.helpers_cut
    }

    /// What `GET /info` said.
    pub fn serve(&self) -> &Read<ServeFacts> {
        &self.serve
    }

    /// What `GET /models` said.
    pub fn models(&self) -> &Read<ModelFacts> {
        &self.models
    }

    /// What `GET /profiles` said.
    pub fn helpers(&self) -> &Read<Vec<Helper>> {
        &self.helpers
    }

    /// A read of the routes is out now.
    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// Replace what the serve said with a fresh read. The group, the pick and
    /// whether the pages are open are the window's and stay. Every text is
    /// cleaned and cut here, and a credential-looking value is hidden
    /// (`Shown`), so nothing a view draws is raw.
    pub fn adopt(&mut self, feed: &SettingsFeed) {
        self.serve = map(&feed.serve, ServeFacts::of);
        self.models = map(&feed.models, ModelFacts::of);
        self.helpers = map(&feed.helpers, |rows| {
            rows.iter().take(MAX_HELPERS).map(Helper::of).collect()
        });
        self.helpers_cut = feed
            .helpers
            .ready()
            .map_or(0, |rows| rows.len().saturating_sub(MAX_HELPERS))
            + feed.helpers_left_out;
        self.reading = feed.reading;
    }
}

fn map<A, B>(read: &Read<A>, f: impl FnOnce(&A) -> B) -> Read<B> {
    match read {
        Read::Unread => Read::Unread,
        Read::Ready(v) => Read::Ready(f(v)),
        Read::NotOffered => Read::NotOffered,
        Read::Failed => Read::Failed,
    }
}
