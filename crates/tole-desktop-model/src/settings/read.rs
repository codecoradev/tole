//! What the serve said, before the model cleans it: the raw side of the
//! Settings pages. The adapter in `tole-desktop` fills these from the typed
//! client (`GET /info`, `GET /models`, `GET /profiles`); the model's
//! [`SettingsState::adopt`](super::SettingsState::adopt) is the only reader,
//! and nothing here is drawn.

/// How one route's read stands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Read<T> {
    /// Nothing was asked yet (no serve is ready): not a zero, not an empty list.
    #[default]
    Unread,
    /// The serve answered.
    Ready(T),
    /// The serve answered `404`: it is older than the route and has no such
    /// list (said apart from a failure, so nobody retries what cannot work).
    NotOffered,
    /// The call failed. The page says so in its own words, never the serve's.
    Failed,
}

impl<T> Read<T> {
    /// The answer, if there is one.
    pub fn ready(&self) -> Option<&T> {
        match self {
            Read::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// `GET /info`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawServe {
    pub version: String,
    pub protocol_version: u32,
    /// What the token this window sent may do (`full`, `read-only`; `None`
    /// from a serve that does not say, which has no read-only tokens either).
    pub scope: Option<String>,
    pub features: Vec<String>,
}

/// `GET /models`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawModels {
    pub models: Vec<String>,
    pub default: Option<String>,
}

/// One row of `GET /profiles`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawHelper {
    pub name: String,
    /// The first line of the persona file, at most 200 characters.
    pub persona: Option<String>,
    pub persona_chars: Option<u64>,
    /// The tiers the profile sets (`light`, `standard`, `heavy`, `advisor`) and
    /// a `default` entry that names the default tier, in the order the serve
    /// gave them. Only entries whose value is text are here.
    pub models: Vec<(String, String)>,
    pub memory_room: Option<String>,
    /// The profile's own allow patterns.
    pub may_use: Vec<String>,
    /// What a session opened with it is allowed without asking.
    pub session_allow: Vec<String>,
    /// Allow patterns the app left out to bound its memory (it hands over at
    /// most [`MAX_ITEMS`](super::MAX_ITEMS)); counted into "and N more".
    pub allow_left_out: usize,
    /// A profile that could not be loaded is a row with only this.
    pub error: Option<String>,
}

/// The three reads and whether a read is out now: the Settings pages' input.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsFeed {
    pub serve: Read<RawServe>,
    pub models: Read<RawModels>,
    pub helpers: Read<Vec<RawHelper>>,
    /// Profile rows the app left out to bound its memory (it hands over at most
    /// [`MAX_HELPERS`](super::MAX_HELPERS)); counted into "and N more".
    pub helpers_left_out: usize,
    /// A read of the routes is out; what is shown is from the one before.
    pub reading: bool,
}
