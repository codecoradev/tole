//! Words of "Connect your AI" (board S1, issue #1037): the three services, what
//! the window says of a key, and why an address or a key was not taken. Plain
//! words, no jargon; a draft like the rest of [`crate::strings`]. Every text is
//! fixed: nothing a serve, a service or the owner typed is put into one, so a
//! key cannot reach the screen through them.

use crate::ai::{AddressError, AiSetup, KeyError, ModelError, ServiceError};
use crate::ai::{MAX_ADDRESS_CHARS, MAX_KEY_CHARS, MAX_MODEL_CHARS, MIN_KEY_CHARS};

pub const SECTION_TITLE: &str = "Connect your AI";
pub const SECTION_LINE: &str =
    "Tole thinks with an AI service. Choose yours and paste the key you got from them.";
pub const SERVICE_LABEL: &str = "AI service";
pub const KEY_LABEL: &str = "Your key";
pub const ADDRESS_LABEL: &str = "Its address";
pub const MODEL_LABEL: &str = "Model name (optional)";

pub const SERVICE_OPENAI: &str = "OpenAI";
pub const SERVICE_OPENAI_NOTE: &str = "The most common choice";
pub const SERVICE_OPENROUTER: &str = "OpenRouter";
pub const SERVICE_OPENROUTER_NOTE: &str = "One key for many AI models";
pub const SERVICE_ANOTHER: &str = "Another service";
pub const SERVICE_ANOTHER_NOTE: &str = "Advanced: you type its address yourself";

/// Said beside the key field once a key is saved.
pub const KEYCHAIN_NOTE: &str =
    "Saved in your computer's keychain. Tole never writes it to a file of its own.";
pub const CHECK_BUTTON: &str = "Check my key";
pub const REMOVE_BUTTON: &str = "Remove my key";
pub const FIND_KEY_LINK: &str = "Where do I find my key?";

/// The state of the key in words, so it is never colour alone.
pub fn setup_label(setup: AiSetup) -> &'static str {
    match setup {
        AiSetup::NotSet => "No key saved",
        AiSetup::Saved => "Key saved",
        AiSetup::Checking => "Checking the key",
        AiSetup::Works => "The key works",
        AiSetup::Refused => "The key was turned down",
        AiSetup::Unreachable => "The service could not be reached",
        AiSetup::Unknown => "Not known yet",
    }
}

/// What the state means and what to do, in a sentence or two.
pub fn setup_note(setup: AiSetup) -> &'static str {
    match setup {
        AiSetup::NotSet => "No usable key is saved in your computer's keychain yet.",
        AiSetup::Saved => "A key is saved. Nothing shows yet whether the AI service accepts it.",
        AiSetup::Checking => "Restarting Tole with your key. This takes a moment.",
        AiSetup::Works => "The AI service accepted your key.",
        AiSetup::Refused => {
            "The AI service did not accept this key. Check that you pasted all of it and that it is for this service."
        }
        AiSetup::Unreachable => {
            "Tole could not reach the AI service. Check your internet connection and the address."
        }
        AiSetup::Unknown => {
            "Tole was started with your key, but it cannot tell whether the AI service accepts it. If a task fails, check that the key is right."
        }
    }
}

pub fn key_error(error: KeyError) -> String {
    match error {
        KeyError::Empty => "Paste your key first.".to_owned(),
        KeyError::TooShort => {
            format!("That is too short to be a key: a key has at least {MIN_KEY_CHARS} characters.")
        }
        KeyError::TooLong => {
            format!("That is too long to be a key: a key has at most {MAX_KEY_CHARS} characters.")
        }
        KeyError::Characters => {
            "A key is letters, numbers and a few symbols with no spaces. Check what you pasted."
                .to_owned()
        }
    }
}

pub fn service_error(error: ServiceError) -> String {
    match error {
        ServiceError::Address(e) => address_error(e),
        ServiceError::Model(ModelError::TooLong) => {
            format!("That model name is too long: at most {MAX_MODEL_CHARS} characters.")
        }
        ServiceError::Model(ModelError::Characters) => {
            "A model name has no spaces and only plain letters, numbers and symbols.".to_owned()
        }
    }
}

pub fn address_error(error: AddressError) -> String {
    match error {
        AddressError::Empty => "Type the address of the service first.".to_owned(),
        AddressError::TooLong => {
            format!("That address is too long: at most {MAX_ADDRESS_CHARS} characters.")
        }
        AddressError::Characters => {
            "An address has no spaces and only plain letters, numbers and symbols.".to_owned()
        }
        AddressError::Scheme => "The address must start with https://".to_owned(),
        AddressError::Userinfo => {
            "The address must not contain a name or a password. Put the key in the key field."
                .to_owned()
        }
        AddressError::NotSecure => {
            "The address must start with https://. Only a service on this computer may use http://."
                .to_owned()
        }
        AddressError::Shape => {
            "That does not look like the address of a service. It should look like https://example.com/v1"
                .to_owned()
        }
        AddressError::International => {
            "Addresses with letters from other alphabets (they contain xn--) are not accepted here, because they can look like a different site."
                .to_owned()
        }
    }
}

/// The keychain cannot be used at all on this computer.
pub const NO_KEYCHAIN: &str =
    "This computer has no keychain Tole can use, so the key cannot be kept here. Nothing was saved.";
/// The key was taken out of the keychain, but the running Tole could not be
/// restarted, so it may still be using the key it started with.
pub const KEY_STILL_IN_USE: &str =
    "Your key was removed from the keychain, but Tole could not restart, so it may still be using it. Quit Tole completely to be sure it is gone.";
/// The key is saved, but the running Tole could not be restarted with it.
pub const KEY_NOT_YET_IN_USE: &str =
    "Your key is saved, but Tole could not restart with it, so it may still be running with an older key. Quit Tole completely and open it again.";
/// The keychain answered with a failure (locked, refused, broken).
pub const KEYCHAIN_FAILED: &str =
    "The keychain did not let Tole save or read the key. Nothing was changed.";
