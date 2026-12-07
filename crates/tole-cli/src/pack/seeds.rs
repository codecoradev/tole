//! The example packs built into the binary, so `tole pack list` and
//! `tole pack apply --example NAME` work from an installed `tole`. They live in
//! `crates/tole-cli/packs/` (inside the crate, so `cargo publish` packages
//! them). Both are READ-ONLY examples: no `allow`, nothing that writes.

/// One built-in example: its name (the pack key) and its text.
pub struct Example {
    pub name: &'static str,
    pub text: &'static str,
}

/// Every built-in example.
pub const EXAMPLES: &[Example] = &[
    Example {
        name: "daily-digest",
        text: include_str!("../../packs/daily-digest.toml"),
    },
    Example {
        name: "release-checklist",
        text: include_str!("../../packs/release-checklist.toml"),
    },
];

/// The example called `name`.
pub fn find(name: &str) -> anyhow::Result<&'static Example> {
    EXAMPLES.iter().find(|e| e.name == name).ok_or_else(|| {
        let names: Vec<&str> = EXAMPLES.iter().map(|e| e.name).collect();
        anyhow::anyhow!("no example pack `{name}` (built in: {})", names.join(", "))
    })
}
