//! Unit tests of `config/profile.rs`.

use super::*;

fn tmp(tag: &str) -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new(&format!("tole-profile-{tag}"))
}

fn cfg(src: &str) -> Config {
    crate::config::parse(src, Path::new("user.toml")).unwrap()
}

const TWO: &str = r#"
[profiles.coder]
system_prompt_file = "coder.md"
allow = ["write_*"]
skills = ["skills/rust/SKILL.md", "~/shared/SKILL.md"]
grants = ["GITHUB_TOKEN", "NGINJEN_API_KEY"]
[profiles.coder.models]
light = "small-model"
standard = "mid-model"
heavy = "big-model"
advisor = "wise-model"
default = "heavy"

[profiles.reviewer]
system_prompt_file = "missing-on-purpose.md"
"#;

#[test]
fn resolving_one_profile_reads_only_its_persona() {
    let d = tmp("one");
    std::fs::write(d.join("coder.md"), "You write code.").unwrap();
    let home = d.join("home");
    let p = Profile::resolve(&cfg(TWO), "coder", Some(&d), Some(&home)).unwrap();
    assert_eq!(p.system_prompt.as_deref(), Some("You write code."));
    assert_eq!(p.allow, vec!["write_*"]);
    assert_eq!(p.memory_room, "profile-coder");
    assert_eq!(
        p.skills,
        vec![d.join("skills/rust/SKILL.md"), home.join("shared/SKILL.md")]
    );
    assert_eq!(
        p.model.as_deref(),
        Some("big-model"),
        "default tier = heavy"
    );
    assert_eq!(p.models.advisor.as_deref(), Some("wise-model"));
    // Dormant: `reviewer` names a persona file that does not exist, and
    // resolving `coder` never touched it.
    let err = Profile::resolve(&cfg(TWO), "reviewer", Some(&d), Some(&home)).unwrap_err();
    assert!(err.contains("missing-on-purpose.md"), "{err}");
}

#[test]
fn unknown_profiles_name_the_defined_ones() {
    let e = Profile::resolve(&cfg(TWO), "writer", None, None).unwrap_err();
    assert_eq!(e, "unknown profile `writer` (defined: coder, reviewer)");
    let e = Profile::resolve(&Config::default(), "writer", None, None).unwrap_err();
    assert!(e.contains("defines no profiles"), "{e}");
}

#[test]
fn a_minimal_profile_has_defaults_and_no_model() {
    let p = Profile::resolve(&cfg("[profiles.min]\n"), "min", None, None).unwrap();
    assert_eq!(p.system_prompt, None);
    assert!(p.allow.is_empty() && p.skills.is_empty() && p.grants.is_empty());
    assert_eq!(p.memory_room, "profile-min");
    assert_eq!(p.model, None);
}

#[test]
fn the_advisor_is_declared_per_profile_with_a_use_cap() {
    let src = "[profiles.a]\nadvisor_max_uses = 5\n[profiles.a.models]\nstandard = \"m\"\n\
                   advisor = \"wise\"\n[profiles.b.models]\nstandard = \"m\"\nadvisor = \"wise\"\n\
                   [profiles.c.models]\nstandard = \"m\"\n";
    let c = cfg(src);
    let a = Profile::resolve(&c, "a", None, None).unwrap();
    assert_eq!(
        (a.advisor.as_deref(), a.advisor_max_uses),
        (Some("wise"), 5)
    );
    let b = Profile::resolve(&c, "b", None, None).unwrap();
    assert_eq!(
        b.advisor_max_uses,
        tole_core::advisor::DEFAULT_MAX_USES,
        "default cap"
    );
    assert_eq!(Profile::resolve(&c, "c", None, None).unwrap().advisor, None);
    // Load-time errors name the remedy.
    for (bad, want) in [
        (
            "[profiles.a]\nadvisor_max_uses = 0\n[profiles.a.models]\nadvisor = \"w\"\n",
            "advisor_max_uses must be 1 to 20",
        ),
        (
            "[profiles.a]\nadvisor_max_uses = 21\n[profiles.a.models]\nadvisor = \"w\"\n",
            "advisor_max_uses must be 1 to 20",
        ),
        (
            "[profiles.a]\nadvisor_max_uses = 2\n",
            "profiles.a.models.advisor is not set",
        ),
        (
            "[profiles.a.models]\nadvisor = \"  \"\n",
            "profiles.a.models.advisor is blank",
        ),
    ] {
        let e = crate::config::parse(bad, Path::new("user.toml"))
            .unwrap_err()
            .to_string();
        assert!(e.contains(want), "{bad}: {e}");
    }
}

#[test]
fn doctor_names_the_profiles_with_an_advisor_never_the_model() {
    let c = cfg(
        "[profiles.a]\nadvisor_max_uses = 5\n[profiles.a.models]\nstandard = \"m\"\n\
             advisor = \"wise-model\"\n[profiles.z.models]\nstandard = \"m\"\n\
             advisor = \"wise-model\"\n[profiles.n]\n",
    );
    let text = advisor_doctor_lines(&c).join("\n");
    assert!(
        text.contains("advisor: a (5 uses per run), z (3 uses per run)"),
        "{text}"
    );
    assert!(
        !text.contains("wise-model") && !text.contains(" n "),
        "{text}"
    );
    let off = advisor_doctor_lines(&Config::default()).join("\n");
    assert!(off.contains("advisor: off"), "{off}");
}

#[test]
fn doctor_lists_serve_profiles_by_name_never_their_contents() {
    let c = cfg(
        "[profiles.kai]\nsystem_prompt_file = \"SECRET-PERSONA.md\"\n\
             allow = [\"write_file\", \"run_command\"]\nmemory_room = \"room.k\"\n\
             [profiles.kai.models]\nstandard = \"hidden-model\"\n[profiles.ana]\n",
    );
    let line = serve_profiles_doctor_line(&c).unwrap();
    assert_eq!(
        line,
        "serve profiles: ana (room profile-ana, 0 allow), kai (room room.k, 2 allow)"
    );
    for secret in ["SECRET-PERSONA", "write_file", "hidden-model"] {
        assert!(!line.contains(secret), "{line}");
    }
    assert_eq!(serve_profiles_doctor_line(&Config::default()), None);
}

#[test]
fn standard_is_the_default_tier() {
    let p = Profile::resolve(
        &cfg("[profiles.a.models]\nlight = \"s\"\nstandard = \"m\"\n"),
        "a",
        None,
        None,
    )
    .unwrap();
    assert_eq!(p.model.as_deref(), Some("m"));
}

#[test]
fn granted_secrets_are_the_intersection_with_the_parent() {
    let p = Profile::resolve(
        &cfg("[profiles.a]\ngrants = [\"A_TOKEN\", \"B_KEY\"]\n"),
        "a",
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        p.granted(&["B_KEY".into(), "C_SECRET".into()]),
        vec!["B_KEY".to_string()]
    );
    assert!(
        p.granted(&[]).is_empty(),
        "no parent grant, nothing granted"
    );
}

#[test]
fn oversized_or_unreadable_personas_are_errors() {
    let d = tmp("big");
    std::fs::write(d.join("big.md"), "x".repeat(MAX_PERSONA_BYTES as usize + 1)).unwrap();
    let c = cfg("[profiles.a]\nsystem_prompt_file = \"big.md\"\n");
    let e = Profile::resolve(&c, "a", Some(&d), None).unwrap_err();
    assert!(e.contains("larger than the 64 KiB limit"), "{e}");
    let c = cfg("[profiles.a]\nsystem_prompt_file = \"rel.md\"\n");
    let e = Profile::resolve(&c, "a", None, None).unwrap_err();
    assert!(e.contains("cannot resolve"), "{e}");
}
