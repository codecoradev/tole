//! Shared by the `pack_*` end-to-end tests (#1394): a hermetic home, the
//! `tole` binary run against it, and one sample pack.

#![allow(dead_code)]

use crate::common::{self, TestDir};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

/// One pack with a skill and two jobs; each test changes a line of it.
pub const PACK: &str = r#"pack = 1
key = "demo"
title = "Demo pack"

[profile]
persona = "You are the demo persona.\n"
memory_room = "profile-demo-room"
model_tier = "light"

[[skill]]
name = "demo-skill"
body = "---\nname: demo-skill\ndescription: d\n---\nDo the demo.\n"

[[job]]
key = "one"
schedule = "0 8 * * 1-5"
timezone = "UTC"
prompt = "Say hello."
skills = ["demo-skill"]
max_steps = 4
deliver = ["log"]

[[job]]
key = "two"
schedule = "@daily"
prompt = "Say goodbye."
"#;

/// `PACK` with the first `from` replaced by `to`.
pub fn with(from: &str, to: &str) -> String {
    assert!(PACK.contains(from), "{from:?} is not in the sample pack");
    PACK.replacen(from, to, 1)
}

pub struct Env {
    pub root: TestDir,
    pub home: PathBuf,
    pub work: PathBuf,
}

impl Env {
    pub fn new() -> Env {
        let root = TestDir::new("tole-pack");
        let (home, work) = (root.join("home"), root.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        Env { root, home, work }
    }

    pub fn data(&self) -> PathBuf {
        self.home.join("tole")
    }

    pub fn config(&self) -> PathBuf {
        self.data().join("config.toml")
    }

    pub fn write_config(&self, text: &str) {
        std::fs::create_dir_all(self.data()).unwrap();
        std::fs::write(self.config(), text).unwrap();
    }

    pub fn config_text(&self) -> String {
        std::fs::read_to_string(self.config()).unwrap_or_default()
    }

    pub fn pack_file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.root.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    pub fn tole(&self, args: &[&str], extra: &[(&str, &str)]) -> Output {
        let mut c = common::hermetic_command(env!("CARGO_BIN_EXE_tole"), &self.home, &[]);
        c.args(args)
            .current_dir(&self.work)
            .env("TOLE_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null());
        for k in [
            "TOLE_UNDER_SESSION",
            "TOLE_AGENT_DEPTH",
            "TOLE_CRON_DIR",
            "TOLE_SKILL_APPROVAL",
        ] {
            c.env_remove(k);
        }
        for (k, v) in extra {
            c.env(k, v);
        }
        c.output().unwrap()
    }

    /// Runs `args`, which must succeed; stdout.
    pub fn ok(&self, args: &[&str]) -> String {
        let o = self.tole(args, &[]);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    /// Runs `args`, which must fail; stdout and stderr.
    pub fn fails(&self, args: &[&str], extra: &[(&str, &str)]) -> String {
        let o = self.tole(args, extra);
        assert!(!o.status.success(), "{args:?} should fail: {}", text(&o));
        text(&o)
    }

    /// `pack apply FILE --yes --workdir <work>`.
    pub fn apply(&self, file: &Path) -> String {
        self.ok(&[
            "pack",
            "apply",
            &file.display().to_string(),
            "--yes",
            "--workdir",
            &self.work.display().to_string(),
        ])
    }

    /// Every file under the data dir with its bytes, sorted by path.
    pub fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        fn walk(d: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, out);
                } else {
                    let name = p.strip_prefix(base).unwrap().display().to_string();
                    out.push((name, std::fs::read(&p).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.data(), &self.data(), &mut out);
        out.sort();
        out
    }

    /// The job records of the cron ledger, in file order.
    pub fn ledger(&self) -> Vec<Value> {
        let path = self.data().join("cron").join("jobs.jsonl");
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The last record of the job `id`.
    pub fn job(&self, id: &str) -> Value {
        self.ledger()
            .into_iter()
            .rfind(|j| j["kind"] == "job" && j["id"] == id)
            .unwrap_or_else(|| panic!("no job {id}"))
    }
}

pub fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
