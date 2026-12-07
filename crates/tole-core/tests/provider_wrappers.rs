//! A `Provider` that wraps another must hand on every `last_*` read. The reads
//! have defaults, so one that is forgotten compiles and silently reports
//! nothing (a failure's cause then reads as `unknown`). `forward_provider_reads!`
//! is the one list of them; these tests keep it complete and keep every wrapper
//! of this workspace on it (or on a hand-written `last_failure_kind`).

use serde_json::json;
use std::path::{Path, PathBuf};
use tole_core::entry::Entry;
use tole_core::provider::failure::FailureKind;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};

const PROVIDER_MOD: &str = include_str!("../src/provider/mod.rs");

/// The text between the first `{` at or after `from` and its matching `}`.
fn braced(text: &str, from: usize) -> &str {
    let open = from + text[from..].find('{').expect("an opening brace");
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &text[open..open + i + 1];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces");
}

fn last_methods(block: &str) -> Vec<String> {
    block
        .split("fn last_")
        .skip(1)
        .map(|rest| {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            format!("last_{name}")
        })
        .collect()
}

#[test]
fn the_forwarding_macro_names_every_read_of_the_trait() {
    let trait_block = braced(
        PROVIDER_MOD,
        PROVIDER_MOD.find("pub trait Provider").unwrap(),
    );
    let macro_block = braced(
        PROVIDER_MOD,
        PROVIDER_MOD
            .find("macro_rules! forward_provider_reads")
            .unwrap(),
    );
    let reads = last_methods(trait_block);
    assert!(reads.len() >= 7, "found the trait's reads: {reads:?}");
    for r in &reads {
        assert!(
            last_methods(macro_block).contains(r),
            "forward_provider_reads! lacks {r}: add it, or a wrapper drops it"
        );
    }
}

/// The `impl ... Provider for ...` blocks of `text` that read another
/// provider's `last_usage()` (a wrapper) and neither use the macro nor
/// forward `last_failure_kind`: the names of the offending impl lines.
fn wrappers_that_drop_the_kind(text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let mut at = 0;
    while let Some(i) = text[at..].find("Provider for ") {
        let start = at + i;
        let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
        let line = text[line_start..].lines().next().unwrap_or("");
        at = start + 1;
        if !line.trim_start().starts_with("impl") {
            continue;
        }
        let block = braced(text, start);
        let delegates = block.contains(".last_usage()");
        if delegates
            && !block.contains("forward_provider_reads!")
            && !block.contains("fn last_failure_kind")
        {
            bad.push(line.trim().to_string());
        }
    }
    bad
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn the_scan_finds_a_wrapper_that_forgets_the_kind() {
    let forgetful = "impl Provider for W {\n fn last_usage(&self) -> Option<V> { self.inner.last_usage() }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(forgetful).len(), 1);
    let forwards = "impl Provider for W {\n fn last_usage(&self) -> Option<V> { self.inner.last_usage() }\n fn last_failure_kind(&self) -> Option<K> { self.inner.last_failure_kind() }\n}\n";
    assert!(wrappers_that_drop_the_kind(forwards).is_empty());
    let uses_macro = "impl Provider for W {\n forward_provider_reads!(self => self.inner);\n}\n";
    assert!(wrappers_that_drop_the_kind(uses_macro).is_empty());
    // A provider of its own (a mock) reads nothing from another one.
    let own = "impl Provider for M {\n fn last_usage(&self) -> Option<V> { None }\n}\n";
    assert!(wrappers_that_drop_the_kind(own).is_empty());
}

#[test]
fn every_wrapper_of_the_workspace_hands_on_the_failure_kind() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 100, "scanned the workspace sources");
    let mut bad = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        for line in wrappers_that_drop_the_kind(&text) {
            bad.push(format!("{}: {line}", f.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "wrappers that drop last_failure_kind: {bad:#?}"
    );
}

/// Fails and reports something for every read.
struct Reporter;

impl Provider for Reporter {
    fn complete(&mut self, _: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        Err(ProviderError("rejected".into()))
    }
    fn last_usage(&self) -> Option<serde_json::Value> {
        Some(json!({"u": 1}))
    }
    fn last_failure_kind(&self) -> Option<FailureKind> {
        Some(FailureKind::LimitReached)
    }
}

struct Wrapper(Reporter);

impl Provider for Wrapper {
    fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.0.complete(t)
    }
    tole_core::forward_provider_reads!(self => self.0);
}

#[test]
fn a_wrapper_built_with_the_macro_forwards_what_the_inner_provider_reports() {
    let mut w = Wrapper(Reporter);
    w.complete(&[]).unwrap_err();
    assert_eq!(w.last_failure_kind(), Some(FailureKind::LimitReached));
    assert_eq!(w.last_usage(), Some(json!({"u": 1})));
    assert_eq!(w.last_route(), None);
}
