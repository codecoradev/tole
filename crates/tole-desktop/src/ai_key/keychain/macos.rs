//! The login keychain of macOS, through `security-framework`.

use security_framework::base::Error;
use security_framework::passwords::{
    delete_generic_password, generic_password, set_generic_password, PasswordOptions,
};
use tole_desktop_model::{CredentialRef, CredentialStore, Secret, StoreError};

/// The service name of every entry, shown in Keychain Access.
const SERVICE: &str = "tole-desktop";
/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

#[derive(Debug, Default, Clone, Copy)]
pub struct MacKeychain;

/// The system's own code and message (no secret is ever part of either).
fn failed(e: &Error) -> StoreError {
    StoreError(format!(
        "the keychain refused: {} (code {})",
        e.message().unwrap_or_default(),
        e.code()
    ))
}

impl CredentialStore for MacKeychain {
    fn put(&mut self, reference: &CredentialRef, secret: &Secret) -> Result<(), StoreError> {
        set_generic_password(SERVICE, reference.as_str(), secret.expose().as_bytes())
            .map_err(|e| failed(&e))
    }

    fn get(&self, reference: &CredentialRef) -> Result<Option<Secret>, StoreError> {
        match generic_password(PasswordOptions::new_generic_password(
            SERVICE,
            reference.as_str(),
        )) {
            // The error of a failed decode holds the bytes: it is dropped.
            Ok(bytes) => String::from_utf8(bytes)
                .map(|text| Some(Secret::new(text)))
                .map_err(|_| StoreError("the keychain entry is not text".into())),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(failed(&e)),
        }
    }

    fn delete(&mut self, reference: &CredentialRef) -> Result<(), StoreError> {
        match delete_generic_password(SERVICE, reference.as_str()) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(failed(&e)),
        }
    }
}
