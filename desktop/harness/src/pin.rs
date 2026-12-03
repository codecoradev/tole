//! The Rune revision this workspace is built against, written once in code.
//!
//! Rune is used by git revision only (the owner decision of 2026-12-03,
//! docs/desktop-design.md section 0.3). The root manifest of this workspace,
//! the lock, `deny.toml` and this constant name the same revision, and the
//! test below fails when they disagree. The crate links `rune` so a plain
//! `cargo check` compiles the pinned revision with its eight patches.

/// The git URL of Rune (the code-level record; the manifests and `deny.toml`
/// are the enforced copies, and the tests here keep them honest).
#[allow(dead_code)]
pub const RUNE_URL: &str = "https://github.com/anomalyco/rune";

/// The full revision of Rune this workspace pins (its first 12 characters:
/// `048528dc35f0`); the code-level record, as above.
#[allow(dead_code)]
pub const RUNE_REVISION: &str = "048528dc35f0a7499887f334330fd9704cdd8e51";

/// The name of a type of the pinned Rune, so that this crate does use it
/// (a build that links another Rune fails the test above).
#[allow(dead_code)]
pub fn linked_app_spec() -> &'static str {
    std::any::type_name::<rune::AppSpec<()>>()
}

#[cfg(test)]
mod use_tests {
    /// The harness links the pinned Rune: the linked type's name names it.
    #[test]
    fn the_linked_rune_names_the_pin() {
        let name = super::linked_app_spec();
        assert!(
            name.contains("AppSpec"),
            "the linked rune is not the pinned one: {name}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest of the harness names the same revision on every line that
    /// carries it.
    #[test]
    fn the_manifest_and_deny_name_the_pinned_revision() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        for file in ["Cargo.toml", "harness/Cargo.toml"] {
            let text = std::fs::read_to_string(root.join(file)).expect(file);
            let wrong = text
                .lines()
                .filter(|l| l.contains("github.com/anomalyco/rune"))
                .filter(|l| !l.contains(RUNE_REVISION))
                .count();
            assert_eq!(wrong, 0, "{file} names a revision that is not the pin");
        }
        // deny.toml's allow-git carries the bare URL on purpose (cargo-deny
        // matches the URL only); it must not name a different URL.
        let deny = std::fs::read_to_string(root.join("deny.toml")).expect("deny.toml");
        assert!(
            deny.contains(&format!("allow-git = [\"{RUNE_URL}\"]")),
            "deny.toml does not allow exactly the Rune git URL"
        );
    }

    /// The lock file resolves `rune` to the pinned revision.
    #[test]
    fn the_lock_resolves_the_pinned_revision() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).expect("Cargo.lock");
        let block = lock
            .split("[[package]]")
            .find(|b| b.contains("name = \"rune\""))
            .expect("the rune package in the lock");
        let expected = format!("source = \"git+{RUNE_URL}?rev={RUNE_REVISION}#{RUNE_REVISION}\"");
        assert!(
            block.contains(&expected),
            "the lock's rune entry does not resolve to the pinned revision (expected {expected})"
        );
    }
}
