//! Tests of the sensitive-file rules (#683), moved from `src/secrets/sensitive.rs`
//! so the crate's source stays under its size guard: they use the public API
//! only.

use serde_json::json;
use std::path::Path;
use tole_core::secrets::sensitive::*;

/// #683: the rule list `tole doctor` prints is the list the matcher uses.
/// Every glob matches a name made from it, and a name in every family
/// stays sensitive, so a rule cannot be added to one and not the other.
#[test]
fn the_builtin_rules_are_what_the_matcher_uses() {
    for g in BUILTIN_NAME_GLOBS {
        let sample = g.replace('*', "x");
        assert!(is_sensitive_name(&sample), "{g} -> {sample}");
        assert!(is_sensitive_name(&sample.to_ascii_uppercase()), "{g}");
    }
    for r in BUILTIN_PATH_RULES {
        assert!(
            is_sensitive_path(Path::new(r), Path::new(r)),
            "{r} is a path rule"
        );
    }
    let rules = builtin_rules();
    for n in [
        ".env",
        "a.env",
        "a.env.b",
        "a.pem",
        "a.key",
        "a.p12",
        "a.pfx",
        "a.jks",
        "a.keystore",
        "id_rsa",
        ".npmrc",
        ".netrc",
        "credentials",
        ".git-credentials",
        ".pgpass",
        ".htpasswd",
        ".pypirc",
        ".dockercfg",
        "kubeconfig",
        "a.tfvars",
        "secrets.yaml",
        "secrets.yml",
    ] {
        assert!(is_sensitive_name(n), "{n}");
        assert!(
            rules.iter().any(|g| glob_match(g, n)),
            "{n} is sensitive but not in the listed rules"
        );
    }
}

#[test]
fn sensitive_names_match_case_insensitively() {
    for n in [
        ".env",
        ".env.local",
        ".ENV.production",
        "server.pem",
        "TLS.KEY",
        "id_rsa",
        "id_ed25519",
        ".npmrc",
        ".NETRC",
    ] {
        assert!(is_sensitive_name(n), "{n}");
    }
    for n in [
        "env.rs",
        "notes.txt",
        "keyboard.rs",
        "my.envelope",
        "pem.rs",
        "",
        "npmrc",
    ] {
        assert!(!is_sensitive_name(n), "{n}");
    }
    // By the name asked OR the real path.
    assert!(is_sensitive_path(
        Path::new("notes.txt"),
        Path::new("/w/.env")
    ));
    assert!(is_sensitive_path(
        Path::new(".env"),
        Path::new("/w/plain.txt")
    ));
    assert!(!is_sensitive_path(Path::new("a.rs"), Path::new("/w/a.rs")));
}

#[test]
fn common_secret_files_are_sensitive() {
    for n in [
        "prod.env",
        "config.env",
        "Prod.ENV",
        "app.env.local",
        "credentials",
        ".git-credentials",
        ".pgpass",
        ".htpasswd",
        ".pypirc",
        ".dockercfg",
        "kubeconfig",
        "secrets.yaml",
        "secrets.yml",
        "terraform.tfvars",
        "prod.auto.tfvars",
        "cert.p12",
        "client.pfx",
        "app.jks",
        "release.keystore",
    ] {
        assert!(is_sensitive_name(n), "{n}");
    }
    for n in [
        "secrets.yaml.rs",
        "credentials.rs",
        "tfvars.md",
        "my.envelope",
    ] {
        assert!(!is_sensitive_name(n), "{n}");
    }
    assert!(is_sensitive_path(
        Path::new(".docker/config.json"),
        Path::new("/w/.docker/config.json")
    ));
    assert!(!is_sensitive_path(
        Path::new("app/config.json"),
        Path::new("/w/app/config.json")
    ));
    // Binary stores are one marker, never line by line.
    assert_eq!(
        redact_content(Path::new("a.p12"), Path::new("/w/a.p12"), "x=1\n"),
        REDACTED
    );
    // The diff filter and search hits use the same rule.
    let d = "diff --git a/prod.env b/prod.env\n@@ -1 +1 @@\n-A=1\n+A=2\n";
    assert!(!redact_diff(d).contains("A=2"));
    let mut v = json!({"file": "deploy/prod.env:1", "text": "A=2"});
    redact_hits(&mut v);
    assert_eq!(v["text"], json!(REDACTED));
}

#[test]
fn extra_globs_extend_the_rule() {
    assert!(glob_match("vault-*.json", "vault-prod.json"));
    assert!(glob_match("a*b*c", "aXbYc"));
    assert!(!glob_match("a*b*c", "acb"));
    assert!(!glob_match("*.secret", "x.secrets"));
    assert!(glob_match("exact", "exact") && !glob_match("exact", "exact2"));
    set_extra(vec!["Vault-*.JSON".into(), "*.secret".into()]);
    let hit = is_sensitive_name("vault-prod.json") && is_sensitive_name("db.SECRET");
    let miss = !is_sensitive_name("vault.json");
    set_extra(Vec::new());
    assert!(hit && miss);
    assert!(!is_sensitive_name("vault-prod.json"));
}

#[test]
fn env_lines_keep_their_keys_and_key_files_become_one_marker() {
    let env = "# db\nexport DB_PASSWORD=hunter2hunter2\n\nAPI_KEY = abc=def\r\nplain secret line\n";
    let got = redact_content(Path::new(".env"), Path::new("/w/.env"), env);
    assert_eq!(
        got,
        "«redacted»\nexport DB_PASSWORD=«redacted»\n\nAPI_KEY=«redacted»\r\n«redacted»\n"
    );
    assert!(!got.contains("hunter2") && !got.contains("abc"));
    let pem = "key material line one\nline two\n";
    assert_eq!(
        redact_content(Path::new("x"), Path::new("/w/tls.pem"), pem),
        REDACTED
    );
}

#[test]
fn a_diff_hides_only_the_hunks_of_sensitive_files() {
    let diff = "diff --git a/src/a.rs b/src/a.rs\n@@ -1 +1 @@ fn a\n-old\n+new\n\
                diff --git a/.env b/.env\nindex 1..2 100644\n--- a/.env\n+++ b/.env\n\
                @@ -1,2 +1,2 @@ TOKEN=ctx-leak\n-TOKEN=old-secret\n+TOKEN=new-secret\n KEEP=x\n\
                \\ No newline at end of file\n";
    let got = redact_diff(diff);
    assert!(got.contains("-old\n+new\n"), "{got}");
    assert!(
        got.contains("--- a/.env\n+++ b/.env\n@@ -1,2 +1,2 @@\n"),
        "{got}"
    );
    assert!(
        got.contains("-«redacted»\n+«redacted»\n «redacted»\n"),
        "{got}"
    );
    for leak in ["old-secret", "new-secret", "ctx-leak", "KEEP"] {
        assert!(!got.contains(leak), "{leak}: {got}");
    }
}

#[test]
fn search_hits_in_sensitive_files_lose_their_text() {
    let mut v = json!({"results": [
        {"file": "src/main.rs:3", "snippet": "fn main()"},
        {"path": "config/.env.local:2", "snippet": "TOKEN=leaky", "ctx": {"lines": ["A=b"]}}
    ]});
    redact_hits(&mut v);
    assert_eq!(v["results"][0]["snippet"], json!("fn main()"));
    assert_eq!(v["results"][1]["path"], json!("config/.env.local:2"));
    assert_eq!(v["results"][1]["snippet"], json!(REDACTED));
    assert_eq!(v["results"][1]["ctx"]["lines"][0], json!(REDACTED));
}
