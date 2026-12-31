//! `[approvals.auto]` (#995): off by default, user layer only, checked ranges.

use super::*;
use crate::approvals::auto::AutoPolicy;
use crate::config::{approvals_ignored_warning, layered, parse, render_with};
use std::path::Path;

fn cfg(src: &str) -> Result<Config, String> {
    parse(src, Path::new("c.toml")).map_err(|e| e.to_string())
}

const ON: &str = "[approvals.auto]\nenabled = true\npaths = [\"docs/**/*.md\"]\n\
                  [profiles.a.models]\nstandard = \"m\"\n[profiles.a.approvals_auto]\nenabled = true\n";

#[test]
fn it_is_off_unless_the_table_and_a_profile_turn_it_on() {
    for off in [
        "",
        "[approvals]\n",
        "[approvals.auto]\n",
        "[approvals.auto]\nenabled = true\n",
        "[profiles.a.approvals_auto]\nenabled = true\n",
        "[approvals.auto]\nenabled = false\n[profiles.a.approvals_auto]\nenabled = true\n",
        "[approvals.auto]\nenabled = true\n[profiles.a.approvals_auto]\nenabled = false\n",
        "[approvals.auto]\nenabled = true\n[profiles.a.approvals_auto]\n",
    ] {
        assert!(
            AutoPolicy::from_config(&cfg(off).unwrap()).is_none(),
            "{off}"
        );
    }
    let p = AutoPolicy::from_config(&cfg(ON).unwrap()).unwrap();
    assert_eq!(p.after.as_secs(), 600);
    assert_eq!(p.judge_timeout.as_secs(), 60);
    assert_eq!((p.max_per_session, p.max_per_hour), (10, 30));
}

/// A cloned repository's config turns nothing on: not the table, and not the
/// profile's half of it.
#[test]
fn a_project_config_cannot_set_it() {
    let project = cfg(ON).unwrap();
    let merged = layered(&project, &Config::default());
    assert_eq!(merged.approvals, None);
    assert!(AutoPolicy::from_config(&merged).is_none());
    let user = cfg("[approvals.auto]\nenabled = true\nafter_secs = 700\n").unwrap();
    let merged = layered(&project, &user);
    assert_eq!(merged.approvals, user.approvals);
    assert!(AutoPolicy::from_config(&merged).is_none(), "no profile");
    assert!(approvals_ignored_warning("p.toml").contains("user config"));
    let shown = render_with(&project, crate::config::PROJECT_TAG, &Default::default());
    let line = shown.iter().find(|l| l.starts_with("approvals")).unwrap();
    assert!(line.contains("IGNORED"), "{line}");
}

#[test]
fn values_outside_their_range_stop_the_load() {
    let with = |line: &str| cfg(&format!("[approvals.auto]\n{line}\n"));
    for good in [
        "after_secs = 300",
        "after_secs = 780",
        "after_secs = 835\njudge_timeout_secs = 5",
        "judge_timeout_secs = 120",
        "same_provider_only = true",
        "model = \"small-model\"",
        "classes = []",
        "paths = [\"docs/*.md\", \"CHANGELOG.md\"]",
    ] {
        assert!(with(good).is_ok(), "{good}: {:?}", with(good));
    }
    for bad in [
        "after_secs = 299",
        "after_secs = 781",
        "after_secs = 721\njudge_timeout_secs = 120",
        "judge_timeout_secs = 4",
        "judge_timeout_secs = 121",
        "same_provider_only = false",
        "model = \"advisor\"",
        "model = \" \"",
        "classes = [\"run_command\"]",
        "classes = [\"all\"]",
        "paths = [\"**\"]",
        "paths = [\"/etc/*\"]",
        "paths = [\"../x\"]",
        "max_per_session = 0",
        "max_per_session = 101",
        "max_per_hour = 0",
        "max_per_hour = 601",
        "approve_everything = true",
    ] {
        assert!(with(bad).is_err(), "{bad}");
    }
    assert!(cfg("[profiles.a.approvals_auto]\npaths = []\n").is_err());
}

#[test]
fn the_lines_name_the_judge_the_gap_and_the_shared_model() {
    let classes = [AutoClass::WorkspaceEdit];
    let show =
        |src: &str| lines_for(&cfg(src).unwrap(), Some(("api.example", "m")), &classes).join("\n");
    assert_eq!(show(""), "");
    assert!(show("[approvals.auto]\n").contains("off"));
    assert!(show("[approvals.auto]\nenabled = true\n").contains("no profile"));
    let on = show(ON);
    assert!(on.contains("the judge runs after 600 s"), "{on}");
    assert!(on.contains("judge of a: m @ api.example"), "{on}");
    assert!(on.contains("the session's own model"), "{on}");
    let named = show(&ON.replace(
        "enabled = true\npaths",
        "enabled = true\nmodel = \"j\"\npaths",
    ));
    assert!(named.contains("judge of a: j @"), "{named}");
    assert!(!named.contains("warning"), "{named}");
}

/// While no class is released the owner is told that the keys do nothing.
#[test]
fn a_version_without_a_class_says_that_it_has_no_effect() {
    let lines = auto_lines(&cfg(ON).unwrap(), Some(("api.example", "m")));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("without effect") && lines[0].contains("no judge runs"));
    assert!(auto_lines(&cfg("[approvals.auto]\n").unwrap(), None)[0].contains("off"));
}

/// The sample of the design note is what an owner would paste: it loads as it stands,
/// and is off.
#[test]
fn the_documented_sample_loads() {
    let doc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/approval-auto-mode.md");
    let doc = std::fs::read_to_string(doc).unwrap();
    let sample = doc.split("```toml\n").nth(1).unwrap();
    let sample = sample.split("```").next().unwrap();
    assert!(sample.contains("[approvals.auto]"), "{sample}");
    let on = |src: &str| {
        let cfg = cfg(src).unwrap_or_else(|e| panic!("{e}"));
        AutoPolicy::from_config(&cfg).is_some()
    };
    assert!(!on(sample));
    assert!(on(&sample.replacen("enabled = false", "enabled = true", 1)));
}

/// A repository does not choose who answers the judge's call: not the endpoint, and not
/// the model of a judge that nobody named.
#[test]
fn a_provider_from_a_project_config_keeps_it_off() {
    use crate::config_apply::Settings;
    let key = |name: &str| (name == "TOLE_API_KEY").then(|| "k".to_string());
    let full = |name: &str| Some(format!("{name}-from-env"));
    let why = |project: &str, user: &str, env: &dyn Fn(&str) -> Option<String>| {
        let user = cfg(user).unwrap();
        let fill = Settings::fill_from(&layered(&cfg(project).unwrap(), &user));
        refused(&user, from_project(&fill, env))
    };
    let bare = ON.replace("[profiles.a.models]\nstandard = \"m\"\n", "");
    let url = "base_url = \"https://x.example/v1\"\n";
    let own = format!("base_url = \"https://own.example/v1\"\nmodel = \"m\"\n{bare}");
    // The endpoint of the repository, whoever names the model.
    let said = why(url, &own, &key).unwrap();
    assert!(
        said.contains("base_url") && said.contains("project config"),
        "{said}"
    );
    assert_eq!(why("", &own, &key), None, "the owner's");
    assert_eq!(why(url, &own, &full), None, "the environment wins");
    assert_eq!(why(url, "", &key), None, "nothing to refuse");
    // The model of the repository, only when a judge would use it.
    let model = "model = \"theirs\"\n";
    let said = why(model, &own, &key).unwrap();
    assert!(said.contains("profile a's judge"), "{said}");
    let with_url = |rest: &str| format!("base_url = \"https://own.example/v1\"\n{rest}");
    assert_eq!(why(model, &with_url(ON), &key), None, "the profile's model");
    let named = bare.replace(
        "enabled = true\npaths",
        "enabled = true\nmodel = \"j\"\npaths",
    );
    assert_eq!(why(model, &with_url(&named), &key), None, "a named judge");
}
