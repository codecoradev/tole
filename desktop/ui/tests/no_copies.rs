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
            'r' | 'b' if !is_ident(&chars, i) && raw_string_end(&chars, i).is_some() => {
                // A raw string (`r"..."`, `r#"..."#`, `br"..."`): skip it whole.
                i = raw_string_end(&chars, i).unwrap_or(i + 1);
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

/// Where the raw string that starts at `at` ends (`r`, then any number of `#`,
/// then `"`; a `b` may come first), or `None` when `at` does not start one
/// (`r#type`, an identifier that begins with `r`).
fn raw_string_end(chars: &[char], at: usize) -> Option<usize> {
    let mut i = at;
    if chars.get(i) == Some(&'b') {
        i += 1;
    }
    if chars.get(i) != Some(&'r') {
        return None;
    }
    i += 1;
    let hashes = chars[i..].iter().take_while(|c| **c == '#').count();
    i += hashes;
    if chars.get(i) != Some(&'"') {
        return None;
    }
    // The body starts after the opening quote and ends at a quote followed by
    // as many hashes. An unterminated raw string runs to the end.
    let body = i + 1;
    let close: Vec<char> = std::iter::once('"')
        .chain(std::iter::repeat_n('#', hashes))
        .collect();
    let end = (body..chars.len())
        .find(|&j| chars[j..].starts_with(&close))
        .map_or(chars.len(), |j| j + close.len());
    Some(end)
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

/// The dependencies a manifest declares, by table: `[dependencies]`,
/// `[dev-dependencies]` and `[build-dependencies]`, the same under
/// `[target.<cfg>.…]`, and a dependency written as its own table
/// (`[dependencies.name]`). Each entry is `"<table>: <name>"`. A line-based
/// reading: it knows the shapes a manifest of this crate takes, not all of TOML.
fn dependency_entries(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut table: Option<String> = None;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let header = header.trim_matches(['[', ']']);
            let parts = dependency_table(header);
            if let Some((kind, Some(name))) = &parts {
                out.push(format!("{kind}: {name}"));
            }
            table = parts.and_then(|(kind, name)| name.is_none().then_some(kind));
        } else if let Some(kind) = &table {
            let name = line.split('=').next().map(str::trim).unwrap_or_default();
            if !name.is_empty() && !name.starts_with('#') && line.contains('=') {
                let name = name.split('.').next().unwrap_or(name);
                out.push(format!("{kind}: {name}"));
            }
        }
    }
    out
}

/// `(kind, dependency)` of a table header that is a dependency table: the
/// dependency is `None` for the table of all of them and `Some(name)` for a
/// table of one. `None` for any other table.
fn dependency_table(header: &str) -> Option<(String, Option<String>)> {
    // `target.'cfg(unix)'.dependencies` and the like: the kind is the part
    // after the target.
    let tail = match header.strip_prefix("target.") {
        Some(rest) => {
            let end = rest.rfind("dependencies")?;
            let start = rest[..end].rfind(['.', '\'', '"']).map_or(0, |at| at + 1);
            &rest[start..]
        }
        None => header,
    };
    for kind in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if tail == kind {
            return Some((kind.to_owned(), None));
        }
        if let Some(name) = tail.strip_prefix(kind).and_then(|r| r.strip_prefix('.')) {
            return Some((kind.to_owned(), Some(name.trim_matches('"').to_owned())));
        }
    }
    None
}

#[test]
fn the_crate_depends_on_the_model_rune_and_the_kit_only() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("the manifest");
    assert_eq!(
        dependency_entries(&manifest),
        [
            "dependencies: tole-desktop-model",
            "dependencies: rune",
            "dependencies: rune-kit"
        ],
        "no other dependency, in any table"
    );
}

#[test]
fn the_manifest_reader_sees_every_table_a_dependency_can_hide_in() {
    let manifest = "\
[package]
name = \"x\"
[dependencies]
a = { workspace = true }
b.workspace = true
# c = \"1\"
[dependencies.d]
version = \"1\"
[dev-dependencies]
e = \"1\"
[target.'cfg(unix)'.dependencies]
f = \"1\"
[target.x86_64-pc-windows-msvc.build-dependencies.g]
version = \"1\"
[features]
h = []
";
    assert_eq!(
        dependency_entries(manifest),
        [
            "dependencies: a",
            "dependencies: b",
            "dependencies: d",
            "dev-dependencies: e",
            "dependencies: f",
            "build-dependencies: g",
        ]
    );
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

#[test]
fn a_raw_string_without_hashes_is_skipped_and_the_literal_after_it_is_found() {
    // `r"a"` has no `#`: the scanner used to stop at its opening quote and read
    // the closing one as the start of a literal, so what followed was lost.
    let seen = literals("let x = r\"a\"; let y = \"Hello world\";");
    assert_eq!(seen, ["Hello world"]);
    assert!(seen.iter().any(|l| is_prose(l)));
    // Hashes, a quote inside, a byte raw string and a raw identifier.
    let seen =
        literals("let a = r#\"say \"hi\" now\"#; let b = br\"x\"; let r#type = \"Two words\";");
    assert_eq!(seen, ["Two words"]);
    // A name that merely ends in `r` is not a raw string.
    let seen = literals("let bar = \"Say hello\";");
    assert_eq!(seen, ["Say hello"]);
}
