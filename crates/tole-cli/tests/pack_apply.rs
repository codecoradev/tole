//! #1394 end-to-end with the REAL binary: `tole pack apply` creates a profile,
//! its persona file, unapproved skills and PAUSED jobs; applying again opens
//! what exists and changes no byte; the user config keeps its comments.
//!
//! Hermetic: `CODECORA_HOME` is the test's own home (see `pack_common`).
#![cfg(all(unix, feature = "shell-tools"))]

mod common;
mod pack_common;
use pack_common::{with, Env, PACK};

#[test]
fn dry_run_shows_the_plan_and_changes_nothing() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    let out = e.ok(&["pack", "apply", f.to_str().unwrap(), "--dry-run"]);
    assert!(out.contains("You are the demo persona."), "{out}");
    assert!(out.contains("Do the demo."), "{out}");
    assert!(
        out.contains("job pk-demo-one: create, saved PAUSED"),
        "{out}"
    );
    assert!(out.contains("schedule: 0 8 * * 1-5 (UTC)"), "{out}");
    assert!(out.contains("dry run: nothing was changed"), "{out}");
    assert!(e.snapshot().is_empty(), "{:?}", e.snapshot());
    assert!(!e.data().exists());
}

#[test]
fn apply_creates_the_profile_the_skill_and_paused_jobs() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    let out = e.apply(&f);
    let persona = e.data().join("profiles/demo.md");
    assert!(out.contains("created profile demo"), "{out}");
    assert!(out.contains("wrote skill demo-skill (not approved; run: tole skills approve demo-skill --hash sha256:"), "{out}");
    assert!(out.contains("created job pk-demo-one (paused)"), "{out}");
    assert!(out.contains("created job pk-demo-two (paused)"), "{out}");
    assert!(out.contains("tole cron resume pk-demo-one"), "{out}");
    assert!(out.contains("tole cron resume pk-demo-two"), "{out}");
    assert!(out.contains("set [profiles.demo.models] yourself"), "{out}");
    assert_eq!(
        std::fs::read_to_string(&persona).unwrap(),
        "You are the demo persona.\n"
    );

    // The profile table has the persona and the room: nothing that grants.
    let cfg = e.config_text();
    let table = cfg.split("[profiles.demo]\n").nth(1).unwrap();
    assert_eq!(
        table,
        format!(
            "system_prompt_file = {:?}\nmemory_room = \"profile-demo-room\"\n",
            persona.display().to_string()
        )
    );
    for key in ["allow", "grants", "skills", "models", "paused"] {
        assert!(!table.contains(key), "{key} in {table}");
    }

    // The skill is text on disk, not approved.
    let skill = e.data().join("skills/demo-skill/SKILL.md");
    assert!(std::fs::read_to_string(skill)
        .unwrap()
        .contains("Do the demo."));
    let listed = e.ok(&["skills", "list"]);
    assert!(listed.contains("demo-skill  not approved"), "{listed}");

    // Both jobs: paused, saved by the CLI, marked with the pack name, bound to
    // the profile; the skill is named, never a path.
    for (id, name) in [
        ("pk-demo-one", "pack:demo/one"),
        ("pk-demo-two", "pack:demo/two"),
    ] {
        let j = e.job(id);
        assert_eq!(j["paused"], true, "{j}");
        assert_eq!(j["removed"], false, "{j}");
        assert_eq!(j["created_by"], "cli", "{j}");
        assert_eq!(j["name"], name, "{j}");
        assert_eq!(j["profile"], "demo", "{j}");
        assert_eq!(j["mode"], "agent", "{j}");
        assert!(j.get("enabled_by").is_none(), "{j}");
        assert!(j.get("allow").is_none(), "{j}");
    }
    let one = e.job("pk-demo-one");
    assert_eq!(one["skills"], serde_json::json!(["demo-skill"]));
    assert_eq!(one["deliver"], serde_json::json!(["log"]));
    assert_eq!(one["max_steps"], 4);
    assert_eq!(one["timezone"], "UTC");
    assert_eq!(
        one["workdir"],
        e.work.canonicalize().unwrap().display().to_string()
    );
    let list = e.ok(&["cron", "list"]);
    assert_eq!(list.matches(" paused ").count(), 2, "{list}");
}

#[test]
fn applying_again_opens_everything_and_changes_no_byte() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    e.apply(&f);
    let before = e.snapshot();
    let out = e.apply(&f);
    assert!(out.contains("opened existing profile demo"), "{out}");
    assert!(out.contains("opened existing skill demo-skill"), "{out}");
    assert!(out.contains("opened existing job pk-demo-one"), "{out}");
    assert!(out.contains("opened existing job pk-demo-two"), "{out}");
    for word in ["created ", "wrote "] {
        assert!(!out.contains(word), "{word}: {out}");
    }
    assert_eq!(e.snapshot(), before, "a second apply changed a file");
}

#[test]
fn an_existing_object_is_never_changed_even_when_the_pack_differs() {
    let e = Env::new();
    e.apply(&e.pack_file("p.toml", PACK));
    let before = e.snapshot();
    let edited = with("Say hello.", "Say hello twice.").replace("Do the demo.", "Do it again.");
    let out = e.apply(&e.pack_file("q.toml", &edited));
    assert!(
        out.contains("opened existing job pk-demo-one (schedule, time zone or prompt differs"),
        "{out}"
    );
    assert!(
        out.contains("opened existing skill demo-skill (the file is not the pack's text)"),
        "{out}"
    );
    assert_eq!(e.snapshot(), before);
}

#[test]
fn the_config_keeps_its_comments_and_gains_exactly_the_table() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let old = "# my settings\nmodel = \"m\" # keep\n\n[cron]\n# a note\nmax_concurrent = 2";
    e.write_config(old);
    std::fs::set_permissions(e.config(), std::fs::Permissions::from_mode(0o640)).unwrap();
    e.apply(&e.pack_file("p.toml", PACK));
    let new = e.config_text();
    let persona = e.data().join("profiles/demo.md");
    let expected = format!(
        "{old}\n\n# written by `tole pack apply` (pack demo): persona and memory room only; no \
         allow, grants or models\n[profiles.demo]\nsystem_prompt_file = {:?}\nmemory_room = \
         \"profile-demo-room\"\n",
        persona.display().to_string()
    );
    assert_eq!(new, expected);
    let mode = std::fs::metadata(e.config()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "the mode of the old file is kept");
    let leftovers: Vec<_> = std::fs::read_dir(e.data())
        .unwrap()
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().contains(".pack-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_new_config_file_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    e.apply(&e.pack_file("p.toml", PACK));
    let mode = std::fs::metadata(e.config()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn a_partial_apply_is_completed_by_running_it_again() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    e.apply(&f);
    // Stop "half way": the persona and skill files are there, the profile
    // table and the jobs are not.
    e.write_config("");
    std::fs::remove_dir_all(e.data().join("cron")).unwrap();
    let out = e.apply(&f);
    assert!(out.contains("created profile demo"), "{out}");
    assert!(out.contains("opened existing skill demo-skill"), "{out}");
    assert!(out.contains("created job pk-demo-one (paused)"), "{out}");
    assert!(out.contains("created job pk-demo-two (paused)"), "{out}");
    assert!(e.config_text().contains("[profiles.demo]"));
}

#[test]
fn a_removed_job_is_created_again_and_the_other_is_left() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    e.apply(&f);
    e.ok(&["cron", "remove", "pk-demo-one"]);
    let out = e.apply(&f);
    assert!(out.contains("created job pk-demo-one (paused)"), "{out}");
    assert!(out.contains("opened existing job pk-demo-two"), "{out}");
    assert_eq!(e.job("pk-demo-one")["removed"], false);
    assert_eq!(e.job("pk-demo-one")["paused"], true);
}

#[test]
fn nothing_to_create_does_not_ask() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    e.apply(&f);
    // No --yes and a closed stdin: it would be a "no" if it asked.
    let out = e.ok(&[
        "pack",
        "apply",
        f.to_str().unwrap(),
        "--workdir",
        e.work.to_str().unwrap(),
    ]);
    assert!(out.contains("opened existing job pk-demo-two"), "{out}");
}

#[test]
fn without_yes_a_closed_stdin_is_a_no_and_nothing_is_written() {
    let e = Env::new();
    let f = e.pack_file("p.toml", PACK);
    let out = e.fails(&["pack", "apply", f.to_str().unwrap()], &[]);
    assert!(out.contains("Apply this pack? [y/N]"), "{out}");
    assert!(out.contains("not applied"), "{out}");
    assert!(e.snapshot().is_empty());
}

#[test]
fn list_shows_what_is_applied_and_the_examples_apply() {
    let e = Env::new();
    let out = e.ok(&["pack", "list"]);
    assert!(
        out.contains(
            "daily-digest  Example: daily notes digest (read-only)  [profile no, jobs 0/1]"
        ),
        "{out}"
    );
    assert!(out.contains("release-checklist"), "{out}");
    let applied = e.ok(&[
        "pack",
        "apply",
        "--example",
        "daily-digest",
        "--yes",
        "--workdir",
        e.work.to_str().unwrap(),
    ]);
    assert!(
        applied.contains("created job pk-daily-digest-digest (paused)"),
        "{applied}"
    );
    assert!(
        applied.contains("wrote skill digest-format (not approved"),
        "{applied}"
    );
    let out = e.ok(&["pack", "list"]);
    assert!(out.contains("[profile yes, jobs 1/1]"), "{out}");
    e.apply(&e.pack_file("p.toml", PACK));
    let out = e.ok(&["pack", "list"]);
    assert!(
        out.contains("demo  (applied from a file)  [jobs 2]"),
        "{out}"
    );
}

#[test]
fn both_examples_parse_and_are_read_only() {
    let e = Env::new();
    for name in ["daily-digest", "release-checklist"] {
        let out = e.ok(&[
            "pack",
            "apply",
            "--example",
            name,
            "--dry-run",
            "--workdir",
            e.work.to_str().unwrap(),
        ]);
        assert!(out.contains("saved PAUSED"), "{out}");
        assert!(out.contains("Example:"), "{out}");
        assert!(!out.contains("allow ="), "{out}");
    }
    let out = e.fails(&["pack", "apply", "--example", "nope", "--dry-run"], &[]);
    assert!(out.contains("no example pack `nope`"), "{out}");
}
