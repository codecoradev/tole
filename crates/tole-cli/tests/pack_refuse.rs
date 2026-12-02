//! #1394 end-to-end with the REAL binary: what `tole pack apply` refuses, and
//! that a refusal writes nothing. The schema is closed: a key that would widen
//! a job or enable it does not exist.
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
mod pack_common;
use pack_common::{with, Env, PACK};

/// A refused apply leaves the data dir as it was.
fn refused(e: &Env, pack: &str, needle: &str) -> String {
    let before = e.snapshot();
    let f = e.pack_file("bad.toml", pack);
    let out = e.fails(&["pack", "apply", f.to_str().unwrap(), "--yes"], &[]);
    assert!(out.contains(needle), "wanted {needle:?} in {out}");
    assert_eq!(e.snapshot(), before, "a refusal wrote a file");
    out
}

#[test]
fn keys_that_would_widen_or_enable_a_job_do_not_exist() {
    let top = |l: &str| with("\n[profile]\n", &format!("{l}\n\n[profile]\n"));
    let profile = |l: &str| {
        with(
            "model_tier = \"light\"\n",
            &format!("model_tier = \"light\"\n{l}\n"),
        )
    };
    let skill = |l: &str| {
        with(
            "name = \"demo-skill\"\n",
            &format!("name = \"demo-skill\"\n{l}\n"),
        )
    };
    let job = |l: &str| with("max_steps = 4\n", &format!("max_steps = 4\n{l}\n"));
    let cases = [
        ("top allow", top("allow = [\"write_file\"]")),
        ("top grants", top("grants = [\"GH_TOKEN\"]")),
        ("top paused", top("paused = false")),
        ("top workdir", top("workdir = \"/\"")),
        ("top created_by", top("created_by = \"cli\"")),
        ("top script", top("script = \"rm -rf x\"")),
        ("top hooks", top("hooks = []")),
        ("profile allow", profile("allow = [\"write_file\"]")),
        ("profile grants", profile("grants = [\"GH_TOKEN\"]")),
        ("profile skills", profile("skills = [\"/etc/x/SKILL.md\"]")),
        ("profile models", profile("models = { light = \"m\" }")),
        ("profile model", profile("model = \"m\"")),
        (
            "profile system_prompt_file",
            profile("system_prompt_file = \"/etc/passwd\""),
        ),
        ("skill path", skill("path = \"/etc/x/SKILL.md\"")),
        ("job allow", job("allow = [\"write_file\"]")),
        ("job paused", job("paused = false")),
        ("job workdir", job("workdir = \"/\"")),
        ("job script", job("script = \"touch x\"")),
        ("job created_by", job("created_by = \"cli\"")),
        ("job enabled_by", job("enabled_by = \"cli\"")),
        ("job model", job("model = \"m\"")),
        ("job hooks", job("hooks = []")),
        ("job watch", job("watch = \"file:x\"")),
    ];
    let e = Env::new();
    for (what, pack) in cases {
        let f = e.pack_file("bad.toml", &pack);
        let out = e.fails(&["pack", "apply", f.to_str().unwrap(), "--dry-run"], &[]);
        assert!(out.contains("unknown field"), "{what}: {out}");
    }
    assert!(e.snapshot().is_empty());
}

#[test]
fn a_skill_that_is_a_path_or_not_in_the_pack_is_refused() {
    let e = Env::new();
    for s in ["/etc/x/SKILL.md", "other-skill", "../x"] {
        let pack = with("skills = [\"demo-skill\"]", &format!("skills = [\"{s}\"]"));
        refused(&e, &pack, "is not declared by a [[skill]] of this pack");
    }
    // The body must name the skill it is written as.
    let pack = with("name: demo-skill", "name: other");
    refused(&e, &pack, "does not match");
}

#[test]
fn only_log_and_session_may_deliver() {
    let e = Env::new();
    for d in ["command:rm x", "file:out.txt", "webhook:ops", "email:me"] {
        let pack = with("deliver = [\"log\"]", &format!("deliver = [\"{d}\"]"));
        refused(&e, &pack, "only `log` and `session`");
    }
    let ok = e.pack_file(
        "ok.toml",
        &with("deliver = [\"log\"]", "deliver = [\"log\", \"session\"]"),
    );
    e.ok(&["pack", "apply", ok.to_str().unwrap(), "--dry-run"]);
}

#[test]
fn bad_keys_limits_and_text_are_refused() {
    let e = Env::new();
    refused(&e, &with("key = \"demo\"", "key = \"Demo\""), "key");
    refused(&e, &with("key = \"demo\"", "key = \"demo-\""), "key");
    refused(&e, &with("key = \"one\"", "key = \"o-ne\""), "job[0].key");
    refused(&e, &with("max_steps = 4", "max_steps = 0"), "max_steps");
    refused(
        &e,
        &with("schedule = \"@daily\"", "schedule = \"nope\""),
        "job[1].schedule",
    );
    refused(
        &e,
        &with("timezone = \"UTC\"", "timezone = \"Not/AZone\""),
        "job[0].timezone",
    );
    refused(
        &e,
        &with("model_tier = \"light\"", "model_tier = \"gpt\""),
        "model_tier",
    );
    refused(&e, &with("pack = 1", "pack = 2"), "not supported");
    refused(
        &e,
        &with("Say hello.", "Say \\u001b[31mhello."),
        "hidden character",
    );
    refused(&e, &with("key = \"two\"", "key = \"one\""), "used twice");
}

#[test]
fn an_oversize_symlinked_or_fifo_pack_file_is_refused() {
    let e = Env::new();
    let big = e.pack_file(
        "big.toml",
        &format!("{PACK}\n# {}\n", "x".repeat(65 * 1024)),
    );
    let out = e.fails(&["pack", "apply", big.to_str().unwrap(), "--dry-run"], &[]);
    assert!(out.contains("larger than 64 KiB"), "{out}");

    let real = e.pack_file("real.toml", PACK);
    let link = e.root.join("link.toml");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let out = e.fails(&["pack", "apply", link.to_str().unwrap(), "--dry-run"], &[]);
    assert!(out.contains("cannot be read"), "{out}");

    let fifo = e.root.join("fifo.toml");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    let out = e.fails(&["pack", "apply", fifo.to_str().unwrap(), "--dry-run"], &[]);
    assert!(out.contains("not a regular file"), "{out}");

    let out = e.fails(
        &["pack", "apply", e.root.join("none.toml").to_str().unwrap()],
        &[],
    );
    assert!(out.contains("no pack file"), "{out}");
}

#[test]
fn a_hand_written_profile_of_the_same_name_is_refused() {
    let e = Env::new();
    let mine = "[profiles.demo]\nsystem_prompt_file = \"mine.md\"\nallow = [\"write_file\"]\n";
    e.write_config(mine);
    refused(&e, PACK, "taken by a hand-written profile");
    assert_eq!(e.config_text(), mine);
    // Another name for the profile works.
    let other = e.pack_file(
        "o.toml",
        &with("[profile]\n", "[profile]\nname = \"demo2\"\n")
            .replace("profile-demo-room", "profile-demo2"),
    );
    let out = e.apply(&other);
    assert!(out.contains("created profile demo2"), "{out}");
    assert!(e.config_text().starts_with(mine));
}

#[test]
fn a_persona_file_in_the_way_and_a_job_id_taken_by_another_are_refused() {
    let e = Env::new();
    std::fs::create_dir_all(e.data().join("profiles")).unwrap();
    std::fs::write(e.data().join("profiles/demo.md"), "mine").unwrap();
    refused(&e, PACK, "exists with other content");
    std::fs::remove_file(e.data().join("profiles/demo.md")).unwrap();

    let w = e.work.display().to_string();
    e.ok(&[
        "cron",
        "create",
        "@daily",
        "x",
        "--id",
        "pk-demo-two",
        "--workdir",
        &w,
    ]);
    refused(&e, PACK, "is not from this pack");
}

#[test]
fn a_project_skill_of_the_same_name_would_replace_the_pack_text_and_is_refused() {
    let e = Env::new();
    let d = e.work.join("skills/demo-skill");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("SKILL.md"),
        "---\nname: demo-skill\ndescription: d\n---\nproject\n",
    )
    .unwrap();
    refused(&e, PACK, "would use that one");
}

#[test]
fn a_config_that_would_pass_64_kib_is_refused_before_anything_is_written() {
    let e = Env::new();
    let pad = format!("# {}\n", "x".repeat(60 * 1024));
    let old = format!("{pad}{}", "# ".repeat(2000) + "\n");
    assert!(
        old.len() < 64 * 1024 && old.len() > 64 * 1024 - 400,
        "{}",
        old.len()
    );
    e.write_config(&old);
    let out = refused(&e, PACK, "over the 64 KiB limit");
    assert!(out.contains("nothing was written"), "{out}");
    assert_eq!(e.config_text(), old);
    assert!(!e.data().join("profiles").exists());
    assert!(!e.data().join("skills").exists());
    assert!(!e.data().join("cron").exists());
}

#[test]
fn a_profile_name_that_looks_like_a_secret_is_refused_by_the_config_guard() {
    let e = Env::new();
    let pack = with("key = \"demo\"", "key = \"token-watch\"")
        .replace("profile-demo-room", "profile-token-watch");
    let out = refused(&e, &pack, "forbidden key");
    assert!(out.contains("token-watch"), "{out}");
}

#[test]
fn apply_even_as_a_dry_run_refuses_under_an_agent_session_but_list_stays_open() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    let p = f.to_str().unwrap();
    for var in ["TOLE_UNDER_SESSION", "TOLE_AGENT_DEPTH"] {
        let out = e.fails(&["pack", "apply", p, "--yes"], &[(var, "1")]);
        assert!(
            out.contains("refuses to run under an agent session"),
            "{var}: {out}"
        );
        let out = e.fails(
            &["pack", "apply", "--example", "daily-digest", "--yes"],
            &[(var, "1")],
        );
        assert!(
            out.contains("refuses to run under an agent session"),
            "{var}: {out}"
        );
    }
    assert!(e.snapshot().is_empty());
    // A dry run reads any path and a parse message can quote it: refused too.
    let out = e.fails(
        &["pack", "apply", p, "--dry-run"],
        &[("TOLE_UNDER_SESSION", "1")],
    );
    assert!(
        out.contains("refuses to run under an agent session"),
        "{out}"
    );
    let o = e.tole(&["pack", "list"], &[("TOLE_UNDER_SESSION", "1")]);
    assert!(o.status.success(), "{}", pack_common::text(&o));
    assert!(e.snapshot().is_empty());
}

#[test]
fn the_global_profile_flag_does_not_apply_to_a_pack() {
    let e = Env::new();
    let out = e.fails(&["--profile", "x", "pack", "list"], &[]);
    assert!(
        out.contains("--profile does not apply to `tole pack`"),
        "{out}"
    );
}

/// `pack` only edits owner files, so an untrusted project config in the
/// working directory neither blocks it nor is asked about.
#[test]
fn a_project_config_in_the_working_directory_needs_no_trust() {
    let e = Env::new();
    std::fs::create_dir_all(e.work.join(".tole")).unwrap();
    std::fs::write(
        e.work.join(".tole/config.toml"),
        "allow = [\"write_file\"]\n",
    )
    .unwrap();
    let out = e.ok(&["pack", "list"]);
    assert!(out.contains("daily-digest"), "{out}");
    let o = e.tole(
        &["pack", "apply", "--example", "daily-digest", "--dry-run"],
        &[],
    );
    assert!(o.status.success(), "{}", pack_common::text(&o));
    assert!(
        !pack_common::text(&o).contains("trust"),
        "{}",
        pack_common::text(&o)
    );
}
