use super::*;
use crate::strings::ai as words;
use crate::{CredentialStore, Secret, StoreError};
use AiEvent::*;

const ALL_STATES: [AiSetup; 7] = [
    AiSetup::NotSet,
    AiSetup::Saved,
    AiSetup::Checking,
    AiSetup::Works,
    AiSetup::Refused,
    AiSetup::Unreachable,
    AiSetup::Unknown,
];

fn all_events() -> Vec<AiEvent> {
    let mut v = vec![
        Found,
        NothingFound,
        Saved,
        Removed,
        CheckStarted,
        ServeUsesKey,
        CheckFailed,
    ];
    for fact in [
        ProviderFact::Accepted,
        ProviderFact::HttpStatus(200),
        ProviderFact::HttpStatus(401),
        ProviderFact::HttpStatus(403),
        ProviderFact::HttpStatus(429),
        ProviderFact::HttpStatus(500),
        ProviderFact::NoAnswer,
    ] {
        v.push(Provider(fact));
    }
    v
}

#[test]
fn the_services_say_the_urls_and_models_of_the_readme() {
    assert_eq!(AiService::OpenAi.base_url(), "https://api.openai.com/v1");
    assert_eq!(AiService::OpenAi.model(), "gpt-4o-mini");
    assert_eq!(
        AiService::OpenRouter.base_url(),
        "https://openrouter.ai/api/v1"
    );
    assert_eq!(AiService::OpenRouter.model(), "openai/gpt-4o-mini");
}

#[test]
fn another_service_keeps_its_cleaned_address_and_its_model() {
    let s = AiService::another("  HTTPS://Api.Example.COM:8443/v1/  ", Some(" my-model ")).unwrap();
    assert_eq!(s.base_url(), "https://api.example.com:8443/v1");
    assert_eq!(s.model(), "my-model");
    let local = AiService::another("http://localhost:11434/v1", None).unwrap();
    assert_eq!(local.base_url(), "http://localhost:11434/v1");
    assert_eq!(local.model(), "gpt-4o-mini", "no model: the README's");
    let blank = AiService::another("https://x.example", Some("   ")).unwrap();
    assert_eq!(
        blank,
        AiService::another("https://x.example", None).unwrap()
    );
}

#[test]
fn every_choice_survives_being_kept_and_read_back() {
    for s in [
        AiService::OpenAi,
        AiService::OpenRouter,
        AiService::another("https://api.example.com/v1", None).unwrap(),
        AiService::another("http://127.0.0.1:8080", Some("llama3:8b")).unwrap(),
    ] {
        assert_eq!(
            AiService::from_choice(&s.to_choice()),
            Some(s.clone()),
            "{s:?}"
        );
    }
}

#[test]
fn a_kept_choice_that_was_changed_is_checked_like_a_typed_one() {
    for bad in [
        "",
        "OpenAI",
        "openai extra",
        "another",
        "another http://example.com",
        "another https://user:pw@example.com",
        "another https://example.com/v1 m extra",
        "another https://example.com?key=1",
        "elsewhere https://example.com",
    ] {
        assert_eq!(AiService::from_choice(bad), None, "{bad:?}");
    }
    let long = format!("another https://example.com/{}", "a".repeat(400));
    assert_eq!(AiService::from_choice(&long), None);
}

#[test]
fn a_key_is_trimmed_and_checked_and_its_text_is_never_in_the_error() {
    let k = clean_key("  sk-test-0123456789\n").unwrap();
    assert_eq!(k.expose(), "sk-test-0123456789");
    assert_eq!(clean_key("   ").err(), Some(KeyError::Empty));
    assert_eq!(clean_key("short").err(), Some(KeyError::TooShort));
    assert_eq!(clean_key(&"k".repeat(MAX_KEY_CHARS)).map(|_| ()), Ok(()));
    assert_eq!(
        clean_key(&"k".repeat(MAX_KEY_CHARS + 1)).err(),
        Some(KeyError::TooLong)
    );
    for bad in [
        "sk-test with space",
        "sk-test\u{0}0123456",
        "sk-t\u{e9}st-0123456",
        "sk-test\r\n-0123456",
    ] {
        assert_eq!(clean_key(bad).err(), Some(KeyError::Characters), "{bad:?}");
    }
}

#[test]
fn works_has_exactly_one_way_in_and_no_other_event_keeps_it() {
    for s in ALL_STATES {
        for e in all_events() {
            let next = s.apply(e);
            let by_fact = e == Provider(ProviderFact::Accepted) && s != AiSetup::NotSet;
            let kept = s == AiSetup::Works && matches!(e, ServeUsesKey | CheckFailed);
            assert_eq!(
                next == AiSetup::Works,
                by_fact || kept,
                "{s:?} + {e:?} -> {next:?}"
            );
        }
    }
}

#[test]
fn only_an_http_refusal_is_a_refusal_and_only_a_failed_connection_is_unreachable() {
    for status in 100..600u16 {
        let s = setup_from_fact(ProviderFact::HttpStatus(status));
        match status {
            401 | 403 => assert_eq!(s, AiSetup::Refused),
            _ => assert_eq!(s, AiSetup::Unknown, "{status}"),
        }
    }
    assert_eq!(
        setup_from_fact(ProviderFact::NoAnswer),
        AiSetup::Unreachable
    );
    assert_eq!(setup_from_fact(ProviderFact::Accepted), AiSetup::Works);
}

#[test]
fn without_a_key_nothing_but_the_keychain_moves_the_state() {
    for e in all_events() {
        let next = AiSetup::NotSet.apply(e);
        match e {
            Found | Saved => assert_eq!(next, AiSetup::Saved),
            _ => assert_eq!(next, AiSetup::NotSet, "{e:?}"),
        }
    }
}

#[test]
fn a_check_moves_saved_to_checking_and_then_to_unknown_or_back() {
    let s = AiSetup::Saved.apply(CheckStarted);
    assert_eq!(s, AiSetup::Checking);
    assert_eq!(s.apply(ServeUsesKey), AiSetup::Unknown);
    assert_eq!(s.apply(CheckFailed), AiSetup::Saved);
    // The serve using the key says nothing about the service.
    assert_eq!(AiSetup::Saved.apply(ServeUsesKey), AiSetup::Saved);
    // A new key forgets what was learned about the old one.
    for old in ALL_STATES {
        assert_eq!(old.apply(Saved), AiSetup::Saved);
        assert_eq!(old.apply(Removed), AiSetup::NotSet);
    }
}

#[test]
fn each_state_has_its_own_plain_words() {
    let labels: Vec<_> = ALL_STATES.iter().map(|s| words::setup_label(*s)).collect();
    let notes: Vec<_> = ALL_STATES.iter().map(|s| words::setup_note(*s)).collect();
    for list in [&labels, &notes] {
        for (i, a) in list.iter().enumerate() {
            assert!(!a.is_empty());
            assert!(
                list[i + 1..].iter().all(|b| a != b),
                "two share a text: {a}"
            );
        }
    }
    // Only the state that is known to work says it works.
    for s in ALL_STATES {
        let said = format!("{} {}", words::setup_label(s), words::setup_note(s));
        assert_eq!(
            said.to_lowercase().contains("key works"),
            s == AiSetup::Works,
            "{s:?}"
        );
    }
    // No jargon in the owner's words.
    for t in labels.iter().chain(notes.iter()) {
        for jargon in ["env", "token", "HTTP", "401", "API", "serve", "TOLE_"] {
            assert!(!t.contains(jargon), "{t}: {jargon}");
        }
    }
}

#[test]
fn every_refusal_of_an_address_or_a_key_has_a_distinct_text() {
    let mut texts: Vec<String> = [
        AddressError::Empty,
        AddressError::TooLong,
        AddressError::Characters,
        AddressError::Scheme,
        AddressError::Userinfo,
        AddressError::NotSecure,
        AddressError::Shape,
        AddressError::International,
    ]
    .into_iter()
    .map(words::address_error)
    .collect();
    texts.extend(
        [
            KeyError::Empty,
            KeyError::TooShort,
            KeyError::TooLong,
            KeyError::Characters,
        ]
        .into_iter()
        .map(words::key_error),
    );
    texts.extend(
        [ModelError::TooLong, ModelError::Characters]
            .into_iter()
            .map(|m| words::service_error(ServiceError::Model(m))),
    );
    for (i, a) in texts.iter().enumerate() {
        assert!(!a.is_empty());
        assert!(
            texts[i + 1..].iter().all(|b| a != b),
            "two share a text: {a}"
        );
    }
}

#[derive(Default)]
struct Memory(std::collections::HashMap<String, String>);

impl CredentialStore for Memory {
    fn put(&mut self, r: &crate::CredentialRef, s: &Secret) -> Result<(), StoreError> {
        self.0.insert(r.as_str().into(), s.expose().into());
        Ok(())
    }
    fn get(&self, r: &crate::CredentialRef) -> Result<Option<Secret>, StoreError> {
        Ok(self.0.get(r.as_str()).map(Secret::new))
    }
    fn delete(&mut self, r: &crate::CredentialRef) -> Result<(), StoreError> {
        self.0.remove(r.as_str());
        Ok(())
    }
}

#[test]
fn the_key_and_its_service_are_one_entry_in_a_store() {
    assert_eq!(key_ref().as_str(), "tole-desktop/ai/key");
    let mut store = Memory::default();
    let key = clean_key("sk-test-0123456789").unwrap();
    for service in [
        AiService::OpenAi,
        AiService::OpenRouter,
        AiService::another("https://api.example.com/v1", Some("m-1")).unwrap(),
        AiService::another("http://localhost:11434/v1", None).unwrap(),
    ] {
        store.put(&key_ref(), &bind_key(&service, &key)).unwrap();
        let entry = store.get(&key_ref()).unwrap().unwrap();
        let (back, key_back) = unbind_key(&entry).expect("what was bound comes back");
        assert_eq!(back, service);
        assert_eq!(key_back.expose(), key.expose());
    }
    assert_eq!(store.0.len(), 1, "one entry, whatever the service");
}

#[test]
fn an_entry_that_is_not_a_usable_pair_comes_back_as_nothing() {
    let ok = "openai\nsk-test-0123456789";
    assert!(unbind_key(&Secret::new(ok)).is_some());
    // A key pasted with a line break after it is taken without it.
    let (_, k) = unbind_key(&Secret::new(format!("{ok}\n"))).unwrap();
    assert_eq!(k.expose(), "sk-test-0123456789");
    let long_choice = format!(
        "another https://example.com/{}\nsk-test-0123456789",
        "a".repeat(400)
    );
    let bad = [
        "sk-test-0123456789".to_owned(), // a key alone: no service
        "openai".to_owned(),             // a service alone: no key
        "openai\n".to_owned(),           // an empty key
        "openai\nshort".to_owned(),      // too short to scrub safely
        "openai\nsk-test-\u{0}0123456789".to_owned(), // a NUL
        "openai\nsk-test 0123456789".to_owned(), // a space inside
        "openai\nsk-test-0123456789\nsecond".to_owned(), // a second line
        "ftp://x\nsk-test-0123456789".to_owned(), // a choice that is not one
        "another http://evil.example.com\nsk-test-0123456789".to_owned(), // plain http
        "openai\n".to_owned() + &"k".repeat(10_000_000),
        long_choice,
        String::new(),
    ];
    for entry in bad {
        assert!(
            unbind_key(&Secret::new(entry.clone())).is_none(),
            "{:?}",
            &entry[..entry.len().min(60)]
        );
    }
}

#[test]
fn no_note_promises_something_nothing_can_deliver() {
    // The serve reports no fact about the service today, so no text may say
    // the owner will be told, warned or notified of a refusal.
    for s in ALL_STATES {
        let note = words::setup_note(s).to_lowercase();
        for promise in [
            "will be told",
            "you will",
            "let you know",
            "notify",
            "warn you",
            "tell you",
            "we will",
            "tole will",
        ] {
            assert!(!note.contains(promise), "{s:?}: {note}");
        }
    }
    // What is said of the two states with no answer from the service is only
    // what is known: nothing shows it yet.
    assert!(words::setup_note(AiSetup::Unknown).contains("cannot tell"));
    assert!(words::setup_note(AiSetup::Saved).contains("Nothing shows yet"));
    assert!(!words::setup_note(AiSetup::Saved).contains("not tried"));
}
