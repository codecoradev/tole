//! The keychain side and the save, check and remove flow, over an in-memory
//! keychain and a scripted serve.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tole_client::Models;
use tole_desktop_model::{
    bind_key, clean_key, key_ref, AiService, AiSetup, CredentialRef, CredentialStore, Secret,
    StoreError,
};

use super::flow::ServeHost;
use super::keychain::{NoKeychain, NO_KEYCHAIN_CODE};
use super::{AiKey, AiKeyError};
use crate::supervisor::{ProviderEnv, StopError};

pub(super) const KEY: &str = "sk-test-Zx9Qw7Er5Ty3Ui1Op";

/// A keychain the test can look into, and make fail on a name.
#[derive(Clone, Default)]
pub(super) struct Shared {
    pub items: Arc<Mutex<HashMap<String, String>>>,
    pub fail_put: Arc<Mutex<Vec<String>>>,
    pub fail_delete: Arc<Mutex<Vec<String>>>,
    /// Every read fails while set.
    pub fail_get: Arc<Mutex<bool>>,
    /// How many reads were made.
    pub gets: Arc<AtomicUsize>,
}

impl Shared {
    pub fn has(&self, r: &CredentialRef) -> bool {
        self.items.lock().unwrap().contains_key(r.as_str())
    }
    pub fn text(&self, r: &CredentialRef) -> Option<String> {
        self.items.lock().unwrap().get(r.as_str()).cloned()
    }
}

impl CredentialStore for Shared {
    fn put(&mut self, r: &CredentialRef, s: &Secret) -> Result<(), StoreError> {
        if self
            .fail_put
            .lock()
            .unwrap()
            .iter()
            .any(|f| f == r.as_str())
        {
            return Err(StoreError("the keychain is locked".into()));
        }
        self.items
            .lock()
            .unwrap()
            .insert(r.as_str().into(), s.expose().into());
        Ok(())
    }
    fn get(&self, r: &CredentialRef) -> Result<Option<Secret>, StoreError> {
        self.gets.fetch_add(1, Ordering::SeqCst);
        if *self.fail_get.lock().unwrap() {
            return Err(StoreError("the keychain is locked".into()));
        }
        Ok(self.items.lock().unwrap().get(r.as_str()).map(Secret::new))
    }
    fn delete(&mut self, r: &CredentialRef) -> Result<(), StoreError> {
        if self
            .fail_delete
            .lock()
            .unwrap()
            .iter()
            .any(|f| f == r.as_str())
        {
            return Err(StoreError("the keychain is locked".into()));
        }
        self.items.lock().unwrap().remove(r.as_str());
        Ok(())
    }
}

pub(super) fn openrouter() -> AiService {
    AiService::OpenRouter
}

pub(super) fn key() -> Secret {
    clean_key(KEY).unwrap()
}

/// A scripted serve: what it was told to run with, and what it answers.
#[derive(Default)]
pub(super) struct Host {
    pub started_with: Mutex<Vec<Option<Arc<ProviderEnv>>>>,
    pub refuse_restart: Mutex<bool>,
    pub models: Mutex<Option<Models>>,
}

impl ServeHost for Host {
    fn set_provider(&self, p: Option<Arc<ProviderEnv>>) -> Result<(), StopError> {
        self.started_with.lock().unwrap().push(p);
        if *self.refuse_restart.lock().unwrap() {
            Err(StopError::StillRunning)
        } else {
            Ok(())
        }
    }
    fn models(&self) -> Option<Models> {
        self.models.lock().unwrap().clone()
    }
}

impl Host {
    /// A serve whose default model is `default`.
    pub fn answering(default: Option<&str>) -> Host {
        let host = Host::default();
        *host.models.lock().unwrap() = Some(Models {
            models: default.map(str::to_owned).into_iter().collect(),
            default: default.map(str::to_owned),
        });
        host
    }
    pub fn calls(&self) -> usize {
        self.started_with.lock().unwrap().len()
    }
}

fn fresh() -> (AiKey, Shared) {
    let store = Shared::default();
    (AiKey::new(store.clone()), store)
}

impl Shared {
    pub fn put_text(&self, r: &CredentialRef, text: &str) {
        self.items
            .lock()
            .unwrap()
            .insert(r.as_str().into(), text.into());
    }
    /// What a new desktop over this keychain would find.
    pub fn found(&self) -> Option<(AiService, String)> {
        let ai = AiKey::new(self.clone());
        let p = ai.load().ok()??;
        Some((ai.service()?, p.model().to_owned()))
    }
}

fn other_key() -> Secret {
    clean_key("sk-other-Aa1Bb2Cc3Dd4Ee5Ff6").unwrap()
}

#[test]
fn nothing_is_known_until_the_keychain_was_read_and_then_it_says_not_set() {
    let (ai, _) = fresh();
    assert_eq!(ai.setup(), None);
    assert!(ai.load().unwrap().is_none());
    assert_eq!(ai.setup(), Some(AiSetup::NotSet));
}

#[test]
fn a_saved_key_and_service_are_one_entry_and_come_back_in_a_new_session() {
    let (ai, store) = fresh();
    let p = ai.save(openrouter(), key()).unwrap();
    assert_eq!(p.model(), "openai/gpt-4o-mini");
    assert_eq!(p.base_url(), "https://openrouter.ai/api/v1");
    assert_eq!(ai.setup(), Some(AiSetup::Saved));
    assert_eq!(store.items.lock().unwrap().len(), 1, "one entry");
    assert_eq!(
        store.text(&key_ref()).as_deref(),
        Some(format!("openrouter\n{KEY}").as_str())
    );

    // The desktop starts again over the same keychain.
    let again = AiKey::new(store);
    let p = again.load().unwrap().expect("a usable key");
    assert_eq!(p.model(), "openai/gpt-4o-mini");
    assert_eq!(again.service(), Some(AiService::OpenRouter));
    assert_eq!(again.setup(), Some(AiSetup::Saved));
}

#[test]
fn a_failed_save_leaves_the_old_pair_complete_or_nothing_and_never_a_mix() {
    // Nothing saved: a failed save leaves nothing, held and kept.
    let (ai, store) = fresh();
    store
        .fail_put
        .lock()
        .unwrap()
        .push(key_ref().as_str().into());
    let err = ai.save(openrouter(), key()).unwrap_err();
    assert!(matches!(err, AiKeyError::Keychain(_)), "{err:?}");
    assert!(store.items.lock().unwrap().is_empty());
    assert_eq!(ai.setup(), None, "nothing changed");
    assert!(ai.provider().is_none());
    assert_eq!(store.found(), None);

    // A pair (A, X) saved: replacing it with (B, Y) fails, and a new desktop
    // still finds exactly (A, X), never (B, X) or (A, Y).
    let (ai, store) = fresh();
    let x = AiService::another("https://x.example.com/v1", Some("model-x")).unwrap();
    ai.save(x.clone(), key()).unwrap();
    let before = store.text(&key_ref());
    store
        .fail_put
        .lock()
        .unwrap()
        .push(key_ref().as_str().into());
    assert!(ai.save(openrouter(), other_key()).is_err());
    assert_eq!(store.text(&key_ref()), before, "the old entry is untouched");
    assert_eq!(store.found(), Some((x.clone(), "model-x".to_owned())));
    assert_eq!(ai.service(), Some(x), "and so is what is held");
    assert_eq!(ai.provider().unwrap().model(), "model-x");
    assert_eq!(ai.setup(), Some(AiSetup::Saved));
    // The new key reached nothing: the held environment still holds the old one.
    assert!(ai.provider().unwrap().scrub(KEY).contains("«key»"));

    // Once the keychain works, the replacement is the whole new pair.
    store.fail_put.lock().unwrap().clear();
    ai.save(openrouter(), other_key()).unwrap();
    assert_eq!(
        store.found(),
        Some((openrouter(), "openai/gpt-4o-mini".to_owned()))
    );
    assert_eq!(store.items.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_remove_changes_nothing_and_a_remove_takes_the_pair_out_whole() {
    let (ai, store) = fresh();
    ai.save(openrouter(), key()).unwrap();
    store
        .fail_delete
        .lock()
        .unwrap()
        .push(key_ref().as_str().into());
    assert!(ai.remove().is_err());
    assert!(store.has(&key_ref()), "still there");
    assert_eq!(store.found().map(|f| f.0), Some(openrouter()), "whole");
    assert_eq!(ai.setup(), Some(AiSetup::Saved), "and still said to be");
    assert!(ai.provider().is_some() && ai.service().is_some());

    store.fail_delete.lock().unwrap().clear();
    ai.remove().unwrap();
    assert!(store.items.lock().unwrap().is_empty());
    assert_eq!(ai.setup(), Some(AiSetup::NotSet));
    assert!(ai.provider().is_none() && ai.service().is_none());
    // Nothing to remove is not an error.
    ai.remove().unwrap();
}

#[test]
fn an_entry_that_is_not_a_usable_pair_is_not_used_and_is_left_alone() {
    let key_alone = KEY.to_owned();
    let cases = [
        key_alone,                                         // the key with no service
        "elsewhere\nsk-test-Zx9Qw7Er5Ty3Ui1Op".to_owned(), // a service that is none
        "another http://example.com\nsk-test-Zx9Qw7Er5Ty3Ui1Op".to_owned(), // plain http
        "openai\na".to_owned(),                            // a key of one character
        "openai\nsk-test\u{0}Zx9Qw7Er5Ty3Ui1Op".to_owned(), // a NUL in the key
        "openai\nsk-test Zx9Qw7Er5Ty3Ui1Op".to_owned(),    // a space in the key
        format!("openai\n{}", "k".repeat(100_000)),        // a huge key
    ];
    for entry in cases {
        let (ai, store) = fresh();
        store.put_text(&key_ref(), &entry);
        assert!(
            ai.load().unwrap().is_none(),
            "{:?}",
            &entry[..entry.len().min(40)]
        );
        assert_eq!(ai.setup(), Some(AiSetup::NotSet));
        assert!(ai.provider().is_none() && ai.service().is_none());
        assert!(store.has(&key_ref()), "the owner's entry is not deleted");
    }
}

#[test]
fn a_stored_key_is_cleaned_like_a_typed_one_before_it_is_used() {
    // A line break after the key (a paste into the keychain app) is dropped,
    // so what the serve gets and what the scrub looks for is the key itself.
    let (ai, store) = fresh();
    store.put_text(&key_ref(), &format!("openai\n{KEY}\n"));
    let p = ai.load().unwrap().expect("usable");
    assert_eq!(p.scrub(&format!("a {KEY} b")), "a «key» b");
}

#[test]
fn a_failed_read_forgets_what_an_earlier_read_found_and_a_read_makes_one_request() {
    let (ai, store) = fresh();
    ai.save(openrouter(), key()).unwrap();
    store.gets.store(0, Ordering::SeqCst);
    ai.load().unwrap();
    assert_eq!(store.gets.load(Ordering::SeqCst), 1, "one entry, one read");
    assert!(ai.provider().is_some());

    // The keychain is locked at the next launch: the window must not keep
    // saying what it knew, and the serve is started without a key.
    *store.fail_get.lock().unwrap() = true;
    assert!(ai.load().is_err());
    assert_eq!(ai.setup(), None, "unknown, not saved and not unset");
    assert!(ai.provider().is_none() && ai.service().is_none());
}

#[test]
fn a_computer_with_no_keychain_keeps_nothing_and_says_so() {
    let ai = AiKey::new(NoKeychain);
    assert_eq!(
        ai.save(openrouter(), key()).unwrap_err(),
        AiKeyError::NoKeychain
    );
    assert_eq!(ai.load().unwrap_err(), AiKeyError::NoKeychain);
    assert_eq!(ai.setup(), None, "it cannot be known, so it is not said");
    // Nor does a remove claim that nothing is there.
    assert_eq!(ai.remove().unwrap_err(), AiKeyError::NoKeychain);
    assert_eq!(ai.setup(), None);
    assert!(ai.provider().is_none());
    assert_eq!(
        AiKeyError::NoKeychain.words(),
        tole_desktop_model::strings::ai::NO_KEYCHAIN
    );
    assert_eq!(
        AiKeyError::from(StoreError(NO_KEYCHAIN_CODE.into())),
        AiKeyError::NoKeychain
    );
}

#[test]
fn the_entry_is_what_bind_key_makes() {
    let (ai, store) = fresh();
    ai.save(openrouter(), key()).unwrap();
    assert_eq!(
        store.text(&key_ref()).unwrap(),
        bind_key(&openrouter(), &key()).expose()
    );
}
