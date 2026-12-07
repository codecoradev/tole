//! The Settings pages (boards S9 Safety, S10 General and S16 Helpers, and the
//! Usage and Advanced groups), without a window (issue #1035).
//!
//! The desktop reads the serve and the serve has no route that writes its
//! configuration (changing config and profiles is a local, owner-only act:
//! docs/desktop-design.md section 0, `docs/faces.md`). So these pages are
//! honest about what they are:
//!
//! - **Read where there is a route.** `GET /info`, `GET /models` and
//!   `GET /profiles` are read ([`SettingsFeed`]); the helper list is the real
//!   `[profiles.<name>]` tables of the user config. A route that failed, was
//!   never asked or is not there on an older serve says so ([`Read`]), never a
//!   guess and never a zero.
//! - **No control that does nothing.** There is no draft, no "Save", no
//!   switch. A setting this window cannot change is drawn as a value with the
//!   words for where it is changed ([`view::Card`], `strings::settings`).
//! - **Nothing weakens safety.** The care levels are a picture of what is in
//!   force (Ask me first), the list of what Tole always asks is fixed, and the
//!   expiry is the serve's. An approval, an allow pattern or a sandbox is
//!   never a toggle (AGENTS.md section 6); the helper's allow patterns are
//!   shown read-only.
//! - **Hostile text everywhere.** Every value that came from the serve is
//!   cleaned and cut (`printable`) and a credential-looking one, or any value
//!   under a name that says it is one, is shown only as "set" ([`Shown`]).
//!
//! Plain data and reducers, no toolkit and no tole dependency; the Rune page
//! in `desktop/ui` draws it.

mod facts;
mod group;
mod read;
mod redact;
pub mod sample;
mod state;
mod stops;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_hostile;

pub use facts::{Access, Helper, ModelFacts, ServeFacts, MAX_HELPERS, MAX_ITEMS, MAX_NAME_CHARS};
pub use group::Group;
pub use read::{RawHelper, RawModels, RawServe, Read, SettingsFeed};
pub use redact::{is_secret_name, looks_secret, Shown};
pub use state::SettingsState;
pub use stops::SettingsStop;
pub use view::{Around, Card, Cell, HelperDetail, HelperEntry, HelpersBody, Mark, Row};
