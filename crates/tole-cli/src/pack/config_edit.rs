//! The one edit `tole pack apply` makes to the user config: it appends a
//! `[profiles.<name>]` table, by text, like `tole sandbox set` and `tole hook
//! add` do. Comments and the rest of the file stay as they are.
//!
//! The table has `system_prompt_file` and, when the pack names one,
//! `memory_room`. Nothing else is ever written: no `allow`, no `grants`, no
//! `skills` paths, no `models`. A profile without `allow` is read-only for a
//! cron run.

use std::path::Path;

use anyhow::{anyhow, bail};

use crate::config::{Config, ProfileConfig, MAX_CONFIG_BYTES};

fn quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// The user config text, read without following a symlink. A file over the
/// size `tole` itself loads (64 KiB) is refused: editing it would not help.
pub fn read_user_config(path: &Path) -> anyhow::Result<String> {
    let text = crate::hook_cli::read_config(path)?;
    if text.len() as u64 > MAX_CONFIG_BYTES {
        bail!(
            "the user config {} is already over the {} KiB limit tole loads",
            path.display(),
            MAX_CONFIG_BYTES / 1024
        );
    }
    Ok(text)
}

/// `old` with the profile table appended.
fn appended(old: &str, pack_key: &str, name: &str, persona: &str, room: Option<&str>) -> String {
    let mut new = old.to_string();
    if !new.is_empty() {
        if !new.ends_with('\n') {
            new.push('\n');
        }
        new.push('\n');
    }
    new.push_str(&format!(
        "# written by `tole pack apply` (pack {pack_key}): persona and memory room only; \
         no allow, grants or models\n[profiles.{name}]\nsystem_prompt_file = {}\n",
        quote(persona)
    ));
    if let Some(r) = room {
        new.push_str(&format!("memory_room = {}\n", quote(r)));
    }
    new
}

/// Appends `[profiles.<name>]` to the user config at `path`. Writes atomically
/// the text [`prepared`] returns.
pub fn add_profile(
    path: &Path,
    pack_key: &str,
    name: &str,
    persona: &str,
    room: Option<&str>,
) -> anyhow::Result<()> {
    let new = prepared(path, pack_key, name, persona, room)?;
    super::files::replace_config(path, &new)
}

/// The user config text with the profile table appended, writing nothing.
/// Refuses unless the new text parses like `tole` loads it (secret-like keys,
/// the profile checks), differs from the old one by this table only, and stays
/// within 64 KiB. `plan` calls it first, so a refusal happens before any file
/// of the pack is written.
pub fn prepared(
    path: &Path,
    pack_key: &str,
    name: &str,
    persona: &str,
    room: Option<&str>,
) -> anyhow::Result<String> {
    let old = read_user_config(path)?;
    let before = crate::config::parse(&old, path).map_err(|e| anyhow!("{e}"))?;
    if before.profiles.iter().flatten().any(|(n, _)| n == name) {
        bail!("profile `{name}` is already in {}", path.display());
    }
    let new = appended(&old, pack_key, name, persona, room);
    if new.len() as u64 > MAX_CONFIG_BYTES {
        bail!(
            "adding the profile would make {} {} bytes, over the {} KiB limit tole loads; \
             nothing was written",
            path.display(),
            new.len(),
            MAX_CONFIG_BYTES / 1024
        );
    }
    let after = crate::config::parse(&new, path).map_err(|e| anyhow!("{e}"))?;
    let mut expect: Config = before;
    expect.profiles.get_or_insert_with(Default::default).insert(
        name.to_string(),
        ProfileConfig {
            system_prompt_file: Some(persona.to_string()),
            memory_room: room.map(str::to_string),
            ..Default::default()
        },
    );
    if after != expect {
        bail!(
            "could not edit {} safely (is `profiles` written another way?); add \
             [profiles.{name}] with system_prompt_file = {} by hand",
            path.display(),
            quote(persona)
        );
    }
    Ok(new)
}
