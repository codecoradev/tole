//! The name a provider goes by in the ledger (#1521).

/// `host[:port]` of a base URL. Never its scheme, userinfo, path, query or
/// fragment: those can hold a credential. Fails closed: anything that is not
/// plainly a host (an `@` after the authority, as in a password with an
/// unescaped `/`, a port that is not a number, any other character) is `None`.
pub(crate) fn host_of(base_url: &str) -> Option<&str> {
    let (_, rest) = base_url.trim().split_once("://")?;
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if tail.contains('@') {
        return None;
    }
    let host = authority.rsplit('@').next().unwrap_or("");
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !host.ends_with(']') => (name, Some(port)),
        _ => (host, None),
    };
    let plain = match name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
        Some(v6) => {
            !v6.is_empty()
                && v6
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || ":.".contains(c))
        }
        None => {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))
        }
    };
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    (plain && port_ok).then_some(host)
}

#[cfg(test)]
#[path = "../../tests/unit/provider_identity_tests.rs"]
mod tests;
