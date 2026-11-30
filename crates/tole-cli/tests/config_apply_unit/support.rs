//! Helpers of the config application tests; `super::*` in the unit-test era
//! supplied these through the parent's imports.
#![allow(unused_imports)]

#[path = "../common/test_dir.rs"]
pub mod test_dir;

use std::collections::HashMap;
pub use std::path::Path;
pub use tole_cli::config::{layered, parse, Config, CONFIG_REL_PATH};
pub use tole_cli::config_apply::{
    load_project_config, unsupported_keys, Eff, Flags, ListEff, Settings, Source,
    CONTEXT_WINDOW_ENV, DEFAULT_VERIFY_TIMEOUT_SECS,
};
pub use tole_cli::config_trust::ConfigTrustIo;

pub use test_dir::TestDir;

pub fn tmpdir() -> TestDir {
    TestDir::new("tole-apply")
}

pub fn s(v: &str) -> Option<String> {
    Some(v.to_string())
}

pub fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let m: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| m.get(k).cloned()
}

pub fn cfg(src: &str) -> Config {
    parse(src, Path::new("c.toml")).unwrap()
}

/// A [`ConfigTrustIo`] that answers from flags and records what was shown.
pub struct Fake {
    interactive: bool,
    answer: bool,
    pub shown: String,
    pub confirms: usize,
}

impl Fake {
    pub fn new(interactive: bool, answer: bool) -> Fake {
        Fake {
            interactive,
            answer,
            shown: String::new(),
            confirms: 0,
        }
    }
}

impl ConfigTrustIo for Fake {
    fn is_interactive(&self) -> bool {
        self.interactive
    }
    fn inform(&mut self, text: &str) {
        self.shown.push_str(text);
        self.shown.push('\n');
    }
    fn warn(&mut self, text: &str) {
        self.inform(text)
    }
    fn confirm(&mut self, p: &str) -> bool {
        self.confirms += 1;
        self.shown.push_str(p);
        self.answer
    }
}
