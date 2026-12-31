use super::*;

fn bound(text: &str, server: &str, profile: &str) -> String {
    let new = with_binding(text, server, profile);
    let cfg = crate::config::parse(&new, Path::new("c.toml")).unwrap();
    let sb = cfg.sandbox.unwrap();
    assert_eq!(
        sb.servers.unwrap()[server].profile.as_deref(),
        Some(profile),
        "{new}"
    );
    new
}

#[test]
fn appends_a_table_after_a_file_without_a_final_newline() {
    let new = bound("model = \"m\"", "gh", "strict");
    assert_eq!(
        new,
        "model = \"m\"\n\n[sandbox.servers.gh]\nprofile = \"strict\"\n"
    );
}

#[test]
fn edits_the_profile_line_of_an_existing_table_and_keeps_its_neighbours() {
    let old =
        "[sandbox.servers.a]\nprofile = \"server\"\n[sandbox.servers.b]\nprofile = \"server\"\n";
    let new = bound(old, "b", "strict");
    assert_eq!(
        new,
        "[sandbox.servers.a]\nprofile = \"server\"\n[sandbox.servers.b]\nprofile = \"strict\"\n"
    );
}

#[test]
fn inserts_the_profile_into_a_table_that_has_none_and_reads_quoted_headers() {
    let new = bound("[ sandbox.servers.\"a\" ]\n# note\n", "a", "strict");
    assert_eq!(
        new,
        "[ sandbox.servers.\"a\" ]\nprofile = \"strict\"\n# note\n"
    );
    let new = bound("[sandbox.servers.a]", "a", "strict");
    assert_eq!(new, "[sandbox.servers.a]\nprofile = \"strict\"\n");
}

#[test]
fn a_name_that_is_not_a_bare_key_is_quoted() {
    let new = bound("", "my.srv", "strict");
    assert!(new.contains("[sandbox.servers.\"my.srv\"]"), "{new}");
}

#[test]
fn a_connection_key_is_reduced_to_the_server_name() {
    assert_eq!(server_name("gh@/w/x").unwrap(), "gh");
    assert_eq!(server_name("gh").unwrap(), "gh");
    assert!(server_name("@/w").is_err());
    assert!(server_name("").is_err());
}
