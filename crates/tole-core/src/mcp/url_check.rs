//! What the url of a Streamable HTTP MCP server may be (#530).

use super::is_port;

pub(super) fn has_http_scheme(s: &str) -> bool {
    split_scheme(s).is_some()
}

/// `(is_https, rest)` when `s` starts with `http://` or `https://`.
pub(super) fn split_scheme(s: &str) -> Option<(bool, &str)> {
    let lower = |n: usize| s.get(..n).map(|p| p.to_ascii_lowercase());
    if lower(8).as_deref() == Some("https://") {
        Some((true, &s[8..]))
    } else if lower(7).as_deref() == Some("http://") {
        Some((false, &s[7..]))
    } else {
        None
    }
}

/// The `host[:port]` part of an http(s) url.
pub(super) fn url_authority(url: &str) -> Option<&str> {
    let (_, rest) = split_scheme(url)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(&rest[..end])
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Refuse what an HTTP MCP url must never be: a non-http(s) scheme,
/// embedded credentials, an empty/odd host, or plain `http` to anything
/// but loopback (the bearer token would cross the network in clear).
pub(super) fn validate_http_url(url: &str) -> Result<(), String> {
    let (https, _) = split_scheme(url).ok_or("url must start with http:// or https://")?;
    // `\` is read as `/` by URL parsers, so the host validated here could
    // differ from the host that is contacted.
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err("url must not contain whitespace, control characters or backslashes".into());
    }
    // The parser the HTTP client uses has the last word: a port above 65535,
    // `1.2.3.4.5`, an encoded host and the like pass the checks below but
    // would be refused (or worse) at connect time. Its error text never
    // echoes the url.
    url::Url::parse(url).map_err(|e| format!("not a valid url: {e}"))?;
    let authority = url_authority(url).unwrap_or_default();
    if authority.is_empty() {
        return Err("url has no host".into());
    }
    if authority.contains('%') {
        // The parser decodes an encoded host, so the host contacted would not
        // be the one that was written (and validated) here.
        return Err("percent-encoded hosts are refused".into());
    }
    if authority.contains('@') {
        return Err(
            "credentials in the url are refused (put the token in TOLE_MCP_<NAME>_TOKEN)".into(),
        );
    }
    let host = if let Some(inner) = authority.strip_prefix('[') {
        let (host, tail) = inner
            .split_once(']')
            .ok_or("unterminated IPv6 host in url")?;
        if !(tail.is_empty() || tail.strip_prefix(':').is_some_and(is_port)) {
            return Err("invalid port in url".into());
        }
        host
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if is_port(port) => host,
            Some(_) => return Err("invalid port in url".into()),
            None => authority,
        }
    };
    if host.is_empty() {
        return Err("url has no host".into());
    }
    if !https && !is_loopback_host(host) {
        return Err(
            "plain http is only allowed for a loopback host (localhost, 127.0.0.0/8, ::1); use https"
                .into(),
        );
    }
    Ok(())
}
