//! What the window knows about the owner's key, and how it learns more.
//!
//! [`AiSetup`] is a state and [`AiSetup::apply`] the only way it moves. The
//! states are claims the window makes to the owner, so each one has a single
//! way in:
//!
//! | state | the window may say | comes from |
//! |---|---|---|
//! | `NotSet` | no key is saved | the keychain holds none, or it was removed |
//! | `Saved` | a key is saved; nothing shows it is in use or works | a key found or saved |
//! | `Checking` | the window is finding out | a check began over a saved key |
//! | `Unknown` | the serve uses the key; whether the service accepts it is not known | a check that reached the serve and no provider fact |
//! | `Works` | the service accepted the key | [`ProviderFact::Accepted`], nothing else |
//! | `Refused` | the service turned the key down | an HTTP 401 or 403 the provider answered |
//! | `Unreachable` | the service could not be reached | a failed connection, reported as a fact |
//!
//! No text, from the serve or from a service, moves a state: a prose answer
//! cannot be a [`ProviderFact`].

/// How far the owner's key is known to be in place and working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiSetup {
    NotSet,
    Saved,
    Checking,
    Works,
    Refused,
    Unreachable,
    Unknown,
}

/// A fact about a call to the AI service, as a value. The serve reports none
/// today, so nothing builds one yet (the one function that will is the
/// desktop's `provider_fact`); the mapping from it to a state is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderFact {
    /// The service answered a call with success.
    Accepted,
    /// The service answered with this HTTP status.
    HttpStatus(u16),
    /// There was no HTTP answer: the connection failed.
    NoAnswer,
}

/// The state a [`ProviderFact`] gives. Only a refusal the service itself made
/// (401, 403) is `Refused`; a status that does not say whether the key is
/// good (a rate limit, a server error, a redirect, a missing model) is
/// `Unknown`, never a guess in either direction.
pub fn setup_from_fact(fact: ProviderFact) -> AiSetup {
    match fact {
        ProviderFact::Accepted => AiSetup::Works,
        ProviderFact::HttpStatus(401 | 403) => AiSetup::Refused,
        ProviderFact::HttpStatus(_) => AiSetup::Unknown,
        ProviderFact::NoAnswer => AiSetup::Unreachable,
    }
}

/// What happened, for [`AiSetup::apply`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiEvent {
    /// The keychain was read and holds a usable key (and its service).
    Found,
    /// The keychain was read and holds none.
    NothingFound,
    /// A key was saved.
    Saved,
    /// The key was removed.
    Removed,
    /// A check began: the serve is being restarted with the key.
    CheckStarted,
    /// The serve answered and is using the key; no provider fact came with it.
    ServeUsesKey,
    /// The check could not show the serve uses the key (it did not restart,
    /// did not answer, or does not use the saved one).
    CheckFailed,
    /// The service answered, or did not.
    Provider(ProviderFact),
}

impl AiSetup {
    /// The state after `event`. Without a saved key only the events about the
    /// keychain move it, and a new or removed key forgets everything learned
    /// about the old one.
    pub fn apply(self, event: AiEvent) -> AiSetup {
        use AiEvent::*;
        match (self, event) {
            (_, NothingFound | Removed) => AiSetup::NotSet,
            (_, Found | Saved) => AiSetup::Saved,
            // Nothing is saved: no check, no serve and no service has
            // anything to say about a key.
            (AiSetup::NotSet, _) => AiSetup::NotSet,
            (_, CheckStarted) => AiSetup::Checking,
            (AiSetup::Checking, ServeUsesKey) => AiSetup::Unknown,
            (AiSetup::Checking, CheckFailed) => AiSetup::Saved,
            (state, ServeUsesKey | CheckFailed) => state,
            (_, Provider(fact)) => setup_from_fact(fact),
        }
    }

    /// Whether a key is saved (in any state but `NotSet`).
    pub fn has_key(self) -> bool {
        self != AiSetup::NotSet
    }
}
