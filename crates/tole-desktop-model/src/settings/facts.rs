//! The serve's answers as the pages show them: cleaned, cut, and with every
//! credential-looking value hidden. Built by `SettingsState::adopt`; nothing
//! of the raw side reaches a view.

use super::read::{RawHelper, RawModels, RawServe};
use super::redact::Shown;

/// The most helpers kept (the rest is counted, not drawn).
pub const MAX_HELPERS: usize = 100;
/// The most features, models, tiers and allow patterns kept per list.
pub const MAX_ITEMS: usize = 64;
/// The longest name of a helper.
pub const MAX_NAME_CHARS: usize = 64;
const MAX_VALUE_CHARS: usize = 80;
const MAX_PERSONA_CHARS: usize = 200;
const MAX_ERROR_CHARS: usize = 160;

/// What this window may do on the serve, from the token's scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Full,
    ReadOnly,
}

/// `GET /info`, cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeFacts {
    pub version: String,
    pub protocol: u32,
    pub access: Access,
    pub features: Vec<String>,
    /// Features past [`MAX_ITEMS`] that were left out.
    pub features_cut: usize,
}

impl ServeFacts {
    pub(super) fn of(raw: &RawServe) -> Self {
        // An unknown scope word is read-only (the wire's own rule); no scope
        // is a serve with no read-only tokens.
        let access = match raw.scope.as_deref().map(str::trim) {
            None | Some("full") => Access::Full,
            Some(_) => Access::ReadOnly,
        };
        ServeFacts {
            version: Shown::plain(&raw.version, 40),
            protocol: raw.protocol_version,
            access,
            features: raw
                .features
                .iter()
                .take(MAX_ITEMS)
                .map(|f| Shown::plain(f, 40))
                .filter(|f| !f.is_empty())
                .collect(),
            features_cut: raw.features.len().saturating_sub(MAX_ITEMS),
        }
    }
}

/// `GET /models`, cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFacts {
    pub count: usize,
    pub default: Option<Shown>,
}

impl ModelFacts {
    pub(super) fn of(raw: &RawModels) -> Self {
        ModelFacts {
            count: raw.models.len(),
            default: raw
                .default
                .as_deref()
                .map(|m| Shown::of(m, MAX_VALUE_CHARS))
                .filter(|m| m.text() != Some("")),
        }
    }
}

/// One helper (a profile of the user config), cleaned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Helper {
    pub name: String,
    /// The mark in the avatar circle: the first letter or digit of the name.
    pub initial: String,
    /// The first line of the persona.
    pub persona: Option<Shown>,
    pub persona_chars: Option<u64>,
    /// The model of its default tier; `None` is the service's own model.
    pub model: Option<Shown>,
    pub second_opinion: Option<Shown>,
    /// The tiers it sets, as the serve listed them.
    pub tiers: Vec<(String, Shown)>,
    pub memory_room: Option<Shown>,
    /// Allowed without asking, as the serve resolves it for a session.
    pub allowed: Vec<Shown>,
    pub allowed_cut: usize,
    /// Why it could not be loaded.
    pub error: Option<String>,
}

impl Helper {
    pub(super) fn of(raw: &RawHelper) -> Helper {
        let hidden_name = matches!(Shown::of(&raw.name, MAX_NAME_CHARS), Shown::Secret);
        let name = Shown::plain(&raw.name, MAX_NAME_CHARS);
        let tier = |t: &str| {
            raw.models
                .iter()
                .find(|(k, v)| k == t && !v.trim().is_empty())
                .map(|(k, v)| Shown::named(k, v, MAX_VALUE_CHARS))
        };
        let default_tier = raw
            .models
            .iter()
            .find(|(k, _)| k == "default")
            .map(|(_, v)| v.trim().to_owned());
        Helper {
            initial: if hidden_name {
                "?".to_owned()
            } else {
                initial_of(&name)
            },
            persona: raw
                .persona
                .as_deref()
                .map(|p| Shown::of(p, MAX_PERSONA_CHARS))
                .filter(|p| p.text() != Some("")),
            persona_chars: raw.persona_chars,
            model: default_tier.as_deref().and_then(tier),
            second_opinion: tier("advisor"),
            tiers: raw
                .models
                .iter()
                .filter(|(k, v)| k != "default" && !v.trim().is_empty())
                .take(MAX_ITEMS)
                .map(|(k, v)| (Shown::plain(k, 24), Shown::named(k, v, MAX_VALUE_CHARS)))
                .collect(),
            memory_room: raw
                .memory_room
                .as_deref()
                .map(|r| Shown::of(r, MAX_VALUE_CHARS))
                .filter(|r| r.text() != Some("")),
            allowed: raw
                .session_allow
                .iter()
                .take(MAX_ITEMS)
                .map(|a| Shown::of(a, MAX_VALUE_CHARS))
                .filter(|a| a.text() != Some(""))
                .collect(),
            allowed_cut: raw
                .session_allow
                .len()
                .saturating_sub(MAX_ITEMS)
                .saturating_add(raw.allow_left_out),
            error: raw
                .error
                .as_deref()
                .map(|e| Shown::plain(e, MAX_ERROR_CHARS)),
            name,
        }
    }

    /// The name to draw: "Unnamed helper" when nothing printable is left.
    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            crate::strings::settings::HELPER_UNNAMED
        } else {
            &self.name
        }
    }
}

fn initial_of(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}
