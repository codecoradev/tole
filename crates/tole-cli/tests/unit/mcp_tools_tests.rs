use super::*;
use serde_json::json;

fn spec(name: &str, pad: usize) -> Value {
    json!({"type": "function", "function": {"name": name, "description": "x".repeat(pad)}})
}

#[test]
fn an_empty_list_or_a_blank_name_is_refused() {
    let one = |v: &[&str]| Exposed::from([("u".into(), v.iter().map(|s| s.to_string()).collect())]);
    assert!(check(&one(&["a"])).is_ok());
    assert!(check(&one(&[])).unwrap_err().contains("mcp_tools.u"));
    assert!(check(&one(&["a", " "])).is_err());
}

#[test]
fn the_cost_counts_only_this_servers_tools_and_lists_them_largest_first() {
    let specs = [
        spec("mcp_u_small", 40),
        spec("mcp_u_big", 9_000),
        spec("read_file", 50_000),
    ];
    let names = ["mcp_u_small".to_string(), "mcp_u_big".to_string()];
    let lines = cost_lines("u", &names, &specs, true);
    assert_eq!(lines.len(), 3, "{lines:?}");
    let want = tokens(&specs[0]) + tokens(&specs[1]);
    assert!(lines[0].contains(&format!("2 tool definitions add about {want} tokens")));
    assert!(lines[1].ends_with("mcp_u_big") && lines[2].ends_with("mcp_u_small"));
    assert_eq!(cost_lines("u", &names, &specs, false).len(), 1);
}

#[test]
fn a_small_server_is_reported_only_when_verbose() {
    let (specs, names) = ([spec("mcp_u_a", 40)], ["mcp_u_a".to_string()]);
    assert!(cost_lines("u", &names, &specs, false).is_empty());
    assert_eq!(cost_lines("u", &names, &specs, true).len(), 2);
    assert!(cost_lines("u", &[], &specs, true).is_empty());
}

#[test]
fn only_the_user_config_limits_tools() {
    let p = std::path::PathBuf::from("c.toml");
    let parse = |s: &str| crate::config::parse(s, &p);
    let user = parse("[mcp_tools]\nuteke = [\"recall\"]\n").unwrap();
    let project = parse("[mcp_tools]\ncora = [\"x\"]\n").unwrap();
    let merged = crate::config::layered(&project, &user);
    assert_eq!(merged.mcp_tools, user.mcp_tools);
    let merged = crate::config::layered(&project, &parse("").unwrap());
    assert_eq!(merged.mcp_tools, None);
    assert!(parse("[mcp_tools]\nuteke = []\n").is_err());
    let shown =
        crate::config::render_with(&project, crate::config::PROJECT_TAG, &Default::default());
    assert!(shown
        .iter()
        .any(|l| l.contains("mcp_tools.cora") && l.contains("IGNORED")));
}

#[test]
fn a_profile_keeps_some_of_the_configured_servers_and_adds_none() {
    let specs = ["cora=cora mcp", "uteke=u"].map(String::from);
    let names = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(kept(&specs, None), specs);
    assert_eq!(kept(&specs, Some(&names(&["uteke", "new"]))), ["uteke=u"]);
    assert!(kept(&specs, Some(&[])).is_empty());

    let p = std::path::PathBuf::from("c.toml");
    let parse = |s: &str| crate::config::parse(s, &p);
    let cfg = parse("[profiles.coder]\nmcp_servers = [\"uteke\"]\n[profiles.ops]\n").unwrap();
    let as_profile = |n: &str| {
        let p = crate::profile::Profile::resolve(&cfg, n, None, None).unwrap();
        for_profile(specs.to_vec(), Some(&p))
    };
    assert_eq!(as_profile("coder"), ["uteke=u"]);
    assert_eq!(as_profile("ops"), specs);
    assert_eq!(for_profile(specs.to_vec(), None), specs);
    // A spec is not a name, and a built-in role takes only its models.
    assert!(parse("[profiles.a]\nmcp_servers = [\"u=cmd\"]\n").is_err());
    assert!(parse("[profiles.scribe]\nmcp_servers = []\n").is_err());

    // A discussion helper runs as its profile: it must have the tool.
    let keep = crate::discuss::helper_tools::profiles_keep;
    let who = names(&["ops", "coder"]);
    assert!(keep(&who, &names(&["mcp_uteke_recall"]), &cfg).is_ok());
    let e = keep(&who, &names(&["mcp_cora_scan"]), &cfg).unwrap_err();
    assert!(e.contains("`coder`") && e.contains("mcp_cora_scan"), "{e}");
}
