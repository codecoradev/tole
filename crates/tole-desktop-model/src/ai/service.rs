//! The AI services the owner can pick, and the address rule for another one.

use crate::{Endpoint, EndpointError};

/// OpenAI's API (the README's example).
pub const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
/// The model the README's example uses with OpenAI.
pub const OPENAI_MODEL: &str = "gpt-4o-mini";
/// OpenRouter's OpenAI-compatible API.
pub const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
/// The same model as OpenRouter names it (`vendor/model`).
pub const OPENROUTER_MODEL: &str = "openai/gpt-4o-mini";

/// Longest address typed for another service.
pub const MAX_ADDRESS_CHARS: usize = 200;
/// Longest model name typed for another service.
pub const MAX_MODEL_CHARS: usize = 100;
/// The longest text of a saved choice: the two limits above and the word.
const MAX_CHOICE_CHARS: usize = MAX_ADDRESS_CHARS + MAX_MODEL_CHARS + 16;

/// Why an address was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    TooLong,
    /// A space, a control character, an invisible one or one that is not
    /// plain ASCII.
    Characters,
    /// Not `http://` or `https://`.
    Scheme,
    /// A `name:secret@` part: a key never goes in an address.
    Userinfo,
    /// Plain `http://` to a computer that is not this one.
    NotSecure,
    /// A query, a fragment, a bad port or host or path.
    Shape,
    /// A host with a label that starts `xn--`: another alphabet written in
    /// ASCII, which can look like a different site. The key is sent to
    /// whatever address is typed, so these are not taken (nothing else about
    /// the host is judged: a look-alike in plain letters is the owner's to
    /// read).
    International,
}

/// Why a model name was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    TooLong,
    Characters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceError {
    Address(AddressError),
    Model(ModelError),
}

/// The AI service Tole thinks with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiService {
    OpenAi,
    OpenRouter,
    /// A service the owner names by its address. `model` is the name that
    /// service knows; with none, [`OPENAI_MODEL`] is asked for, which a service
    /// that does not have it will turn down.
    Another {
        base_url: Endpoint,
        model: Option<String>,
    },
}

impl AiService {
    /// Another service, from what the owner typed. The address is `https://`,
    /// or `http://` only for this computer, has no `user:password@`, no query
    /// or fragment, is at most [`MAX_ADDRESS_CHARS`] of plain ASCII, and is
    /// kept in its cleaned form (lower-case host, no trailing slash).
    pub fn another(address: &str, model: Option<&str>) -> Result<AiService, ServiceError> {
        let model = match model.map(str::trim).filter(|m| !m.is_empty()) {
            None => None,
            Some(m) if m.len() > MAX_MODEL_CHARS => {
                return Err(ServiceError::Model(ModelError::TooLong))
            }
            Some(m) if !m.bytes().all(|b| b.is_ascii_graphic()) => {
                return Err(ServiceError::Model(ModelError::Characters))
            }
            Some(m) => Some(m.to_owned()),
        };
        let address = address.trim();
        if address.is_empty() {
            return Err(ServiceError::Address(AddressError::Empty));
        }
        if address.len() > MAX_ADDRESS_CHARS {
            return Err(ServiceError::Address(AddressError::TooLong));
        }
        if !address.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ServiceError::Address(AddressError::Characters));
        }
        let base_url = Endpoint::parse(address, false).map_err(|e| {
            ServiceError::Address(match e {
                EndpointError::Empty => AddressError::Empty,
                EndpointError::Scheme => AddressError::Scheme,
                EndpointError::CredentialInUrl => AddressError::Userinfo,
                EndpointError::PlainHttp { .. } => AddressError::NotSecure,
                _ => AddressError::Shape,
            })
        })?;
        if base_url.host().split('.').any(|l| l.starts_with("xn--")) {
            return Err(ServiceError::Address(AddressError::International));
        }
        Ok(AiService::Another { base_url, model })
    }

    /// The value of `TOLE_BASE_URL`.
    pub fn base_url(&self) -> String {
        match self {
            AiService::OpenAi => OPENAI_BASE_URL.to_owned(),
            AiService::OpenRouter => OPENROUTER_BASE_URL.to_owned(),
            AiService::Another { base_url, .. } => base_url.to_url(),
        }
    }

    /// The value of `TOLE_MODEL`.
    pub fn model(&self) -> &str {
        match self {
            AiService::OpenAi => OPENAI_MODEL,
            AiService::OpenRouter => OPENROUTER_MODEL,
            AiService::Another { model, .. } => model.as_deref().unwrap_or(OPENAI_MODEL),
        }
    }

    /// The choice as the text kept beside the key (not secret): `openai`,
    /// `openrouter`, or `another <address>` with ` <model>` after it.
    pub fn to_choice(&self) -> String {
        match self {
            AiService::OpenAi => "openai".to_owned(),
            AiService::OpenRouter => "openrouter".to_owned(),
            AiService::Another { base_url, model } => match model {
                Some(m) => format!("another {} {m}", base_url.to_url()),
                None => format!("another {}", base_url.to_url()),
            },
        }
    }

    /// The choice from the text [`to_choice`](Self::to_choice) made. What is
    /// kept can be changed by anything that can write the keychain, so the
    /// address and the model go through the same checks as typed ones; `None`
    /// for anything else.
    pub fn from_choice(text: &str) -> Option<AiService> {
        if text.len() > MAX_CHOICE_CHARS {
            return None;
        }
        let mut words = text.split(' ');
        match (words.next()?, words.next(), words.next(), words.next()) {
            ("openai", None, ..) => Some(AiService::OpenAi),
            ("openrouter", None, ..) => Some(AiService::OpenRouter),
            ("another", Some(address), model, None) => AiService::another(address, model).ok(),
            _ => None,
        }
    }
}
