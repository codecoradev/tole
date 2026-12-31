use super::{helper_mcp_servers, merge_mcp_specs};

#[test]
fn auto_spec_appended_when_no_explicit() {
    let merged = merge_mcp_specs(&[], false, vec!["cora=cora mcp".into()]);
    assert_eq!(merged, vec!["cora=cora mcp".to_string()]);
}

#[test]
fn explicit_same_name_wins_over_auto() {
    let merged = merge_mcp_specs(
        &["cora=/opt/other/cora mcp --strict".to_string()],
        false,
        vec!["cora=cora mcp".into()],
    );
    assert_eq!(
        merged,
        vec!["cora=/opt/other/cora mcp --strict".to_string()]
    );
}

#[test]
fn unrelated_explicit_and_auto_coexist() {
    let merged = merge_mcp_specs(
        &["fs=npx -y fs-server".to_string()],
        false,
        vec!["cora=cora mcp".into()],
    );
    assert_eq!(merged, vec!["fs=npx -y fs-server", "cora=cora mcp"]);
}

#[test]
fn no_auto_flag_drops_presets_keeps_explicit() {
    let merged = merge_mcp_specs(
        &["fs=npx -y fs-server".to_string()],
        true,
        vec!["cora=cora mcp".into()],
    );
    assert_eq!(merged, vec!["fs=npx -y fs-server".to_string()]);
}

#[test]
fn helpers_get_the_config_servers_and_the_preset_never_the_flag() {
    let cfg = |src: &str| tole_cli::config::parse(src, std::path::Path::new("u.toml")).unwrap();
    let auto = || vec!["cora=cora mcp".to_string()];
    // No config at all: only the preset (the `--mcp-server` flag of this
    // process is not an input here).
    assert_eq!(helper_mcp_servers(None, auto()), ["cora"]);
    let c = cfg("mcp_server = [\"nginjen=nginjen-mcp --x\"]\n");
    assert_eq!(helper_mcp_servers(Some(&c), auto()), ["nginjen", "cora"]);
    let c = cfg("mcp_server = [\"nginjen=nginjen-mcp\"]\nno_auto_mcp = true\n");
    assert_eq!(helper_mcp_servers(Some(&c), auto()), ["nginjen"]);
}

#[test]
fn malformed_explicit_spec_treated_as_its_own_name() {
    // No '=' at all: the whole string counts as the name, so the
    // preset still attaches (parse() will reject the malformed spec
    // downstream with its normal error — this merge never panics).
    let merged = merge_mcp_specs(&["not-a-spec".into()], false, vec!["cora=cora mcp".into()]);
    assert_eq!(merged, vec!["not-a-spec", "cora=cora mcp"]);
}
