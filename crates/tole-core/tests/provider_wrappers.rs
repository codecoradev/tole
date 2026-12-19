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

#[path = "support/test_dir.rs"]
mod test_dir;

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

/// `text` with every comment, string literal and char literal blanked out
/// (newlines kept), so that the brace counting and the word searches below
/// see code only: a `}` in a string, a `{` in a char, or `fn last_failure_kind`
/// in a comment decides nothing. A lexer sketch, not a parser: it knows `//`,
/// nested `/* */`, `"..."` with escapes, raw strings (`r#"..."#`, `br"..."`)
/// and `'x'` / `'\n'` (a lifetime is left alone).
fn code_only(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied();
    let ident = |ch: Option<char>| ch.is_some_and(|x| x.is_alphanumeric() || x == '_');
    let blank = |ch: char| if ch == '\n' { '\n' } else { ' ' };
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '/' if at(i + 1) == Some('/') => {
                while i < c.len() && c[i] != '\n' {
                    out.push(' ');
                    i += 1;
                }
            }
            '/' if at(i + 1) == Some('*') => {
                let mut depth = 0;
                while i < c.len() {
                    if c[i] == '/' && at(i + 1) == Some('*') {
                        depth += 1;
                        out.push_str("  ");
                        i += 2;
                    } else if c[i] == '*' && at(i + 1) == Some('/') {
                        depth -= 1;
                        out.push_str("  ");
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        out.push(blank(c[i]));
                        i += 1;
                    }
                }
            }
            'r' if (!ident(i.checked_sub(1).and_then(at))
                || (at(i - 1) == Some('b') && !ident(i.checked_sub(2).and_then(at))))
                && matches!(at(i + 1), Some('"' | '#')) =>
            {
                let hashes = c[i + 1..].iter().take_while(|x| **x == '#').count();
                if at(i + 1 + hashes) != Some('"') {
                    out.push('r');
                    i += 1;
                    continue;
                }
                let close: Vec<char> = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let body = i + 2 + hashes;
                let end = (body..c.len())
                    .find(|&k| c[k..].starts_with(&close))
                    .map_or(c.len(), |k| k + close.len());
                out.extend(c[i..end].iter().map(|x| blank(*x)));
                i = end;
            }
            '"' => {
                out.push(' ');
                i += 1;
                while i < c.len() && c[i] != '"' {
                    let step = if c[i] == '\\' { 2 } else { 1 };
                    out.extend(c[i..(i + step).min(c.len())].iter().map(|x| blank(*x)));
                    i += step;
                }
                out.push(' ');
                i += 1;
            }
            '\'' => {
                let len = if at(i + 1) == Some('\\') {
                    (i + 2..c.len()).find(|&k| c[k] == '\'').map(|k| k + 1 - i)
                } else if at(i + 2) == Some('\'') && at(i + 1) != Some('\'') {
                    Some(3)
                } else {
                    None
                };
                match len {
                    Some(n) => {
                        out.extend(std::iter::repeat_n(' ', n));
                        i += n;
                    }
                    None => {
                        out.push('\'');
                        i += 1;
                    }
                }
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// True when `block` calls `complete`, `complete_with_cancel` or a `last_*`
/// read on something other than `self`: it holds another provider and hands
/// work to it, so it is a wrapper. (A provider of its own, a mock included,
/// calls these only on `self`.)
fn delegates(block: &str) -> bool {
    block.match_indices('.').any(|(i, _)| {
        let name: String = block[i + 1..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let is_call = block[i + 1 + name.len()..].starts_with('(');
        let wanted =
            name == "complete" || name == "complete_with_cancel" || name.starts_with("last_");
        let receiver: String = block[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || "_.()*&[]".contains(*c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        is_call && wanted && !receiver.is_empty() && receiver != "self"
    })
}

/// The `impl ... Provider for ...` blocks of `source` that wrap another
/// provider (see [`delegates`]) and neither use the macro nor define
/// `last_failure_kind`: the impl lines of the offenders. Comments and string
/// literals are blanked first. Its limit: a wrapper that reaches its inner
/// provider through some other call than those named in `delegates` is not seen.
fn wrappers_that_drop_the_kind(source: &str) -> Vec<String> {
    let text = code_only(source);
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
        let block = braced(&text, start);
        if delegates(block)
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

/// The `.rs` files under `src/` of every crate next to this one, or `None`
/// when `crates` is not the crates directory of the workspace checkout: the
/// published `tole-core` package carries `tests/` but not its sibling crates,
/// so `cargo test` from the tarball has nothing to scan.
fn workspace_sources(crates: &Path) -> Option<Vec<PathBuf>> {
    if !crates.join("tole-cli/src").is_dir() || !crates.join("tole-core/src").is_dir() {
        return None;
    }
    let mut files = Vec::new();
    for c in std::fs::read_dir(crates).unwrap().flatten() {
        let src = c.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    Some(files)
}

#[test]
fn the_scan_finds_a_wrapper_that_forgets_the_kind() {
    let forgetful = "impl Provider for W {\n fn last_usage(&self) -> Option<V> { self.inner.last_usage() }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(forgetful).len(), 1);
    // A wrapper that hands on only `complete` and forgets every read.
    let only_complete = "impl Provider for W {\n fn complete(&mut self, t: &[Entry]) -> R { self.inner.complete(t) }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(only_complete).len(), 1);
    let only_cancel = "impl<P: Provider> Provider for W<P> {\n fn complete_with_cancel(&mut self, t: &[Entry], c: &C) -> R { (**self).complete_with_cancel(t, c) }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(only_cancel).len(), 1);
    let forwards = "impl Provider for W {\n fn last_usage(&self) -> Option<V> { self.inner.last_usage() }\n fn last_failure_kind(&self) -> Option<K> { self.inner.last_failure_kind() }\n}\n";
    assert!(wrappers_that_drop_the_kind(forwards).is_empty());
    let uses_macro = "impl Provider for W {\n fn complete(&mut self, t: &[Entry]) -> R { self.inner.complete(t) }\n forward_provider_reads!(self => self.inner);\n}\n";
    assert!(wrappers_that_drop_the_kind(uses_macro).is_empty());
    // A provider of its own (a mock) reads nothing from another one, and one
    // that calls its own methods is not a wrapper either.
    let own = "impl Provider for M {\n fn complete(&mut self, _: &[Entry]) -> R { self.complete_with_cancel(t) }\n fn last_usage(&self) -> Option<V> { None }\n}\n";
    assert!(wrappers_that_drop_the_kind(own).is_empty());
}

#[test]
fn the_scan_is_not_fooled_by_strings_comments_and_chars() {
    // Braces in a string, a char and a comment do not move the end of the
    // block, and the words in a comment or a string are not code: the
    // forgetful wrapper is still found, and the impl after it is read apart.
    let tricky = concat!(
        "impl Provider for W {\n",
        "    // fn last_failure_kind and forward_provider_reads! are only words here\n",
        "    fn complete(&mut self, t: &[Entry]) -> R {\n",
        "        let _ = (\"}\", '}', '{', r#\"}} fn last_failure_kind\"#, \"\\\"}\");\n",
        "        /* } forward_provider_reads! { */\n",
        "        self.inner.complete(t)\n",
        "    }\n",
        "}\n",
        "impl Provider for M {\n",
        "    fn complete(&mut self, _: &[Entry]) -> R { Err(e) }\n",
        "}\n",
    );
    assert_eq!(
        wrappers_that_drop_the_kind(tricky),
        vec!["impl Provider for W {"]
    );
    // A lifetime is not a char literal.
    let lifetime = "impl<'a> Provider for W<'a> {\n fn complete(&mut self, t: &[Entry]) -> R { self.inner.complete(t) }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(lifetime).len(), 1);
    // The words of a comment do not count as the macro either.
    let commented = "impl Provider for W {\n // forward_provider_reads!(self => self.inner);\n fn complete(&mut self, t: &[Entry]) -> R { self.inner.complete(t) }\n}\n";
    assert_eq!(wrappers_that_drop_the_kind(commented).len(), 1);
}

#[test]
fn the_workspace_scan_skips_where_the_sibling_crates_are_not() {
    // The crates directory of a package that was unpacked alone: no `tole-cli`.
    let dir = test_dir::TestDir::new("tole-wrappers-tarball");
    std::fs::create_dir_all(dir.join("tole-core/src")).unwrap();
    std::fs::write(dir.join("tole-core/src/lib.rs"), "").unwrap();
    assert!(workspace_sources(&dir).is_none());
    // The real checkout is found, and it is a real scan.
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let here = crates.join("tole-cli/src").is_dir();
    assert_eq!(workspace_sources(&crates).is_some(), here);
}

#[test]
fn every_wrapper_of_the_workspace_hands_on_the_failure_kind() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let Some(files) = workspace_sources(&crates) else {
        eprintln!(
            "skipped: the sibling crates are not next to this one (a packaged tole-core); \
             run the workspace scan from a checkout"
        );
        return;
    };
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

/// A call site with types of its own named like the ones the macro writes: the
/// expansion must name `Option`, `Vec` and `String` by absolute path.
mod shadowed_prelude {
    use tole_core::entry::Entry;
    use tole_core::provider::{Provider, ProviderError, ProviderOutput};

    #[allow(dead_code)]
    struct Option;
    #[allow(dead_code)]
    struct Vec;
    #[allow(dead_code)]
    struct String;

    pub(super) struct Wrapper(pub(super) super::Reporter);

    impl Provider for Wrapper {
        fn complete(&mut self, t: &[Entry]) -> Result<ProviderOutput, ProviderError> {
            self.0.complete(t)
        }
        tole_core::forward_provider_reads!(self => self.0);
    }
}

#[test]
fn the_macro_expands_where_the_prelude_names_are_shadowed() {
    let mut w = shadowed_prelude::Wrapper(Reporter);
    w.complete(&[]).unwrap_err();
    assert_eq!(w.last_failure_kind(), Some(FailureKind::LimitReached));
}
