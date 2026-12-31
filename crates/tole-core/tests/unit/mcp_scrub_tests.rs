use super::*;

fn http(name: &str, url: &str) -> McpServerConfig {
    McpServerConfig::parse(&format!("{name}={url}")).unwrap()
}

/// What reqwest/url echo for a spec: the URL NORMALIZED (scheme and host
/// lowercased, default port elided), not the string the operator typed.
#[test]
fn scrubs_the_normalized_form_of_the_url_too() {
    let cfg = http(
        "scrub-a",
        "https://Example.COM:443/Cap/Path?Key=Sekret#frag",
    );
    let leaked = "error sending request for url (https://example.com/Cap/Path?Key=Sekret)";
    let out = scrub_err(&cfg, leaked.to_string());
    for secret in ["example.com", "Example", "Sekret", "Cap/Path"] {
        assert!(
            !out.to_ascii_lowercase()
                .contains(&secret.to_ascii_lowercase()),
            "{secret:?} leaked: {out}"
        );
    }
    assert!(out.contains("error sending request"), "context kept: {out}");
}

#[test]
fn scrubs_host_only_mentions_ports_and_ipv6() {
    let cfg = http("scrub-b", "https://MCP.Internal.Example:8443/mcp");
    let out = scrub_err(
        &cfg,
        "dns error: failed to lookup mcp.internal.example".into(),
    );
    assert!(
        !out.to_ascii_lowercase().contains("internal.example"),
        "{out}"
    );

    let cfg = http("scrub-c", "http://[::1]:7801/mcp");
    let out = scrub_err(&cfg, "connect error to [::1]:7801 refused".into());
    assert!(!out.contains("::1"), "{out}");
}

#[test]
fn scrubs_the_token_and_leaves_stdio_messages_alone() {
    std::env::set_var("TOLE_MCP_SCRUB_D_TOKEN", "tok-abcdef-123");
    let cfg = http("scrub-d", "https://example.com/mcp");
    let out = scrub_err(&cfg, "401: bad bearer tok-abcdef-123".into());
    assert!(!out.contains("tok-abcdef-123"), "{out}");

    let stdio = McpServerConfig::parse("fs=npx x").unwrap();
    let msg = "mcp \"fs\": handshake failed: example.com".to_string();
    assert_eq!(scrub_err(&stdio, msg.clone()), msg);
}

/// The parser rewrites more than case and ports: an IDNA host becomes
/// punycode, a dotted-decimal-with-leading-zeros host an address. The echo
/// carries the rewritten form, which only the parsed url knows.
#[test]
fn scrubs_hosts_the_parser_rewrites() {
    let cfg = http("scrub-e", "https://M\u{fc}nchen.example/mcp");
    let out = scrub_err(&cfg, "failed to lookup xn--mnchen-3ya.example".into());
    assert!(!out.contains("xn--mnchen-3ya"), "{out}");

    let cfg = http(
        "scrub-f",
        "https://a.example/mcp?q=a b".replace(' ', "%20").as_str(),
    );
    let out = scrub_err(&cfg, "error for url (https://a.example/mcp?q=a%20b)".into());
    assert!(!out.contains("a%20b"), "{out}");
}

#[test]
fn percent_encoded_hosts_are_refused() {
    assert!(McpServerConfig::parse("a=https://ex%41mple.com/mcp").is_err());
    assert!(McpServerConfig::parse("a=http://%6c%6f%63alhost/mcp").is_err());
}

#[test]
fn urls_with_backslashes_are_refused() {
    // Parsers treat `\` as `/` in http urls, so the host that was
    // validated could differ from the host that is contacted.
    for bad in [
        "a=https://example.com\\@evil.com/mcp",
        "a=http://localhost\\.evil.com/mcp",
        "a=https://example.com/mcp\\x",
    ] {
        assert!(McpServerConfig::parse(bad).is_err(), "{bad}");
    }
}
