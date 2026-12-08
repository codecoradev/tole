//! The stored sidebar preferences (#1387): one JSON file in the app's own
//! config directory, written atomically (temp file + rename), read back
//! through [`tole_desktop_model::ViewPrefs::restored`] so any value is
//! clamped or dropped and a missing or corrupt file means defaults, never an
//! error shown to the owner.
//!
//! The file holds no secret and no task text: the sidebar width, the
//! collapsed groups' ids, the last section's index and the window width the
//! width was clamped against. The I/O is plain `std` (no new dependency):
//! the JSON is written by hand (a flat schema of numbers) and parsed by
//! scanning for the four keys, tolerantly — anything unreadable is
//! defaults.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tole_desktop_model::ViewPrefs;

/// The file's name inside the config directory.
pub const FILE_NAME: &str = "sidebar-prefs.json";
/// Schema version, for a future migration.
const SCHEMA_VERSION: u32 = 1;

/// The app's config directory: macOS `~/Library/Application Support/Tole`,
/// elsewhere `$XDG_CONFIG_HOME/Tole` or `~/.config/Tole`. Created on first
/// write (owner-only is the umask's job; the file holds no secret).
pub fn config_dir() -> Option<PathBuf> {
    config_dir_in(
        std::env::var_os("HOME"),
        std::env::var_os("XDG_CONFIG_HOME"),
        cfg!(target_os = "macos"),
    )
}

/// [`config_dir`] from the values it reads, so a test names them instead of
/// changing the process environment (which every other thread reads).
pub fn config_dir_in(
    home: Option<OsString>,
    xdg_config_home: Option<OsString>,
    macos: bool,
) -> Option<PathBuf> {
    let home = home
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())?;
    if macos {
        return Some(
            home.join("Library")
                .join("Application Support")
                .join("Tole"),
        );
    }
    // Non-macOS: the XDG base dir, absolute only (a relative XDG_CONFIG_HOME
    // is meaningless as a config root and would move with the cwd).
    let base = xdg_config_home
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    Some(base.join("Tole"))
}

/// The full path of the prefs file, when a config directory exists.
pub fn prefs_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join(FILE_NAME))
}

/// What the file stores, as plain numbers (the ids are the model's folder
/// ids, which are only meaningful with the folder list from the serve).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPrefs {
    pub sidebar_width: u32,
    pub window_width: u32,
    pub collapsed: Vec<u32>,
    pub last_section_index: usize,
}

impl Default for StoredPrefs {
    fn default() -> Self {
        StoredPrefs {
            sidebar_width: 288,
            window_width: 1200,
            collapsed: Vec::new(),
            last_section_index: 0,
        }
    }
}

impl StoredPrefs {
    /// From the model's prefs: the values a view would persist.
    pub fn of(prefs: &ViewPrefs, window_width: u32) -> Self {
        StoredPrefs {
            sidebar_width: prefs.sidebar_width(),
            window_width,
            collapsed: prefs.collapsed().iter().map(|id| id.0).collect(),
            last_section_index: prefs.last_section().index(),
        }
    }

    /// Rendered as JSON by hand: a flat object of numbers and one array.
    pub fn to_json(&self) -> String {
        let collapsed = self
            .collapsed
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"version\":{SCHEMA_VERSION},\"sidebar_width\":{},\"window_width\":{},\
             \"collapsed\":[{collapsed}],\"last_section\":{}}}",
            self.sidebar_width, self.window_width, self.last_section_index
        )
    }

    /// Parsed from JSON text: `None` when anything is unreadable — the
    /// caller falls back to defaults. Values are not clamped here
    /// ([`ViewPrefs::restored`] clamps).
    pub fn from_json(text: &str) -> Option<Self> {
        let num = |key: &str| -> Option<u32> {
            let i = text.find(&format!("\"{key}\""))?;
            let colon = text[i..].find(':')? + i;
            let digits: String = text[colon..]
                .chars()
                .skip(1)
                .skip_while(|c| *c == ' ')
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse().ok()
        };
        let version = num("version")?;
        if version != SCHEMA_VERSION {
            return None;
        }
        let start = text.find("\"collapsed\"")?;
        let open = text[start..].find('[')? + start;
        let close = text[open..].find(']')? + open;
        let collapsed: Vec<u32> = text[open + 1..close]
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        Some(StoredPrefs {
            sidebar_width: num("sidebar_width")?,
            window_width: num("window_width")?,
            collapsed,
            last_section_index: num("last_section")? as usize,
        })
    }
}

/// The stored preferences read back: `ViewPrefs::default()` when the file is
/// missing, unreadable or of another schema version (never an error shown to
/// the owner).
pub fn load(window_width: u32) -> ViewPrefs {
    load_against(window_width)
}

/// [`load`] against an explicit window width.
pub fn load_against(window_width: u32) -> ViewPrefs {
    match prefs_path() {
        Some(path) => load_from(&path, window_width),
        None => ViewPrefs::default(),
    }
}

/// The preferences stored in the file at `path`: defaults when it is missing,
/// unreadable or of another schema version.
pub fn load_from(path: &Path, window_width: u32) -> ViewPrefs {
    let Ok(text) = fs::read_to_string(path) else {
        return ViewPrefs::default();
    };
    match StoredPrefs::from_json(&text) {
        Some(stored) => ViewPrefs::restored(
            stored.sidebar_width,
            &stored.collapsed,
            stored.last_section_index,
            window_width,
        ),
        None => ViewPrefs::default(),
    }
}

/// Saves `prefs` atomically: written to a temp file in the same directory,
/// flushed, then renamed over the target (a rename within one directory is
/// atomic). A failure is returned as words, never shown as a window error —
/// the next successful save fixes the file.
/// The window width the stored width is clamped against when the host has
/// no measured one (the window's own default, `tokens::size::WINDOW_WIDTH`).
pub const DEFAULT_WINDOW_WIDTH: u32 = 1200;

/// Saves `prefs` against the default window width.
pub fn save(prefs: &ViewPrefs) -> Result<(), String> {
    save_against(prefs, DEFAULT_WINDOW_WIDTH)
}

pub fn save_against(prefs: &ViewPrefs, window_width: u32) -> Result<(), String> {
    let Some(dir) = config_dir() else {
        return Err("no home directory: the preferences cannot be stored".into());
    };
    save_to(&dir.join(FILE_NAME), prefs, window_width)
}

/// [`save_against`] to the file at `path` (its directory is created).
pub fn save_to(path: &Path, prefs: &ViewPrefs, window_width: u32) -> Result<(), String> {
    let stored = StoredPrefs::of(prefs, window_width);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    // One temp name per process, so two running instances never rename each
    // other's half-written bytes into place.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    {
        let mut f =
            fs::File::create(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
        let json = stored.to_json();
        f.write_all(json.as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        // A failed fsync must not publish a file that may be truncated after a
        // crash: drop the temp file and report it.
        if let Err(e) = f.sync_all() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("cannot sync {}: {e}", tmp.display()));
        }
    }
    fs::rename(&tmp, path)
        .map_err(|e| format!("cannot move {} over {}: {e}", tmp.display(), path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{FolderId, Section};

    fn window() -> u32 {
        1200
    }

    #[test]
    fn json_round_trip_carries_every_value() {
        let mut prefs = ViewPrefs::restored(280, &[1, 3], 2, window());
        prefs.apply(tole_desktop_model::PrefsAction::ToggleGroup(FolderId(2)));
        let stored = StoredPrefs::of(&prefs, window());
        let parsed = StoredPrefs::from_json(&stored.to_json()).expect("parses");
        assert_eq!(parsed, stored);
        let back = ViewPrefs::restored(
            parsed.sidebar_width,
            &parsed.collapsed,
            parsed.last_section_index,
            window(),
        );
        assert_eq!(back.sidebar_width(), prefs.sidebar_width());
        assert_eq!(back.collapsed(), prefs.collapsed());
        assert_eq!(back.last_section(), prefs.last_section());
    }

    /// A directory of this test's own: no test shares a path with another,
    /// and none reads or sets an environment variable.
    fn own_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tole-prefs-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn corrupt_or_foreign_text_is_defaults_not_an_error() {
        assert_eq!(StoredPrefs::from_json("not json at all"), None);
        assert_eq!(
            StoredPrefs::from_json("{\"version\":2}"),
            None,
            "a future schema is not ours"
        );
        let dir = own_dir("corrupt");
        let path = dir.join(FILE_NAME);
        // A missing file reads defaults.
        let missing = load_from(&path, window());
        assert_eq!(
            missing.sidebar_width(),
            tole_desktop_model::SIDEBAR_DEFAULT_WIDTH
        );
        // So does a file of junk, and a file of a later schema.
        std::fs::create_dir_all(&dir).expect("dir");
        for junk in ["not json at all", "{\"version\":2}"] {
            std::fs::write(&path, junk).expect("write");
            let read = load_from(&path, window());
            assert_eq!(
                read.sidebar_width(),
                tole_desktop_model::SIDEBAR_DEFAULT_WIDTH,
                "{junk}"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_width_survives_clamped_through_the_round_trip() {
        let prefs = ViewPrefs::restored(99_999, &[], 0, window());
        let stored = StoredPrefs::of(&prefs, window());
        let back = ViewPrefs::restored(
            stored.sidebar_width,
            &stored.collapsed,
            stored.last_section_index,
            window(),
        );
        assert_eq!(back.sidebar_width(), prefs.sidebar_width());
    }

    #[test]
    fn save_writes_atomically_and_load_reads_it_back() {
        let dir = own_dir("round-trip");
        let path = dir.join(FILE_NAME);
        let prefs = ViewPrefs::restored(300, &[1], 1, window());
        save_to(&path, &prefs, window()).expect("saves");
        let text = std::fs::read_to_string(&path).expect("the file exists");
        assert!(text.contains("\"sidebar_width\":300"));
        assert!(text.contains("\"last_section\":1"));
        let back = load_from(&path, window());
        assert_eq!(back.sidebar_width(), 300);
        assert_eq!(back.last_section(), Section::Search);
        assert_eq!(back.collapsed(), &[FolderId(1)]);
        // No temp file left behind.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        assert!(!PathBuf::from(tmp).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_config_dir_follows_the_platform_and_never_a_relative_base() {
        let home = || Some(OsString::from("/home/a"));
        let tole = |p: &str| Some(PathBuf::from(p));
        assert_eq!(
            config_dir_in(home(), None, true),
            tole("/home/a/Library/Application Support/Tole")
        );
        assert_eq!(
            config_dir_in(home(), None, false),
            tole("/home/a/.config/Tole")
        );
        assert_eq!(
            config_dir_in(home(), Some("/x/cfg".into()), false),
            tole("/x/cfg/Tole")
        );
        assert_eq!(
            config_dir_in(home(), Some("relative".into()), false),
            tole("/home/a/.config/Tole"),
            "a relative XDG_CONFIG_HOME would move with the cwd"
        );
        assert_eq!(config_dir_in(None, None, false), None, "no home, no dir");
        assert_eq!(config_dir_in(Some("".into()), None, false), None);
    }
}
