//! The secrets part of `tole doctor` (#595, #683). Included by `src/doctor.rs`.

use super::secrets_lines;

#[test]
fn the_secrets_report_names_secrets_and_their_tools_never_values() {
    let env: Vec<(String, String)> = [
        ("GITHUB_TOKEN", "ghp-value-0001"),
        ("NPM_TOKEN", "npm-value-0002"),
        ("AWS_SECRET_ACCESS_KEY", "aws-value-0003"),
        ("PATH", "/usr/bin"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let release = tole_core::secret_release::Release::default()
        .with("NPM_TOKEN", ["run_command".to_string()]);
    let text = secrets_lines(&env, &release).join("\n");
    for v in ["ghp-value", "npm-value", "aws-value"] {
        assert!(!text.contains(v), "a value leaked: {text}");
    }
    assert!(
        text.contains("- GITHUB_TOKEN: gh, git, hook, mcp"),
        "{text}"
    );
    assert!(
        text.contains("! NPM_TOKEN: run_command (every command"),
        "{text}"
    );
    assert!(text.contains("AWS_SECRET_ACCESS_KEY: no tool"), "{text}");
    assert!(
        text.contains("! children of run_command, job_start and cron receive: NPM_TOKEN"),
        "{text}"
    );
    assert!(
        text.contains("receives its provider keys and: GITHUB_TOKEN, NPM_TOKEN"),
        "{text}"
    );
    assert!(text.contains("read_file_raw"), "{text}");
    assert!(!text.contains("PATH"), "{text}");
    // The defaults: nothing reaches a model command.
    let text = secrets_lines(&env[..1], &tole_core::secret_release::Release::default()).join("\n");
    assert!(
        text.contains("✓ children of run_command, job_start and cron receive: no secret"),
        "{text}"
    );
}

/// #683: the sensitive-files line is derived from `sensitive.rs`, so a
/// rule added there shows in `tole doctor` (the old text listed six).
#[test]
fn the_sensitive_files_line_lists_every_builtin_rule() {
    let text = secrets_lines(&[], &tole_core::secret_release::Release::default()).join("\n");
    let line = text
        .lines()
        .find(|l| l.contains("sensitive files"))
        .unwrap_or_else(|| panic!("no sensitive files line: {text}"));
    for rule in tole_core::sensitive::builtin_rules() {
        assert!(line.contains(rule), "{rule} missing from: {line}");
    }
    for rule in ["*.env", "credentials", ".pgpass", "kubeconfig", "*.tfvars"] {
        assert!(line.contains(rule), "{rule} missing from: {line}");
    }
}
