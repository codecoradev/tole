//! Nothing is drawn from a copy of a model rule or word.
//!
//! Two guards. The crate depends on the model, Rune and the kit and on
//! nothing else, so it cannot reach another source of rules. And no string
//! literal of its non-test source is prose: a word an owner reads comes from
//! `tole_desktop_model::strings`, a colour or a length from `tokens`; what is
//! left in the source is a role name, a key, a name of an icon, SVG, a format
//! template of model values. (What the tree holds is compared with the model's
//! own values scene by scene in the other test files.)

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a readable source directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The string literals of `src`, ignoring comments, raw strings (SVG bodies)
/// and everything from the first `#[cfg(test)]`.
fn literals(src: &str) -> Vec<String> {
    let body = src.split("#[cfg(test)]").next().unwrap_or(src);
    let code: String = body
        .lines()
        .map(without_comment)
        .collect::<Vec<_>>()
        .join("\n");
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            'r' if matches!(chars.get(i + 1), Some('#' | '"')) && !is_ident(&chars, i) => {
                // A raw string: skip to its end.
                let hashes = chars[i + 1..].iter().take_while(|c| **c == '#').count();
                let close: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let rest: String = chars[i..].iter().collect();
                i += rest.find(&close).map_or(1, |p| p + close.len());
            }
            '\'' => {
                // A char literal or a lifetime: skip a quoted char, else move on.
                if chars.get(i + 2) == Some(&'\'') {
                    i += 3;
                } else if chars.get(i + 1) == Some(&'\\') {
                    i += 4;
                } else {
                    i += 1;
                }
            }
            '"' => {
                let mut lit = String::new();
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    lit.push(chars.get(i).copied().unwrap_or(' '));
                    i += 1;
                }
                i += 1;
                out.push(lit);
            }
            _ => i += 1,
        }
    }
    out
}

/// `line` up to a `//` that is not inside a string.
fn without_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    let bytes = line.as_bytes();
    for (at, b) in bytes.iter().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'/' if !in_string && bytes.get(at + 1) == Some(&b'/') => return &line[..at],
            _ => {}
        }
    }
    line
}

fn is_ident(chars: &[char], at: usize) -> bool {
    at > 0 && (chars[at - 1].is_alphanumeric() || chars[at - 1] == '_')
}

/// A literal that reads as a word or a sentence: after the `{}` holes of a
/// template are taken out, it has an uppercase first letter, or two words.
fn is_prose(lit: &str) -> bool {
    let mut plain = String::new();
    let mut depth = 0;
    for c in lit.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = plain
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| w.len() > 1)
        .collect();
    let capitalised = plain.chars().next().is_some_and(char::is_uppercase) && !words.is_empty();
    capitalised
        || plain
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphabetic))
            .count()
            >= 2
}

#[test]
fn the_crate_depends_on_the_model_rune_and_the_kit_only() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("the manifest");
    let deps: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .expect("a dependencies table")
        .lines()
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split('=').next())
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.starts_with('#'))
        .collect();
    assert_eq!(deps, ["tole-desktop-model", "rune", "rune-kit"]);
}

#[test]
fn no_string_literal_of_the_source_is_prose() {
    let mut files = Vec::new();
    sources(&root().join("src"), &mut files);
    assert!(files.len() > 10);
    let mut found = Vec::new();
    for file in files {
        // The sample rows are data (the names of made-up tasks), not words of
        // the interface: they go through the model like any row.
        if file.file_name().is_some_and(|n| n == "fixtures.rs") {
            continue;
        }
        let src = fs::read_to_string(&file).expect("a source file");
        for lit in literals(&src) {
            if is_prose(&lit) {
                found.push(format!("{}: {lit:?}", file.display()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "words in the source:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_scanner_sees_prose_and_lets_keys_and_templates_through() {
    assert!(is_prose("Search"));
    assert!(is_prose("not connected"));
    assert!(!is_prose("rail-section-{}"));
    assert!(!is_prose("{}, {folder}"));
    assert!(!is_prose("button"));
    assert!(!is_prose("tole-plus"));
    let seen =
        literals("let a = \"Hello there\"; // \"Not this\"\nlet b = r#\"<path d=\"M0\"/>\"#;");
    assert_eq!(seen, ["Hello there"]);
}
