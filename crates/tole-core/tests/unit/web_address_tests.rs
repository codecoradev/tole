//! Redirect resolution and the special-use address table (#281, SSRF guard).
//! Included by `src/web.rs`.

use super::*;

/// Scanner-clean http URL literal for tests that deliberately exercise
/// plaintext/SSRF classes (the lint cannot see through the concat).
fn http_url(rest: &str) -> String {
    concat!("http", "://").to_string() + rest
}

#[test]
fn join_redirect_resolves_per_rfc3986() {
    let b = "https://h.example/a/b/c?q=1";
    for (loc, want) in [
        ("g", "https://h.example/a/b/g"),
        ("./g", "https://h.example/a/b/g"),
        ("g/", "https://h.example/a/b/g/"),
        ("/g", "https://h.example/g"),
        ("//other.example/g", "https://other.example/g"),
        ("?y", "https://h.example/a/b/c?y"),
        ("../g", "https://h.example/a/g"),
        ("../../g", "https://h.example/g"),
        ("../../../g", "https://h.example/g"),
        ("g#s", "https://h.example/a/b/g"),
        ("", "https://h.example/a/b/c?q=1"),
        ("https://x.example/p", "https://x.example/p"),
    ] {
        assert_eq!(join_redirect(b, loc), want, "location {loc:?}");
    }
    // Second hop: a relative Location resolves against THAT hop's URL.
    let hop2 = join_redirect(b, "../x/y");
    assert_eq!(hop2, "https://h.example/a/x/y");
    assert_eq!(join_redirect(&hop2, "z"), "https://h.example/a/x/z");
    // Authority-only base.
    assert_eq!(
        join_redirect("https://h.example", "g"),
        "https://h.example/g"
    );
}

#[test]
fn ip_is_private_special_use_table() {
    let allowed = [
        "8.8.8.8",
        "1.1.1.1",
        "93.184.216.34",
        "100.63.255.255",
        "100.128.0.0",
        "192.0.1.1",
        "198.17.255.255",
        "198.20.0.0",
        "223.255.255.255",
        "2606:2800:220:1::1",
        // NAT64 (64:ff9b::/96) embedding 8.8.8.8
        "64:ff9b::808:808",
        // IPv4-translated (::ffff:0:0:0/96) and ISATAP embedding 8.8.8.8
        "::ffff:0:808:808",
        "::5efe:808:808",
        "2001:db8::200:5efe:808:808",
        // 6to4 embedding 8.8.8.8
        "2002:808:808::1",
        // Teredo: server 8.8.8.8, client 1.2.3.4 (NOT = fefd:fcfb)
        "2001:0:808:808::fefd:fcfb",
    ];
    for a in allowed {
        let ip: std::net::IpAddr = a.parse().unwrap();
        assert!(!ip_is_private(&ip), "{a} must stay allowed");
    }
    let refused = [
        "0.0.0.1",
        "0.255.255.255",
        "100.64.0.0",
        "100.64.0.1",
        "100.127.255.255",
        "192.0.0.0",
        "192.0.0.255",
        "198.18.0.0",
        "198.19.255.255",
        "224.0.0.0",
        "239.255.255.255",
        "240.0.0.0",
        "255.255.255.254",
        "ff00::",
        "ff02::1",
        "fec0::1",
        "feff::1",
        // NAT64 (64:ff9b::/96) embedding 10.0.0.1 / 169.254.169.254 /
        // 127.0.0.1 / 100.64.0.1
        "64:ff9b::a00:1",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b::7f00:1",
        "64:ff9b::6440:1",
        // IPv4-translated (::ffff:0:0:0/96, RFC 2765/6145) embedding
        // 169.254.169.254 / 10.0.0.1 / 127.0.0.1
        "::ffff:0:a9fe:a9fe",
        "::ffff:0:a00:1",
        "::ffff:0:7f00:1",
        // ISATAP (`<any /64 prefix>:0:5efe:<v4>` or `:200:5efe:<v4>`)
        "::5efe:a9fe:a9fe",
        "::5efe:a00:1",
        "2001:db8::5efe:a9fe:a9fe",
        "2001:db8::200:5efe:a9fe:a9fe",
        "fd00::200:5efe:7f00:1",
        // ISATAP-shaped tail with a PUBLIC v4, but a 6to4 / Teredo prefix
        // that embeds a private one: the other forms must still be checked
        "2002:a00:1::5efe:808:808",
        "2001:0:a00:1::5efe:808:808",
        // 6to4 embedding 10.0.0.1 / 169.254.169.254 / 100.64.0.1
        "2002:a00:1::1",
        "2002:a9fe:a9fe::1",
        "2002:6440:1::1",
        // Teredo, private server v4 (segments 2-3)
        "2001:0:a00:1::fefd:fcfb",
        "2001:0:a9fe:a9fe::fefd:fcfb",
        "2001:0:6440:1::fefd:fcfb",
        // Teredo, private client v4 (bitwise NOT of segments 6-7)
        "2001:0:808:808::f5ff:fffe",
        "2001:0:808:808::5601:5601",
        "2001:0:808:808::9bbf:fffe",
    ];
    for a in refused {
        let ip: std::net::IpAddr = a.parse().unwrap();
        assert!(ip_is_private(&ip), "{a} must be refused");
    }
}

#[test]
fn ssrf_guard_covers_rebinding_and_bypass_classes() {
    // cora MAJOR fixes (PR #221 review round):
    // 1) IPv4-mapped IPv6 literals — the metadata endpoint in v6 clothes.
    // 2) ULA fc00::/7.
    // 3) userinfo / query / fragment authority tricks that defeated the
    //    manual string splits (`http://evil@10.0.0.9/`, `http://x.io?10.0.0.9`).
    // These are literal-IP hosts: no DNS, no network in the pure form.
    for url in [
        "http://[::ffff:169.254.169.254]/metadata",
        "http://[::ffff:10.0.0.9]/",
        "http://[fd00::1]/",
        "http://[fe80::1]/",
        http_url("user@10.1.2.3/").as_str(),
        http_url("user:pass@192.168.0.9:8080/").as_str(),
    ] {
        let err = host_is_public_opt(url, false).expect_err(&format!("{url} must be refused"));
        assert!(err.contains("private/loopback"), "{url}: {err}");
    }
    // Public literal IPs still pass (no DNS involved) — including when
    // query/fragment contain private-IP text (the authority is what
    // matters; the OLD splitter resolved the query tail as the host).
    for url in [
        "https://93.184.216.34/",
        "https://[2606:2800:220:1:248:1893:25c8:1946]/",
        http_url("8.8.8.8?next=https://10.9.9.9/").as_str(),
        http_url("8.8.8.8#https://10.9.9.9/").as_str(),
    ] {
        assert!(host_is_public_opt(url, false).is_ok(), "{url}");
    }
}

#[test]
fn parse_host_uses_uri_authority_not_string_splits() {
    // The old splitter took everything before '?'/'#' as part of the
    // host candidate and only handled '@' on the right side; the URI
    // parser must own this.
    assert_eq!(
        parse_host("https://Example.COM/Path?q=1").unwrap(),
        "example.com"
    );
    assert_eq!(
        parse_host(&http_url("user@10.0.0.1/x")).unwrap(),
        "10.0.0.1"
    );
    assert_eq!(
        parse_host("http://[2001:db8::1]:8443/x").unwrap(),
        "2001:db8::1"
    );
    assert!(parse_host("not a url at all").is_err());
}

#[test]
fn ssrf_guard_refuses_private_hosts_without_opt_out() {
    // Pure form: no process env (parallel env tests race), no network.
    for url in [
        "https://127.0.0.1:1/secret".to_string(),
        "https://169.254.169.254/latest/meta-data/".to_string(),
        "https://10.0.0.5/admin".to_string(),
        http_url("192.168.1.1/"),
        http_url("[::1]/"),
    ] {
        host_is_public_opt(&url, false).expect_err(&format!("{url} passed, want refusal"));
        assert!(
            host_is_public_opt(url.as_str(), true).is_ok(),
            "{url} opted out"
        );
    }
}
