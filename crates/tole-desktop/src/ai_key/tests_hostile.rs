//! What the key must never be mistaken for, and where it must never appear.

use tole_client::Models;
use tole_desktop_model::{AiSetup, ProviderFact};

use tole_desktop_model::key_ref;

use super::flow::{check, connect, provider_fact};
use super::keychain::NoKeychain;
use super::tests::{key, openrouter, Host, Shared, KEY};
use super::{AiKey, AiKeyError};

fn no_key_text(shown: &str) {
    assert!(!shown.contains(KEY) && !shown.contains("Zx9Q"), "{shown}");
}

#[test]
fn nothing_the_key_touches_prints_it() {
    let store = Shared::default();
    let ai = AiKey::new(store.clone());
    let p = ai.save(openrouter(), key()).unwrap();
    no_key_text(&format!("{p:?} {p:#?}"));
    no_key_text(&format!("{:?}", ai.provider()));
    // The keychain's failures are the system's words, never the key.
    store
        .fail_put
        .lock()
        .unwrap()
        .push(key_ref().as_str().into());
    let err = AiKey::new(store).save(openrouter(), key()).unwrap_err();
    no_key_text(&format!("{err} {err:?} {}", err.words()));
    assert!(matches!(err, AiKeyError::Keychain(_)));
    let none = AiKey::new(NoKeychain)
        .save(openrouter(), key())
        .unwrap_err();
    no_key_text(&format!("{none} {none:?}"));
}

/// The one place a state of the key could be taken from the serve's words.
#[test]
fn a_serve_that_says_the_key_works_in_words_changes_nothing() {
    let sayings = [
        "The key works",
        "200 OK",
        "authorized",
        "key accepted by the service",
        "{\"status\":\"ok\",\"valid\":true}",
        "Works",
    ];
    for saying in sayings {
        let host = Host::answering(Some("openai/gpt-4o-mini"));
        host.models
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .models
            .push(saying.into());
        let ai = AiKey::new(Shared::default());
        let setup = connect(&ai, &host, openrouter(), key()).unwrap();
        assert_eq!(setup, AiSetup::Unknown, "{saying}");
        assert_ne!(ai.setup(), Some(AiSetup::Works));
    }
    // The model name the serve calls its default is not a fact either.
    let host = Host::answering(Some("openai/gpt-4o-mini"));
    host.models.lock().unwrap().as_mut().unwrap().default = Some("The key works".into());
    let ai = AiKey::new(Shared::default());
    assert_eq!(
        connect(&ai, &host, openrouter(), key()).unwrap(),
        AiSetup::Saved
    );
    assert_eq!(check(&ai, &host), Some(AiSetup::Saved));
}

#[test]
fn no_read_of_the_serve_is_a_fact_about_the_service_today() {
    let reads = [
        Models {
            models: vec![],
            default: None,
        },
        Models {
            models: vec!["401".into(), "403".into()],
            default: Some("401".into()),
        },
        Models {
            models: vec!["unauthorized".into()],
            default: Some("Refused".into()),
        },
    ];
    for read in &reads {
        assert_eq!(provider_fact(read), None);
    }
    // Were one reported, the states follow it and nothing else.
    let ai = AiKey::new(Shared::default());
    ai.save(openrouter(), key()).unwrap();
    assert_eq!(
        ai.apply(tole_desktop_model::AiEvent::Provider(
            ProviderFact::HttpStatus(401)
        )),
        AiSetup::Refused
    );
}

/// The non-test Rust sources of the host: `crates/tole-desktop/src` and, when
/// this checkout has it, the Rune workspace `desktop/`. A file is left out only
/// when its parent declares it as a `#[cfg(test)] mod`; in any other file each
/// `#[cfg(test)]` item is left out. Comments are cut. Returns (path, code text).
fn host_sources() -> Vec<(std::path::PathBuf, String)> {
    use std::path::{Path, PathBuf};

    fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "target" {
                    rs_files(&path, out);
                }
            } else if name.ends_with(".rs") {
                out.push(path);
            }
        }
    }

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&manifest.join("src"), &mut files);
    rs_files(&manifest.join("../../desktop"), &mut files);

    // Files a parent declares as test modules.
    let mut test_files = std::collections::HashSet::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        let own_dir = if matches!(stem.as_str(), "mod" | "lib" | "main") {
            file.parent().unwrap().to_path_buf()
        } else {
            file.parent().unwrap().join(&stem)
        };
        let mut lines = text.lines().map(str::trim);
        while let Some(line) = lines.next() {
            if line != "#[cfg(test)]" {
                continue;
            }
            if let Some(rest) = lines.next() {
                let name = rest
                    .trim_start_matches("pub ")
                    .strip_prefix("mod ")
                    .and_then(|r| r.strip_suffix(';'));
                if let Some(name) = name {
                    test_files.insert(own_dir.join(format!("{name}.rs")));
                    test_files.insert(own_dir.join(name).join("mod.rs"));
                }
            }
        }
    }
    files
        .into_iter()
        .filter(|f| !test_files.contains(f))
        .map(|f| {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            // Drop each `#[cfg(test)]` item: the one line of `mod x;` or `use
            // ...;`, or everything to the `}` at the start of a line that
            // closes a top-level item (rustfmt puts it there).
            let mut kept = Vec::new();
            let mut lines = text.lines();
            while let Some(line) = lines.next() {
                if line.trim() != "#[cfg(test)]" {
                    kept.push(line);
                    continue;
                }
                if let Some(item) = lines.next() {
                    if !item.trim_end().ends_with(';') {
                        for rest in lines.by_ref() {
                            if rest == "}" {
                                break;
                            }
                        }
                    }
                }
            }
            let code = kept
                .into_iter()
                .map(|l| l.split("//").next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n");
            (f, code)
        })
        .collect()
}

/// `AiSetup` and `ProviderFact` are plain public enums, so the language cannot
/// keep a host from writing `AiSetup::Works`, or from building a fact and
/// feeding it to a reducer. What the model promises ("Works has one way in: a
/// provider fact that was accepted, born in `flow::provider_fact`") holds by
/// two things: `AiKey::apply` is private to `ai_key`, and this scan, which
/// fails when any non-test host source (a) names the working state or opens the
/// enum's names with a glob or an alias, or (b) names `ProviderFact`,
/// `AiEvent::Provider` or `setup_from_fact` outside `ai_key/flow.rs`, or (c)
/// builds a `ProviderFact` anywhere in `flow.rs` but in `provider_fact`.
#[test]
fn only_provider_fact_can_be_the_source_of_the_working_state() {
    let sources = host_sources();
    assert!(
        sources.len() > 20,
        "the scan found {} sources",
        sources.len()
    );
    let flow = std::path::Path::new("ai_key/flow.rs");
    let mut flow_code = None;
    for (file, code) in &sources {
        let is_flow = file.ends_with(flow);
        for (n, line) in code.lines().enumerate() {
            let at = format!("{}:{}", file.display(), n + 1);
            for banned in ["AiSetup::Works", "AiSetup::*", "AiSetup as ", "AiEvent::*"] {
                assert!(!line.contains(banned), "{at} has `{banned}`");
            }
            for flow_only in ["ProviderFact", "AiEvent::Provider", "setup_from_fact"] {
                assert!(
                    is_flow || !line.contains(flow_only),
                    "{at} has `{flow_only}`: only ai_key/flow.rs may"
                );
            }
        }
        if is_flow {
            flow_code = Some(code.clone());
        }
    }
    // In flow.rs a fact is built in `provider_fact` and nowhere else, and it
    // is handed to the reducer once, from `check_locked`.
    let flow_code = flow_code.expect("flow.rs was scanned");
    let start = flow_code
        .find("pub fn provider_fact")
        .expect("provider_fact");
    let end = start + flow_code[start..].find("\n}\n").expect("its end");
    let outside = format!("{}{}", &flow_code[..start], &flow_code[end..]);
    assert!(
        !outside.contains("ProviderFact::") && !outside.contains("ProviderFact {"),
        "a ProviderFact is built outside provider_fact"
    );
    assert_eq!(flow_code.matches("AiEvent::Provider(").count(), 1);
}
