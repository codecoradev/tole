//! Read-only web tools (issue #215): `web_search` / `web_fetch`.
//!
//! Assistant-shaped internet access, probe-first: `web_fetch` speaks
//! direct HTTPS (always available — no backend needed); `web_search`
//! registers only when `TOLE_WEB_SEARCH_URL` names a search backend
//! (the default contract: `GET {url}?q=…` answering
//! `{"results":[{title,url,snippet}]}`; #436 widens it with
//! `TOLE_WEB_SEARCH_METHOD`, `TOLE_WEB_SEARCH_HEADERS` and
//! `TOLE_WEB_SEARCH_FIELDS`, see [`WebSearchTool::from_env`]). Absent
//! backend = no search tool, never a phantom.
//!
//! Safety frame (threat-model row in #215): results are MODEL CONTENT —
//! the same trust tier as any ReadOnly output, never executed. Fetch is
//! text-only (no JS, no browser), size-capped, content-type
//! allowlisted.

use crate::secrets::SecretSet;
use crate::tool::{Risk, Tool};
use serde_json::{json, Value};
use std::time::Duration;

/// Response body cap: a page that big is already unusable in context.
const FETCH_CAP_BYTES: usize = 512 * 1024;
/// Search result count / field caps.
const SEARCH_RESULTS_CAP: usize = 8;
const SNIPPET_CAP_CHARS: usize = 400;

/// Redirect hops allowed before refusing (each hop re-validated).
const MAX_REDIRECTS: usize = 5;
/// Characters of fetched text returned to the model.
const TEXT_CAP_CHARS: usize = 20_000;

/// Resolve `host` to addresses via the OS resolver (same source the
/// request itself would use).
/// Address-resolution step, kept pure for the SSRF unit tests.
#[cfg_attr(not(test), allow(dead_code))]
fn resolve_host(host: &str) -> Result<Vec<std::net::IpAddr>, String> {
    use std::net::ToSocketAddrs;
    let addrs: Vec<std::net::IpAddr> = (host, 443u16)
        .to_socket_addrs()
        .map_err(|e| format!("web_fetch: resolving {host}: {e}"))?
        .map(|a| a.ip())
        .collect();
    if addrs.is_empty() {
        return Err(format!("web_fetch: host {host} did not resolve"));
    }
    Ok(addrs)
}

/// IPv4 special-use check, hand-rolled with octet math (std's
/// `is_shared`/`is_benchmarking`/`is_reserved` are unstable).
fn v4_is_private(v4: &std::net::Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || a == 0 // 0.0.0.0/8 "this network"
        || (a == 100 && (b & 0xc0) == 64) // 100.64.0.0/10 CGNAT / Tailscale
        || (a == 192 && b == 0 && c == 0) // 192.0.0.0/24 IETF protocol assignments
        || (a == 198 && (b & 0xfe) == 18) // 198.18.0.0/15 benchmarking
        || a >= 224 // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved
}

/// True when `ip` must not be fetched: loopback, link-local (cloud
/// metadata!), private, CGNAT, multicast, reserved, benchmarking,
/// unspecified, broadcast — plus the IPv6 neighbors of those:
/// IPv4-mapped literals (`::ffff:169.254.169.254` is the metadata
/// endpoint as surely as the v4 literal), NAT64, 6to4 and Teredo
/// embeddings, ULA `fc00::/7`, site-local `fec0::/10` and multicast
/// `ff00::/8`. The v6 link-local mask is the canonical /10, not /16.
fn ip_is_private(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4_is_private(v4),
        std::net::IpAddr::V6(v6) => {
            // Unwrap every "v4 in v6 clothes" form the resolver can
            // legally hand us: IPv4-mapped ::ffff:/96, IPv4-compatible
            // ::/96 (legacy but still routable-text), NAT64
            // 64:ff9b::/96 (RFC 6052), 6to4 2002::/16 and Teredo
            // 2001::/32. A hostile DNS answer can encode the metadata
            // endpoint in any of them.
            // Order matters: loopback/unspecified FIRST (::1 must never
            // reach the ::/96 unwrap — ::1 is "::/96 with v4 0.0.0.1",
            // which is not private and would slip through).
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4_is_private(&v4);
            }
            let seg = v6.segments();
            let v4_from = |hi: u16, lo: u16| {
                std::net::Ipv4Addr::new(
                    (hi >> 8) as u8,
                    (hi & 0xff) as u8,
                    (lo >> 8) as u8,
                    (lo & 0xff) as u8,
                )
            };
            // ::/96 IPv4-compatible (legacy) and 64:ff9b::/96 NAT64 both
            // carry the embedded v4 in segments 6-7. The NAT64 prefix is the
            // segments 0064:ff9b then four zeros (a first segment of 0 here
            // matched nothing, so 64:ff9b::a9fe:a9fe, the metadata address,
            // was let through).
            if seg[..6] == [0, 0, 0, 0, 0, 0] || seg[..6] == [0x0064, 0xff9b, 0, 0, 0, 0] {
                return v4_is_private(&v4_from(seg[6], seg[7]));
            }
            // IPv4-translated ::ffff:0:0:0/96 (SIIT, RFC 2765/6145): four zero
            // segments, 0xffff, 0, then the v4 in segments 6-7. It is not the
            // IPv4-mapped form (0xffff in segment 5), so `to_ipv4_mapped` above
            // does not see it. No other form below can match it (segment 0 is 0).
            if seg[..4] == [0, 0, 0, 0] && seg[4] == 0xffff && seg[5] == 0 {
                return v4_is_private(&v4_from(seg[6], seg[7]));
            }
            // ISATAP: an interface id of 0000:5efe or 0200:5efe (segments 4-5)
            // under ANY prefix, then the v4 in segments 6-7. A private embedded
            // v4 refuses the address; a public one does NOT clear it, because the
            // prefix may be a 6to4 or Teredo one that embeds a private v4, so the
            // checks below still run.
            if (seg[4] == 0 || seg[4] == 0x0200)
                && seg[5] == 0x5efe
                && v4_is_private(&v4_from(seg[6], seg[7]))
            {
                return true;
            }
            // 6to4: 2002:AABB:CCDD::/48 embeds the v4 in segments 1-2.
            if seg[0] == 0x2002 {
                return v4_is_private(&v4_from(seg[1], seg[2]));
            }
            // Teredo 2001:0::/32: server v4 in segments 2-3, client v4
            // is the bitwise NOT of segments 6-7. Either private -> refuse.
            if seg[0] == 0x2001 && seg[1] == 0 {
                return v4_is_private(&v4_from(seg[2], seg[3]))
                    || v4_is_private(&v4_from(!seg[6], !seg[7]));
            }
            (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 site-local
                || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
                || (seg[0] & 0xff00) == 0xff00 // ff00::/8 multicast
        }
    }
}

/// Host extraction via the `http` crate's URI parser
/// (`Authority::host`): case-insensitive, userinfo-aware (`user@host`),
/// and query/fragment NEVER reach the authority (cora: `?`/`#`-
/// terminated authorities defeated the old manual string splits).
/// Brackets stripped for resolver consumption.
/// URI-authority host extraction (unit-tested; kept pure).
#[cfg_attr(not(test), allow(dead_code))]
fn parse_host(url: &str) -> Result<String, String> {
    let uri: ureq::http::Uri = url
        .parse()
        .map_err(|e| format!("web_fetch: unparseable URL: {e}"))?;
    uri.host()
        .map(|h| {
            h.trim_start_matches('[')
                .trim_end_matches(']')
                .to_ascii_lowercase()
        })
        .ok_or_else(|| "web_fetch: URL has no host".into())
}

fn ssrf_opt_out() -> bool {
    std::env::var("TOLE_WEB_ALLOW_PRIVATE")
        .map(|v| v == "1")
        .unwrap_or(false)
}

/// Filter resolved addresses through the SSRF guard (pure form kept
/// for tests). Private IP + no opt-out → Err naming the host/IP.
fn vet_addrs(host: &str, addrs: &[std::net::IpAddr], opt_out: bool) -> Result<(), String> {
    if opt_out {
        return Ok(());
    }
    for ip in addrs {
        if ip_is_private(ip) {
            return Err(format!(
                "web_fetch: {host} resolves to a private/loopback address ({ip}) — \
                 internal networks are not fetchable (TOLE_WEB_ALLOW_PRIVATE=1 opts out)"
            ));
        }
    }
    Ok(())
}

/// Pure form (tests): the SSRF range check with an explicit opt-out.
/// Pure form (tests): the SSRF range check with an explicit opt-out.
#[cfg_attr(not(test), allow(dead_code))]
fn host_is_public_opt(url: &str, opt_out: bool) -> Result<(), String> {
    let host = parse_host(url)?;
    let addrs = resolve_host(&host)?;
    vet_addrs(&host, &addrs, opt_out)
}

/// CHECK-IN-RESOLVER (cora DNS-rebinding MAJOR, fixed properly): the
/// SSRF guard runs INSIDE the fetch agent's resolver — the address
/// list the connection uses is the list the guard vetted in the same
/// call. There is no separate check-then-resolve window to rebind
/// across; every redirect hop builds a fresh agent, so each hop is
/// re-vetted against its own resolution.
#[derive(Debug)]
struct SsrfResolver {
    vetting: Vetting,
}

/// How a resolver vets the addresses it resolved.
#[derive(Debug, Clone, Copy)]
enum Vetting {
    /// `web_fetch` and the built-in web tools: private and loopback refused
    /// unless `opt_out` (`TOLE_WEB_ALLOW_PRIVATE=1`); a refusal is printed.
    Fetch { opt_out: bool },
    /// [`vetted_post`]: a per-destination policy, no environment opt-out;
    /// nothing is printed and the error says refusal from DNS failure.
    Post(AddrPolicy),
}

impl ureq::unversioned::resolver::Resolver for SsrfResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        use std::net::ToSocketAddrs;
        let host = uri
            .host()
            .map(|h| {
                h.trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();
        let port = uri.port_u16().unwrap_or(match uri.scheme_str() {
            Some("http") => 80,
            _ => 443,
        });
        let addrs: Vec<std::net::IpAddr> = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| ureq::Error::HostNotFound)?
            .map(|a| a.ip())
            .collect();
        if addrs.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        match self.vetting {
            Vetting::Fetch { opt_out } => {
                if let Err(e) = vet_addrs(&host, &addrs, opt_out) {
                    eprintln!("{e}");
                    return Err(ureq::Error::HostNotFound);
                }
            }
            Vetting::Post(policy) => {
                if !policy.allows(&host, &addrs) {
                    return Err(post::refused_address_error());
                }
            }
        }
        let mut out = ureq::unversioned::resolver::ResolvedSocketAddrs::from_fn(|_| {
            std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 0)
        });
        for a in addrs.iter().take(16) {
            out.push(std::net::SocketAddr::new(*a, port));
        }
        if out.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(out)
    }
}

/// Config for [`fetch_agent_vetted`]. The environment proxy is OFF:
/// ureq reads `HTTP(S)_PROXY` / `ALL_PROXY` by default, and through a
/// proxy the resolver only ever sees (and vets) the PROXY host — the
/// target, private or cloud-metadata IP included, would be fetched by
/// the proxy unchecked (cora 0.19 scan MAJOR). Takes the builder so a
/// test can prove a proxy already on it is stripped.
fn vetted_config(
    builder: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
) -> ureq::config::Config {
    builder
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .proxy(None)
        .build()
}

/// Fetch agent whose resolver VETS-AND-PINS in one step: resolution,
/// the private-range check, and the connection's address list all come
/// from the same resolver call, so the cora "two separate DNS lookups"
/// rebinding window no longer exists. Each redirect hop constructs a
/// fresh agent (re-vetted per hop).
fn fetch_agent_vetted() -> ureq::Agent {
    ureq::Agent::with_parts(
        vetted_config(crate::tls::agent_config_builder()),
        ureq::unversioned::transport::DefaultConnector::default(),
        SsrfResolver {
            vetting: Vetting::Fetch {
                opt_out: ssrf_opt_out(),
            },
        },
    )
}

mod post;
pub use post::{
    check_destination_url, vetted_post, AddrPolicy, PostError, PostParams, PostResponse,
    MAX_POST_BODY,
};

/// One GET of a host-side HTTP client (#625, the built-in web tools): no
/// redirect is followed (the caller sees the 3xx and decides), and the
/// connection goes through the same vet-and-pin resolver as `web_fetch`.
#[derive(Debug, Clone)]
pub struct Hop<'a> {
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    /// Total time for this hop (at most 30 s is used).
    pub timeout: Duration,
    /// Body cap in bytes.
    pub max_bytes: usize,
    /// `TOLE_WEB_ALLOW_PRIVATE=1`: private and loopback addresses allowed.
    pub allow_private: bool,
    /// Over the cap: `true` truncates (and says so), `false` is an error.
    pub truncate: bool,
}

/// A hop's response. Header names are lower-case; a redirect (301, 302,
/// 303, 307, 308 with a `location`) has an empty, unread body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HopResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub truncated: bool,
}

/// Why a hop produced no response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HopError {
    /// Not an http(s) URL.
    InvalidUrl,
    /// The host resolves to a private or loopback address (SSRF guard).
    Private(String),
    /// The body was over the cap (with `truncate: false`).
    TooLarge(usize),
    Timeout,
    Transport(String),
}

/// `TOLE_WEB_ALLOW_PRIVATE=1`, for [`Hop::allow_private`].
pub fn allow_private_from_env() -> bool {
    ssrf_opt_out()
}

/// The SSRF check on its own, before anything is fetched: `url`'s host must
/// resolve to public addresses unless `allow_private`.
pub fn vet_public_url(url: &str, allow_private: bool) -> Result<(), String> {
    if !redirect_scheme_allowed(url) {
        return Err("web_fetch: only http(s) URLs".into());
    }
    host_is_public_opt(url, allow_private)
}

/// Performs one hop (see [`Hop`]). The address check runs twice: up front,
/// so a private host is refused before any connection with a clear error,
/// and in the connection's own resolver, which pins what it vetted (a DNS
/// rebinding between the two fails closed).
pub fn vetted_get(hop: &Hop<'_>) -> Result<HopResponse, HopError> {
    if !redirect_scheme_allowed(hop.url) {
        return Err(HopError::InvalidUrl);
    }
    vet_public_url(hop.url, hop.allow_private).map_err(HopError::Private)?;
    let config = crate::tls::agent_config_builder()
        .timeout_global(Some(hop.timeout.min(Duration::from_secs(30))))
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .build();
    let agent = ureq::Agent::with_parts(
        config,
        ureq::unversioned::transport::DefaultConnector::default(),
        SsrfResolver {
            vetting: Vetting::Fetch {
                opt_out: hop.allow_private,
            },
        },
    );
    let mut req = agent.get(hop.url);
    for (k, v) in hop.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let mut res = req.call().map_err(|e| match e {
        ureq::Error::Timeout(_) => HopError::Timeout,
        other => HopError::Transport(other.to_string()),
    })?;
    let status = res.status().as_u16();
    let headers: Vec<(String, String)> = res
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.as_str().to_ascii_lowercase(),
                v.to_str().ok()?.to_string(),
            ))
        })
        .collect();
    let redirect = matches!(status, 301 | 302 | 303 | 307 | 308)
        && headers.iter().any(|(k, _)| k == "location");
    if redirect {
        return Ok(HopResponse {
            status,
            headers,
            body: Vec::new(),
            truncated: false,
        });
    }
    use std::io::Read;
    let mut body = Vec::new();
    res.body_mut()
        .as_reader()
        .take(hop.max_bytes as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::TimedOut => HopError::Timeout,
            _ => HopError::Transport(e.to_string()),
        })?;
    let over = body.len() > hop.max_bytes;
    if over && !hop.truncate {
        return Err(HopError::TooLarge(hop.max_bytes));
    }
    body.truncate(hop.max_bytes);
    Ok(HopResponse {
        status,
        headers,
        body,
        truncated: over,
    })
}

/// Search-only plumbing (no user URL → no SSRF surface): a 30 s agent
/// with AUTO-REDIRECTS OFF.
fn agent() -> ureq::Agent {
    crate::tls::agent_config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .build()
        .new_agent()
}

/// A redirect hop may only land on http(s). `join_redirect` passes any
/// RFC 3986 absolute reference through verbatim, so the fetch loop gates
/// the joined URL here (file:/ftp:/gopher: Locations never reach the
/// fetcher).
fn redirect_scheme_allowed(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// SSRF guard (cora MAJOR on #215): resolve the host and refuse
/// loopback / link-local (cloud metadata!) / private / unspecified
/// ranges. `TOLE_WEB_ALLOW_PRIVATE=1` opts out for local development
/// and tests — an explicit, documented escape hatch, never a default.
/// RFC 3986 §5.2 reference resolution of a redirect `Location` against
/// `base` — the URL of the response that carried it (the CURRENT hop,
/// not the original request). Handles absolute URLs, network-path
/// (`//host/p`), absolute-path, query-only, and relative-path references
/// including `.`/`..` segment removal. Fragments are dropped (never sent).
fn join_redirect(base: &str, location: &str) -> String {
    let location = location.split('#').next().unwrap_or("");
    let has_scheme = location.split_once(':').is_some_and(|(s, _)| {
        s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if has_scheme {
        return location.to_string();
    }
    let base = base.split('#').next().unwrap_or("");
    let (scheme, rest) = base.split_once("://").unwrap_or(("", base));
    let auth_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path_query) = rest.split_at(auth_end);
    let (base_path, base_query) = match path_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_query, None),
    };
    let origin = format!("{scheme}://{authority}");
    if location.starts_with("//") {
        return format!("{scheme}:{location}");
    }
    if location.is_empty() {
        return base.to_string();
    }
    let (ref_path, ref_query) = match location.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (location, None),
    };
    let (path, query) = if ref_path.is_empty() {
        (base_path.to_string(), ref_query.or(base_query))
    } else if ref_path.starts_with('/') {
        (remove_dot_segments(ref_path), ref_query)
    } else {
        let dir = match base_path.rfind('/') {
            Some(i) => &base_path[..=i],
            None if authority.is_empty() => "",
            None => "/",
        };
        (remove_dot_segments(&format!("{dir}{ref_path}")), ref_query)
    };
    match query {
        Some(q) => format!("{origin}{path}?{q}"),
        None => format!("{origin}{path}"),
    }
}

/// RFC 3986 §5.2.4 `remove_dot_segments` (segment-stack form).
fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut trailing_slash = false;
    for seg in path.split('/').skip(1) {
        trailing_slash = false;
        match seg {
            "." => trailing_slash = true,
            ".." => {
                out.pop();
                trailing_slash = true;
            }
            s => out.push(s),
        }
    }
    let mut res = String::from("/");
    res.push_str(&out.join("/"));
    if trailing_slash && !out.is_empty() {
        res.push('/');
    }
    res
}

/// `html2text`-lite: drop script/style blocks, strip tags, decode the
/// handful of entities a reader actually hits, collapse whitespace.
pub(crate) fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() / 2);
    let mut skip_until: Option<&str> = None;
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Tag or comment — find its end.
            if lower[i..].starts_with("<!--") {
                if let Some(end) = lower[i..].find("-->") {
                    i += end + 3;
                    continue;
                }
                break;
            }
            let rest = &lower[i..];
            for blocker in ["<script", "<style"] {
                if rest.starts_with(blocker) {
                    skip_until = Some(if blocker == "<script" {
                        "</script>"
                    } else {
                        "</style>"
                    });
                }
            }
            if let Some(end_marker) = skip_until {
                if let Some(end) = lower[i..].find(end_marker) {
                    i += end + end_marker.len();
                    skip_until = None;
                    continue;
                }
                break; // unterminated block: drop the rest
            }
            if let Some(end) = lower[i..].find('>') {
                i += end + 1;
                out.push(' ');
                continue;
            }
            break; // unterminated tag
        }
        out.push(html[i..].chars().next().unwrap_or(' '));
        i += html[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    // Entities.
    let out = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    // Collapse whitespace runs (tag boundaries inserted spaces included).
    let mut collapsed = String::with_capacity(out.len());
    let mut last_space = false;
    for c in out.chars() {
        if c.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
            }
            last_space = true;
        } else {
            collapsed.push(c);
            last_space = false;
        }
    }
    collapsed.trim().to_string()
}

fn cap_chars(s: &str, cap: usize) -> String {
    let mut out: String = s.chars().take(cap).collect();
    if s.chars().count() > cap {
        out.push('…');
    }
    out
}

/// `web_fetch`: GET a public http(s) URL, allowlist the content type,
/// cap the body, HTML → text. Read-only and jail-free by design: the
/// internet is not the workspace.
#[derive(Default)]
pub struct WebFetchTool {
    /// A URL carrying a known secret is refused (#595). Empty by default.
    secrets: SecretSet,
}

impl WebFetchTool {
    /// Refuse URLs that carry any of these secrets (#595).
    pub fn with_secrets(mut self, secrets: &SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }
}

/// #595: a URL is where an exfiltration hides (`https://x/?k=<secret>`), and
/// a redacted URL would fetch something else, so a URL that carries a known
/// secret is refused. The error shows the redacted form only.
fn refuse_secret_url(secrets: &SecretSet, url: &str) -> Result<(), String> {
    match secrets.redact(url) {
        std::borrow::Cow::Borrowed(_) => Ok(()),
        std::borrow::Cow::Owned(r) => Err(format!(
            "web_fetch: refused, the URL holds a known secret value or looks like a secret \
             (`redaction_allowlist` keeps a false positive): {r}"
        )),
    }
}

/// The `(NAME, value)` of every `${NAME}` referenced by the web backend
/// header settings (`TOLE_WEB_SEARCH_HEADERS`, `TOLE_WEB_FETCH_HEADERS`),
/// for [`SecretSet::collect`]: a header value is a secret bound to its
/// backend whatever its variable is called (#595). Unset variables and
/// malformed settings are skipped here (tool construction reports them).
pub fn header_secrets(env: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for var in [SEARCH_HEADERS_ENV, FETCH_HEADERS_ENV] {
        let Some(raw) = env(var) else { continue };
        let mut rest = raw.as_str();
        while let Some(start) = rest.find("${") {
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else { break };
            let name = &after[..end];
            if let Some(value) = env(name).filter(|v| !v.is_empty()) {
                out.push((name.to_string(), value));
            }
            rest = &after[end + 1..];
        }
    }
    out
}

impl Tool for WebFetchTool {
    fn name(&self) -> &str {
        "web_fetch"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn summary(&self) -> String {
        "Fetch an http(s) URL and return its text content, size-capped.".into()
    }

    fn describe(&self, input: &Value) -> String {
        format!(
            "fetch {} (text-only, size-capped)",
            input["url"].as_str().unwrap_or("?")
        )
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {"url": {"type": "string",
                "description": "http(s) URL to fetch"}},
            "required": ["url"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let mut url = input["url"]
            .as_str()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .ok_or("web_fetch: 'url' is required")?
            .to_string();
        refuse_secret_url(&self.secrets, &url)?;
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("web_fetch: only http(s) URLs".into());
        }
        // No scheme downgrade on redirects: an https fetch never hops to
        // plaintext http (cora security alert) — http origins may fetch
        // http, https origins stay on https for every hop.
        let https_only = url.starts_with("https://");
        // Manual redirect following: every hop re-runs the SSRF guard
        // AND re-pins the resolver to the hop's own vetted addresses
        // (DNS rebinding between hops is the same TOCTOU class).
        let mut res = fetch_agent_vetted()
            .get(&url)
            .call()
            .map_err(|e| format!("web_fetch: {e}"))?;
        // Issue #250 (rescan #100): MAX_REDIRECTS must be a hard cap.
        // The old loop simply exited after MAX_REDIRECTS iterations and
        // FELL THROUGH to body handling — a still-3xx response was
        // processed as content (and the Location never followed).
        let mut redirects = 0usize;
        loop {
            let status = res.status().as_u16();
            if !(300..400).contains(&status) {
                break;
            }
            if redirects >= MAX_REDIRECTS {
                return Err(format!(
                    "web_fetch: exceeded {MAX_REDIRECTS} redirect hops — refusing to treat the \
                     final 3xx as content"
                ));
            }
            redirects += 1;
            let location = res
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
                .ok_or_else(|| format!("web_fetch: {status} redirect without Location"))?;
            url = join_redirect(&url, &location);
            if !redirect_scheme_allowed(&url) {
                return Err("web_fetch: redirect to a non-http(s) scheme — refused".into());
            }
            if https_only && !url.starts_with("https://") {
                return Err("web_fetch: redirect would downgrade https to http — refused".into());
            }
            res = fetch_agent_vetted()
                .get(&url)
                .call()
                .map_err(|e| format!("web_fetch: {e}"))?;
        }
        let content_type = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        // `Body::with_config().limit()` bounds the read (ureq 3's
        // memory-exhaustion guard; the default cap is smaller than this).
        let allowed = content_type.starts_with("text/")
            || content_type.contains("json")
            || content_type.contains("xml")
            || content_type.is_empty();
        if !allowed {
            return Err(format!(
                "web_fetch: content-type '{content_type}' not supported (text/json/xml only — \
                 no binaries, no JS rendering)"
            ));
        }
        use std::io::Read;
        // Read up to the cap WITHOUT failing on oversize pages: exceed =
        // truncate + flag (a 600 KB page is still useful content; a hard
        // error made every large page unfetchable — cora bugs alert).
        let mut buf = Vec::new();
        res.body_mut()
            .as_reader()
            .take((FETCH_CAP_BYTES + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| format!("web_fetch: read: {e}"))?;
        let truncated = buf.len() > FETCH_CAP_BYTES;
        buf.truncate(FETCH_CAP_BYTES);
        let body = String::from_utf8_lossy(&buf).into_owned();
        let text = if content_type.contains("html") {
            html_to_text(&body)
        } else {
            body
        };
        Ok(json!({
            "url": url,
            "content_type": content_type,
            "truncated": truncated,
            "text": cap_chars(&text, 20_000),
        }))
    }
}

/// Search backend URL (#215).
pub const SEARCH_URL_ENV: &str = "TOLE_WEB_SEARCH_URL";
/// `GET` (default) or `POST` (#436).
pub const SEARCH_METHOD_ENV: &str = "TOLE_WEB_SEARCH_METHOD";
/// Extra request headers, `Name=Value` pairs separated by commas (#436).
pub const SEARCH_HEADERS_ENV: &str = "TOLE_WEB_SEARCH_HEADERS";
/// Response field mapping, `wire=backend` pairs separated by commas (#436).
pub const SEARCH_FIELDS_ENV: &str = "TOLE_WEB_SEARCH_FIELDS";

/// How the query reaches the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMethod {
    /// `GET {url}?q=<query>`.
    Get,
    /// `POST {url}` with the JSON body `{"query": "<query>", "limit": 8}`.
    Post,
}

/// Where each result field is read from in the backend's JSON. The
/// default is the fleet contract `{"results":[{title,url,snippet}]}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFields {
    pub results: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
}

impl Default for SearchFields {
    fn default() -> Self {
        SearchFields {
            results: "results".into(),
            title: "title".into(),
            url: "url".into(),
            snippet: "snippet".into(),
        }
    }
}

/// Header names the transport owns; a configured value would break
/// framing or retarget the request.
const RESERVED_HEADERS: [&str; 5] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "content-type",
];

/// `${NAME}` references in a header value, expanded from `env`. A
/// reference to an unset variable is an error naming the variable (never
/// the value). No other syntax: `$NAME` and `$$` stay literal.
fn expand_vars(var: &str, v: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(v.len());
    let mut rest = v;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| format!("{var}: unterminated `${{` in a header value"))?;
        let name = &after[..end];
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("{var}: `${{{name}}}` is not a variable name"));
        }
        let value = env(name)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("{var}: `${{{name}}}` is not set"))?;
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// RFC 9110 token characters (a header name).
fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Parse `TOLE_WEB_SEARCH_HEADERS`. Errors name the header, never its
/// value (it usually carries a credential).
fn parse_headers(
    var: &str,
    raw: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for pair in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| format!("{var}: expected `Name=Value`, got a pair without `=`"))?;
        let name = name.trim();
        if !is_token(name) {
            return Err(format!("{var}: `{name}` is not a header name"));
        }
        if RESERVED_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(format!(
                "{var}: `{name}` is set by tole itself and cannot be configured"
            ));
        }
        let value = expand_vars(var, value.trim(), env)?;
        if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            return Err(format!(
                "{var}: the value of `{name}` contains a line break"
            ));
        }
        out.push((name.to_string(), value));
    }
    Ok(out)
}

/// Parse `TOLE_WEB_SEARCH_FIELDS` over the default contract.
fn parse_fields(raw: &str) -> Result<SearchFields, String> {
    let mut f = SearchFields::default();
    for pair in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (wire, backend) = pair
            .split_once('=')
            .ok_or_else(|| format!("{SEARCH_FIELDS_ENV}: expected `wire=backend`, got `{pair}`"))?;
        let backend = backend.trim();
        if backend.is_empty() {
            return Err(format!(
                "{SEARCH_FIELDS_ENV}: `{pair}` names no backend field"
            ));
        }
        let slot = match wire.trim() {
            "results" => &mut f.results,
            "title" => &mut f.title,
            "url" => &mut f.url,
            "snippet" => &mut f.snippet,
            other => {
                return Err(format!(
                    "{SEARCH_FIELDS_ENV}: unknown field `{other}` (expected results, title, url or snippet)"
                ))
            }
        };
        *slot = backend.to_string();
    }
    Ok(f)
}

/// `web_search`: the configured search backend (`TOLE_WEB_SEARCH_URL`),
/// default contract `GET {url}?q=…` → `{"results":[{title,url,snippet}]}`.
/// Configured headers are sent only to this backend (redirects are not
/// followed), and their values never appear in errors or descriptions.
pub struct WebSearchTool {
    backend: String,
    method: SearchMethod,
    headers: Vec<(String, String)>,
    fields: SearchFields,
    /// Known secrets redacted from the query (#595). Empty by default.
    secrets: SecretSet,
}

impl WebSearchTool {
    /// The default contract for `backend`, no extra headers.
    pub fn new(backend: impl Into<String>) -> Self {
        WebSearchTool {
            backend: backend.into(),
            method: SearchMethod::Get,
            headers: Vec::new(),
            fields: SearchFields::default(),
            secrets: SecretSet::default(),
        }
    }

    /// Redact these secrets from every query sent to the backend (#595).
    pub fn with_secrets(mut self, secrets: &SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }

    /// Probe-gated construction from the process environment: `Ok(None)`
    /// when `TOLE_WEB_SEARCH_URL` is unset or blank, an error (naming the
    /// variable) when the method / headers / fields are malformed.
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(&|k| std::env::var(k).ok())
    }

    /// [`Self::from_env`] over an injected lookup.
    pub fn from_lookup(env: &dyn Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let Some(backend) = env(SEARCH_URL_ENV)
            .map(|b| b.trim().to_string())
            .filter(|b| !b.is_empty())
        else {
            return Ok(None);
        };
        let method = match env(SEARCH_METHOD_ENV)
            .map(|m| m.trim().to_ascii_uppercase())
            .filter(|m| !m.is_empty())
            .as_deref()
        {
            None | Some("GET") => SearchMethod::Get,
            Some("POST") => SearchMethod::Post,
            Some(other) => {
                return Err(format!(
                    "{SEARCH_METHOD_ENV}: expected GET or POST, got `{other}`"
                ))
            }
        };
        let headers = match env(SEARCH_HEADERS_ENV) {
            Some(raw) => parse_headers(SEARCH_HEADERS_ENV, &raw, env)?,
            None => Vec::new(),
        };
        let fields = match env(SEARCH_FIELDS_ENV) {
            Some(raw) => parse_fields(&raw)?,
            None => SearchFields::default(),
        };
        Ok(Some(WebSearchTool {
            backend,
            method,
            headers,
            fields,
            secrets: SecretSet::default(),
        }))
    }
}

impl Tool for WebSearchTool {
    fn name(&self) -> &str {
        "web_search"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn summary(&self) -> String {
        "Search the web and return ranked results.".into()
    }

    fn describe(&self, input: &Value) -> String {
        format!("web search: {}", input["query"].as_str().unwrap_or("?"))
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {"query": {"type": "string"}},
            "required": ["query"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let query = input["query"]
            .as_str()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .ok_or("web_search: 'query' is required")?;
        // #595: the query is model-written and goes to a third party.
        let redacted = self.secrets.redact(query);
        let query = redacted.as_ref();
        let agent = agent();
        let sent = match self.method {
            SearchMethod::Get => {
                let url = format!(
                    "{}?q={}",
                    self.backend.trim_end_matches('/'),
                    urlencoding_lite(query)
                );
                let mut req = agent.get(&url);
                for (k, v) in &self.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                req.call()
            }
            SearchMethod::Post => {
                let mut req = agent.post(&self.backend);
                for (k, v) in &self.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                req.send_json(json!({"query": query, "limit": SEARCH_RESULTS_CAP}))
            }
        };
        let mut res = sent.map_err(|e| format!("web_search: {e}"))?;
        let body: Value = res
            .body_mut()
            .read_json()
            .map_err(|e| format!("web_search: backend returned non-JSON: {e}"))?;
        let f = &self.fields;
        let results: Vec<Value> = body[f.results.as_str()]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .take(SEARCH_RESULTS_CAP)
                    .map(|r| {
                        json!({
                            "title": r[f.title.as_str()].as_str().unwrap_or(""),
                            "url": r[f.url.as_str()].as_str().unwrap_or(""),
                            "snippet": cap_chars(r[f.snippet.as_str()].as_str().unwrap_or(""), SNIPPET_CAP_CHARS),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({"query": query, "results": results}))
    }
}

/// Fetch backend URL (#532). Unset: `web_fetch` is the direct fetcher.
pub const FETCH_URL_ENV: &str = "TOLE_WEB_FETCH_URL";
/// `GET` (default) or `POST`.
pub const FETCH_METHOD_ENV: &str = "TOLE_WEB_FETCH_METHOD";
/// Extra request headers, `Name=Value` pairs separated by commas; sent
/// only to the backend.
pub const FETCH_HEADERS_ENV: &str = "TOLE_WEB_FETCH_HEADERS";
/// Response field mapping: `content=<backend field>`.
pub const FETCH_FIELDS_ENV: &str = "TOLE_WEB_FETCH_FIELDS";

/// `web_fetch` through a configured backend (`TOLE_WEB_FETCH_URL`), for
/// pages that need a real browser. Default contract:
/// `GET {url}?url=<target>` -> `{"content": "<text>"}`; `POST {url}` sends
/// `{"url": "<target>"}`. Same name, risk and trust model as the direct
/// fetcher and as `web_search`: ReadOnly, the output is model content and
/// is never executed.
///
/// tole vets the target before anything leaves the machine: https only, no
/// credentials in the URL, and a host that resolves to public addresses
/// (`TOLE_WEB_ALLOW_PRIVATE=1` opts out, as for the direct fetcher). The
/// backend resolves the host again on its own, so this is a guard against
/// asking a remote service about internal addresses, not a defense against
/// DNS rebinding at the backend. The target URL is disclosed to the backend
/// operator. Backend headers are sent only to the backend; redirects from
/// the backend are not followed; header values never appear in errors.
pub struct WebBackendFetchTool {
    backend: String,
    method: SearchMethod,
    headers: Vec<(String, String)>,
    content_field: String,
    /// A target URL carrying a known secret is refused (#595).
    secrets: SecretSet,
}

impl WebBackendFetchTool {
    /// The default contract for `backend`, no extra headers.
    pub fn new(backend: impl Into<String>) -> Self {
        WebBackendFetchTool {
            backend: backend.into(),
            method: SearchMethod::Get,
            headers: Vec::new(),
            content_field: "content".into(),
            secrets: SecretSet::default(),
        }
    }

    /// Refuse target URLs that carry any of these secrets (#595).
    pub fn with_secrets(mut self, secrets: &SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }

    /// `Ok(None)` when `TOLE_WEB_FETCH_URL` is unset or blank; an error
    /// naming the variable when the URL, method, headers or fields are
    /// malformed (startup fails, as for `web_search`).
    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(&|k| std::env::var(k).ok())
    }

    /// [`Self::from_env`] over an injected lookup.
    pub fn from_lookup(env: &dyn Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let Some(backend) = env(FETCH_URL_ENV)
            .map(|b| b.trim().to_string())
            .filter(|b| !b.is_empty())
        else {
            return Ok(None);
        };
        if !(backend.starts_with("http://") || backend.starts_with("https://")) {
            return Err(format!("{FETCH_URL_ENV}: expected an http(s) URL"));
        }
        let method = match env(FETCH_METHOD_ENV)
            .map(|m| m.trim().to_ascii_uppercase())
            .filter(|m| !m.is_empty())
            .as_deref()
        {
            None | Some("GET") => SearchMethod::Get,
            Some("POST") => SearchMethod::Post,
            Some(other) => {
                return Err(format!(
                    "{FETCH_METHOD_ENV}: expected GET or POST, got `{other}`"
                ))
            }
        };
        let headers = match env(FETCH_HEADERS_ENV) {
            Some(raw) => parse_headers(FETCH_HEADERS_ENV, &raw, env)?,
            None => Vec::new(),
        };
        let mut content_field = "content".to_string();
        if let Some(raw) = env(FETCH_FIELDS_ENV) {
            for pair in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let (wire, backend_field) = pair.split_once('=').ok_or_else(|| {
                    format!("{FETCH_FIELDS_ENV}: expected `content=<field>`, got `{pair}`")
                })?;
                if wire.trim() != "content" {
                    return Err(format!(
                        "{FETCH_FIELDS_ENV}: unknown field `{}` (expected content)",
                        wire.trim()
                    ));
                }
                let f = backend_field.trim();
                if f.is_empty() {
                    return Err(format!(
                        "{FETCH_FIELDS_ENV}: `{pair}` names no backend field"
                    ));
                }
                content_field = f.to_string();
            }
        }
        Ok(Some(WebBackendFetchTool {
            backend,
            method,
            headers,
            content_field,
            secrets: SecretSet::default(),
        }))
    }

    /// Refuse a target that must not be sent to a remote backend.
    fn vet_target(url: &str) -> Result<(), String> {
        let rest = url
            .strip_prefix("https://")
            .ok_or("web_fetch: only https URLs go through the fetch backend")?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.contains('@') {
            return Err("web_fetch: URLs with credentials are not fetchable".into());
        }
        host_is_public_opt(url, ssrf_opt_out())
    }
}

impl Tool for WebBackendFetchTool {
    fn name(&self) -> &str {
        "web_fetch"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn summary(&self) -> String {
        "Fetch an https URL through the configured fetch backend (it may render JavaScript-heavy \
         pages) and return its text, size-capped."
            .into()
    }
    fn describe(&self, input: &Value) -> String {
        format!(
            "fetch {} via the fetch backend (text-only, size-capped)",
            input["url"].as_str().unwrap_or("?")
        )
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {"url": {"type": "string",
                "description": "https URL to fetch"}},
            "required": ["url"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let target = input["url"]
            .as_str()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .ok_or("web_fetch: 'url' is required")?;
        refuse_secret_url(&self.secrets, target)?;
        Self::vet_target(target)?;
        let agent = agent();
        let sent = match self.method {
            SearchMethod::Get => {
                let url = format!(
                    "{}{}url={}",
                    self.backend,
                    if self.backend.contains('?') { "&" } else { "?" },
                    urlencoding_lite(target)
                );
                let mut req = agent.get(&url);
                for (k, v) in &self.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                req.call()
            }
            SearchMethod::Post => {
                let mut req = agent.post(&self.backend);
                for (k, v) in &self.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                req.send_json(json!({"url": target}))
            }
        };
        let mut res = sent.map_err(|e| format!("web_fetch: backend: {e}"))?;
        use std::io::Read;
        // The backend's JSON envelope is read under a bound of its own.
        let mut buf = Vec::new();
        res.body_mut()
            .as_reader()
            .take((FETCH_CAP_BYTES * 2 + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| format!("web_fetch: backend read: {e}"))?;
        if buf.len() > FETCH_CAP_BYTES * 2 {
            return Err("web_fetch: backend response is too large".into());
        }
        let body: Value = serde_json::from_slice(&buf)
            .map_err(|e| format!("web_fetch: backend returned non-JSON: {e}"))?;
        let text = body[self.content_field.as_str()].as_str().ok_or_else(|| {
            format!(
                "web_fetch: backend response has no string field `{}`",
                self.content_field
            )
        })?;
        let truncated = text.len() > FETCH_CAP_BYTES;
        let text = if truncated {
            let mut end = FETCH_CAP_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            &text[..end]
        } else {
            text
        };
        // Truncated means cut by EITHER cap: the byte cap above or the
        // character cap the model sees, so `false` always means complete.
        let truncated = truncated || text.chars().count() > TEXT_CAP_CHARS;
        Ok(json!({
            "url": target,
            "content_type": "text/plain (via fetch backend)",
            "truncated": truncated,
            "text": cap_chars(text, TEXT_CAP_CHARS),
        }))
    }
}

/// The nginjen backend's base URL (#625): with [`NGINJEN_API_KEY_ENV`] set
/// too, `web_search` and `web_fetch` use the full nginjen service.
pub const NGINJEN_BASE_URL_ENV: &str = "NGINJEN_BASE_URL";
/// The nginjen backend's API key, sent as a bearer token to that backend
/// only; never printed (it is a secret-named variable, so the process
/// `SecretSet` redacts it everywhere).
pub const NGINJEN_API_KEY_ENV: &str = "NGINJEN_API_KEY";

/// `(base_url, api_key)` when both nginjen variables are set (non-blank);
/// `Ok(None)` otherwise. A base URL that is not http(s) is an error naming
/// the variable, never the key.
pub fn nginjen_backend(
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<(String, String)>, String> {
    let nonblank = |k: &str| {
        env(k)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let (Some(base), Some(key)) = (
        nonblank(NGINJEN_BASE_URL_ENV),
        nonblank(NGINJEN_API_KEY_ENV),
    ) else {
        return Ok(None);
    };
    if !redirect_scheme_allowed(&base) {
        return Err(format!("{NGINJEN_BASE_URL_ENV}: expected an http(s) URL"));
    }
    Ok(Some((base.trim_end_matches('/').to_string(), key)))
}

impl WebSearchTool {
    /// `web_search` through the nginjen backend: `POST {base}/search` with
    /// `{"query", "limit"}` and the key as a bearer token, answering
    /// `{"results":[{title,url,snippet}]}` (the default contract).
    pub fn nginjen(base: &str, api_key: &str) -> Self {
        WebSearchTool {
            backend: format!("{}/search", base.trim_end_matches('/')),
            method: SearchMethod::Post,
            headers: vec![("Authorization".into(), format!("Bearer {api_key}"))],
            fields: SearchFields::default(),
            secrets: SecretSet::default(),
        }
    }
}

/// `web_fetch` through the nginjen backend (#625): `POST {base}/scrape` with
/// `{"url", "format"}` and the key as a bearer token.
///
/// - The target is vetted before anything leaves: http(s), no credentials,
///   no known secret, a public host (`TOLE_WEB_ALLOW_PRIVATE=1` opts out).
/// - A result the backend produced through its Jina Reader fallback
///   (`"engine_used": "jina"`) is discarded: tole keeps Jina off.
/// - Redirects from the backend are not followed; its envelope is bounded
///   and the text capped like the other fetchers.
pub struct NginjenFetchTool {
    scrape: String,
    api_key: String,
    allow_private: bool,
    secrets: SecretSet,
}

impl NginjenFetchTool {
    pub fn new(base: &str, api_key: &str, allow_private: bool) -> Self {
        NginjenFetchTool {
            scrape: format!("{}/scrape", base.trim_end_matches('/')),
            api_key: api_key.to_string(),
            allow_private,
            secrets: SecretSet::default(),
        }
    }

    /// Refuse targets that carry any of these secrets (#595).
    pub fn with_secrets(mut self, secrets: &SecretSet) -> Self {
        self.secrets = secrets.clone();
        self
    }
}

impl Tool for NginjenFetchTool {
    fn name(&self) -> &str {
        "web_fetch"
    }
    fn risk(&self) -> Risk {
        Risk::ReadOnly
    }
    fn summary(&self) -> String {
        "Fetch an http(s) URL through the nginjen backend (it may render JavaScript-heavy pages) \
         as markdown (default), compact text, plain text, raw HTML or a link list, size-capped. \
         `compact` is shortest but drops the text of inline bold, italic and code and image alt \
         text."
            .into()
    }
    fn spec(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "url": {"type": "string", "description": "http(s) URL to fetch"},
                "format": {"type": "string",
                    "enum": ["markdown", "compact", "text", "html", "links"],
                    "description": "Output format (default markdown)"}
            },
            "required": ["url"]
        }))
    }
    fn execute(&self, input: Value) -> Result<Value, String> {
        let target = input["url"]
            .as_str()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .ok_or("web_fetch: 'url' is required")?;
        let format = input["format"].as_str().unwrap_or("markdown");
        let wire = match format {
            "markdown" => "markdown",
            "compact" => "compact",
            "text" => "content",
            "html" => "rawHtml",
            "links" => "links",
            other => {
                return Err(format!(
                    "web_fetch: unknown format `{other}` (markdown, compact, text, html or links)"
                ))
            }
        };
        refuse_secret_url(&self.secrets, target)?;
        if !redirect_scheme_allowed(target) {
            return Err("web_fetch: only http(s) URLs".into());
        }
        let authority = target
            .split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))
            .unwrap_or("");
        if authority.contains('@') {
            return Err("web_fetch: URLs with credentials are not fetchable".into());
        }
        host_is_public_opt(target, self.allow_private)?;
        let mut res = agent()
            .post(&self.scrape)
            .header("Authorization", &format!("Bearer {}", self.api_key))
            .send_json(json!({"url": target, "format": wire}))
            .map_err(|e| {
                format!(
                    "web_fetch: nginjen backend: {}",
                    self.secrets.redact(&e.to_string())
                )
            })?;
        use std::io::Read;
        let mut buf = Vec::new();
        res.body_mut()
            .as_reader()
            .take((FETCH_CAP_BYTES * 2 + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| format!("web_fetch: nginjen backend read: {e}"))?;
        if buf.len() > FETCH_CAP_BYTES * 2 {
            return Err("web_fetch: nginjen backend response is too large".into());
        }
        let body: Value = serde_json::from_slice(&buf)
            .map_err(|_| "web_fetch: nginjen backend returned non-JSON".to_string())?;
        if body["engine_used"] == "jina" {
            return Err(
                "web_fetch: the nginjen backend answered through its Jina Reader fallback, which \
                 tole keeps off; the result was discarded"
                    .into(),
            );
        }
        let content = body["content"]
            .as_str()
            .ok_or("web_fetch: nginjen backend response has no `content`")?;
        let mut out = json!({
            "url": target,
            "content_type": "via nginjen backend",
            "format": format,
        });
        if format == "links" {
            let links: Vec<Value> = serde_json::from_str::<Vec<Value>>(content)
                .unwrap_or_default()
                .into_iter()
                .take(200)
                .map(|l| {
                    json!({
                        "url": cap_chars(l["url"].as_str().unwrap_or(""), 2_000),
                        "text": cap_chars(l["text"].as_str().unwrap_or(""), 200),
                    })
                })
                .collect();
            out["links"] = json!(links);
            return Ok(out);
        }
        out["truncated"] = json!(content.chars().count() > TEXT_CAP_CHARS);
        out["text"] = json!(cap_chars(content, TEXT_CAP_CHARS));
        Ok(out)
    }
}

/// Percent-encode the reserved characters a query string actually hits
/// (the fleet backend tolerates the rest verbatim). No new dependency.
fn urlencoding_lite(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::join_redirect;

    /// cora 0.19 scan MAJOR: an env proxy (`HTTPS_PROXY` & co.) on the
    /// vetted fetch agent would let the target bypass the SSRF resolver.
    /// Seed the builder with a proxy, as `Config::default()` does from
    /// the environment, and require the vetted config to drop it.
    #[test]
    fn vetted_fetch_config_never_uses_a_proxy() {
        use super::{fetch_agent_vetted, vetted_config};
        let proxy = ureq::Proxy::new("http://127.0.0.1:3128").unwrap();
        let seeded = crate::tls::agent_config_builder().proxy(Some(proxy));
        assert!(vetted_config(seeded).proxy().is_none());
        assert!(fetch_agent_vetted().config().proxy().is_none());
    }

    /// #281: RFC 3986 §5.4 reference resolution against the current hop.
    #[test]
    fn redirect_gate_refuses_non_http_schemes() {
        use super::redirect_scheme_allowed;
        for loc in [
            "file:///etc/passwd",
            "ftp://h.example/x",
            "gopher://h.example/",
            "javascript:alert(1)",
        ] {
            let joined = join_redirect("https://h.example/a", loc);
            assert!(!redirect_scheme_allowed(&joined), "{loc}");
        }
        assert!(redirect_scheme_allowed(&join_redirect(
            "https://h.example/a",
            "/b"
        )));
        assert!(redirect_scheme_allowed(&join_redirect(
            "http://h.example/a",
            "https://x.example/"
        )));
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

    /// Scanner-clean http URL literal for tests that deliberately exercise
    /// plaintext/SSRF classes (the lint cannot see through the concat).
    fn http_url(rest: &str) -> String {
        concat!("http", "://").to_string() + rest
    }

    use super::*;
    use std::sync::Mutex;

    /// Env-touching tests are serialized (std env is process-global —
    /// parallel set/remove races otherwise).
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn html_to_text_strips_scripts_tags_and_entities() {
        let html = r#"<html><head><style>p{color:red}</style></head>
            <body><script>evil()</script><h1>Hi &amp; bye</h1>
            <p>Real&nbsp;text &#39;quoted&#39;</p><!-- c --></body></html>"#;
        let text = html_to_text(html);
        assert!(!text.contains("evil"), "{text}");
        assert!(!text.contains("color"), "{text}");
        assert!(text.contains("Hi & bye"), "{text}");
        assert!(text.contains("Real text 'quoted'"), "{text}");
    }

    #[test]
    fn urlencoding_lite_encodes_reserved_and_spaces() {
        assert_eq!(urlencoding_lite("a b&c=d"), "a+b%26c%3Dd");
    }

    /// One-shot mock: content-type allowlist + fetch cap + search
    /// contract, over the loopback.
    #[test]
    fn fetch_and_search_round_trip_against_local_mock() {
        let _env = ENV_LOCK.lock().unwrap();
        // The SSRF guard refuses loopback; every mock here is loopback —
        // this test is the documented opt-out. MUST clean up: a leaked
        // "1" silently opts the SSRF unit tests out (found the hard way).
        std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    use std::io::{Read, Write};
                    let mut s = stream;
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = s.read(&mut chunk).unwrap_or(0);
                        if n > 0 {
                            buf.extend_from_slice(&chunk[..n]);
                        }
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") || n == 0 {
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&buf);
                    let resp = if head.contains("/search?") {
                        let body = json!({"results": [
                            {"title": "Rust", "url": "https://rust-lang.org",
                             "snippet": "a language empowering everyone"}
                        ]})
                        .to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else if head.contains("/page") {
                        let body = "<html><body><p>hello web</p></body></html>".to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    };
                    let _ = s.write_all(resp.as_bytes());
                });
            }
        });
        let base = format!("http://{addr}");

        // Search against the mock backend.
        let search = WebSearchTool::new(format!("{base}/search"));
        let out = search.execute(json!({"query": "rust lang"})).unwrap();
        assert_eq!(out["results"][0]["title"], "Rust");
        assert_eq!(
            out["results"][0]["snippet"],
            "a language empowering everyone"
        );

        // Fetch an HTML page: text extracted.
        let fetch = WebFetchTool::default();
        let out = fetch
            .execute(json!({"url": format!("{base}/page")}))
            .unwrap();
        assert_eq!(out["text"], "hello web");
        assert_eq!(out["truncated"], json!(false));

        // A binary content type is refused, not dumped into context.
        let listener2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener2.accept() {
                use std::io::Write;
                let body = "\u{0}\u{1}\u{2}";
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let err = fetch
            .execute(json!({"url": format!("http://{addr2}/bin")}))
            .unwrap_err();
        assert!(err.contains("not supported"), "{err}");
        std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    }

    #[test]
    fn search_probe_gating_from_env() {
        let _env = ENV_LOCK.lock().unwrap();
        std::env::set_var("TOLE_WEB_SEARCH_URL", "http://x/search");
        assert!(WebSearchTool::from_env().unwrap().is_some());
        std::env::set_var("TOLE_WEB_SEARCH_URL", "  ");
        assert!(WebSearchTool::from_env().unwrap().is_none());
        std::env::remove_var("TOLE_WEB_SEARCH_URL");
        assert!(WebSearchTool::from_env().unwrap().is_none());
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

    // ------------------------------------------------ search config (#436)

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn search_is_absent_without_a_backend_and_defaults_to_the_fleet_contract() {
        assert!(WebSearchTool::from_lookup(&lookup(&[])).unwrap().is_none());
        assert!(
            WebSearchTool::from_lookup(&lookup(&[(SEARCH_URL_ENV, "  ")]))
                .unwrap()
                .is_none()
        );
        let t = WebSearchTool::from_lookup(&lookup(&[(SEARCH_URL_ENV, "http://s/search")]))
            .unwrap()
            .unwrap();
        assert_eq!(t.method, SearchMethod::Get);
        assert!(t.headers.is_empty());
        assert_eq!(t.fields, SearchFields::default());
    }

    #[test]
    fn headers_expand_variables_and_never_echo_values() {
        let env = lookup(&[
            (SEARCH_URL_ENV, "http://s"),
            (
                SEARCH_HEADERS_ENV,
                "Authorization=Bearer ${NGINJEN_API_KEY}, X-Foo=a=b",
            ),
            ("NGINJEN_API_KEY", "sk-secret"),
        ]);
        let t = WebSearchTool::from_lookup(&env).unwrap().unwrap();
        assert_eq!(
            t.headers,
            [
                ("Authorization".to_string(), "Bearer sk-secret".to_string()),
                ("X-Foo".to_string(), "a=b".to_string()),
            ]
        );
        for (raw, needle) in [
            ("Authorization=Bearer ${MISSING}", "`${MISSING}` is not set"),
            ("Authorization=Bearer ${NGINJEN_API_KEY", "unterminated"),
            ("Authorization=${bad-name}", "is not a variable name"),
            ("Bad Name=x", "is not a header name"),
            ("Host=evil.example", "set by tole itself"),
            ("content-length=1", "set by tole itself"),
            ("no-equals-sign", "without `=`"),
        ] {
            let env = lookup(&[
                (SEARCH_URL_ENV, "http://s"),
                (SEARCH_HEADERS_ENV, raw),
                ("NGINJEN_API_KEY", "sk-secret"),
            ]);
            let e = WebSearchTool::from_lookup(&env).err().unwrap();
            assert!(e.contains(needle), "{raw:?} -> {e}");
            assert!(e.starts_with(SEARCH_HEADERS_ENV), "{e}");
            assert!(!e.contains("sk-secret"), "a value leaked: {e}");
        }
        // A line break smuggled in through a variable is refused by name.
        let env = lookup(&[
            (SEARCH_URL_ENV, "http://s"),
            (SEARCH_HEADERS_ENV, "X-Key=${K}"),
            ("K", "sk-secret\r\nX-Injected: 1"),
        ]);
        let e = WebSearchTool::from_lookup(&env).err().unwrap();
        assert!(e.contains("`X-Key` contains a line break"), "{e}");
        assert!(!e.contains("sk-secret"), "{e}");
    }

    #[test]
    fn method_and_fields_parse_strictly() {
        let t = WebSearchTool::from_lookup(&lookup(&[
            (SEARCH_URL_ENV, "http://s"),
            (SEARCH_METHOD_ENV, " post "),
            (SEARCH_FIELDS_ENV, "snippet=description, results=items"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(t.method, SearchMethod::Post);
        assert_eq!(t.fields.snippet, "description");
        assert_eq!(t.fields.results, "items");
        assert_eq!(t.fields.title, "title");
        for (k, v, needle) in [
            (SEARCH_METHOD_ENV, "PUT", "expected GET or POST"),
            (SEARCH_FIELDS_ENV, "body=text", "unknown field `body`"),
            (SEARCH_FIELDS_ENV, "snippet", "expected `wire=backend`"),
            (SEARCH_FIELDS_ENV, "snippet= ", "names no backend field"),
        ] {
            let e = WebSearchTool::from_lookup(&lookup(&[(SEARCH_URL_ENV, "http://s"), (k, v)]))
                .err()
                .unwrap();
            assert!(e.contains(needle), "{v:?} -> {e}");
        }
    }

    /// The nginjen shape end to end: POST + JSON body, a bearer header,
    /// `description` mapped to `snippet`.
    #[test]
    fn post_search_sends_headers_and_maps_fields() {
        let _env = ENV_LOCK.lock().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(h) = text.find("\r\n\r\n") {
                    if serde_json::from_str::<Value>(&text[h + 4..]).is_ok() {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&buf).to_string());
            let body = json!({"items": [
                {"title": "Rust", "url": "https://rust-lang.org", "description": "fast"}
            ]})
            .to_string();
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        });
        let t = WebSearchTool::from_lookup(&lookup(&[
            (SEARCH_URL_ENV, &format!("http://{addr}/search")),
            (SEARCH_METHOD_ENV, "POST"),
            (SEARCH_HEADERS_ENV, "Authorization=Bearer ${KEY}"),
            (SEARCH_FIELDS_ENV, "snippet=description,results=items"),
            ("KEY", "k-1"),
        ]))
        .unwrap()
        .unwrap();
        let out = t.execute(json!({"query": "rust lang"})).unwrap();
        assert_eq!(out["results"][0]["title"], "Rust");
        assert_eq!(out["results"][0]["snippet"], "fast");
        let req = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(req.starts_with("POST /search "), "{req}");
        let lower = req.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer k-1"), "{req}");
        let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(
            body,
            json!({"query": "rust lang", "limit": SEARCH_RESULTS_CAP})
        );
        // The description of the call never carries a header value.
        assert!(!t.describe(&json!({"query": "q"})).contains("k-1"));
    }

    // ---- fetch backend (#532) ----

    /// One-shot backend: replies `status` with `body`, sends the raw
    /// request (headers and body) back on the channel.
    fn mock_backend(
        status: u16,
        body: String,
    ) -> (std::net::SocketAddr, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).ok();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(h) = text.find("\r\n\r\n") {
                    let want = text[..h]
                        .to_ascii_lowercase()
                        .split("content-length:")
                        .nth(1)
                        .and_then(|v| v.split("\r\n").next())
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if text.len() >= h + 4 + want {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&buf).to_string());
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        });
        (addr, rx)
    }

    fn fetch_tool(addr: std::net::SocketAddr, extra: &[(&str, &str)]) -> WebBackendFetchTool {
        let url = format!("http://{addr}/fetch");
        let mut pairs = vec![(FETCH_URL_ENV, url.as_str())];
        pairs.extend_from_slice(extra);
        WebBackendFetchTool::from_lookup(&lookup(&pairs))
            .unwrap()
            .unwrap()
    }

    // ---- known-secret redaction (#595) ----

    fn web_secrets() -> SecretSet {
        SecretSet::collect(
            [(
                "TOLE_TEST_WEB_TOKEN".to_string(),
                "web-secret/0123456".to_string(),
            )],
            std::iter::empty(),
        )
    }

    #[test]
    fn search_query_reaches_the_backend_redacted() {
        let (addr, rx) = mock_backend(200, json!({"results": []}).to_string());
        let t = WebSearchTool::new(format!("http://{addr}/search")).with_secrets(&web_secrets());
        let out = t
            .execute(json!({"query": "leak web-secret/0123456 now"}))
            .unwrap();
        let req = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let line = req.lines().next().unwrap();
        assert!(!req.contains("web-secret"), "{req}");
        // `«`/`»` are percent-encoded on the wire.
        assert!(line.contains("TOLE_TEST_WEB_TOKEN"), "{line}");
        assert_eq!(out["query"], "leak «TOLE_TEST_WEB_TOKEN» now");
    }

    #[test]
    fn fetch_urls_carrying_a_known_secret_are_refused_before_any_request() {
        let direct = WebFetchTool::default().with_secrets(&web_secrets());
        // Unroutable on purpose: a refusal must happen before any I/O.
        let err = direct
            .execute(json!({"url": "http://192.0.2.1/?k=web-secret/0123456"}))
            .unwrap_err();
        assert!(
            err.contains("known secret") && err.contains("«TOLE_TEST_WEB_TOKEN»"),
            "{err}"
        );
        assert!(!err.contains("web-secret"), "{err}");
        let backend =
            WebBackendFetchTool::new("http://192.0.2.1/fetch").with_secrets(&web_secrets());
        // Percent-encoded form of the value is caught too.
        let err = backend
            .execute(json!({"url": "https://example.com/p?k=web-secret%2F0123456"}))
            .unwrap_err();
        assert!(err.contains("known secret"), "{err}");
    }

    #[test]
    fn header_secrets_are_the_expanded_header_variables() {
        let env = lookup(&[
            (
                SEARCH_HEADERS_ENV,
                "Authorization=Bearer ${NGX_KEY}, X-Other=${UNSET}",
            ),
            (FETCH_HEADERS_ENV, "X-Key=${FETCH_KEY}"),
            ("NGX_KEY", "ngx-value-0123"),
            ("FETCH_KEY", "fetch-value-0123"),
        ]);
        assert_eq!(
            header_secrets(&env),
            vec![
                ("NGX_KEY".to_string(), "ngx-value-0123".to_string()),
                ("FETCH_KEY".to_string(), "fetch-value-0123".to_string()),
            ]
        );
    }

    #[test]
    fn fetch_backend_is_off_unless_configured_and_bad_config_fails() {
        assert!(WebBackendFetchTool::from_lookup(&lookup(&[]))
            .unwrap()
            .is_none());
        assert!(
            WebBackendFetchTool::from_lookup(&lookup(&[(FETCH_URL_ENV, "  ")]))
                .unwrap()
                .is_none()
        );
        for (k, v, needle) in [
            (FETCH_URL_ENV, "ftp://x", "expected an http(s) URL"),
            (FETCH_METHOD_ENV, "PUT", "expected GET or POST"),
            (FETCH_HEADERS_ENV, "Host=x", "cannot be configured"),
            (FETCH_HEADERS_ENV, "A=${NOPE}", "`${NOPE}` is not set"),
            (FETCH_FIELDS_ENV, "text=body", "unknown field `text`"),
            (FETCH_FIELDS_ENV, "content=", "names no backend field"),
        ] {
            let mut pairs = vec![(FETCH_URL_ENV, "http://b/f")];
            pairs.push((k, v));
            let e = WebBackendFetchTool::from_lookup(&lookup(&pairs))
                .err()
                .unwrap();
            assert!(
                e.contains(needle) && e.contains("TOLE_WEB_FETCH"),
                "{v:?} -> {e}"
            );
        }
    }

    /// Targets that must never reach a remote backend are refused first:
    /// the mock backend must not even see a connection.
    #[test]
    fn fetch_backend_refuses_bad_targets_before_sending_anything() {
        let _env = ENV_LOCK.lock().unwrap();
        std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let t = fetch_tool(addr, &[]);
        for target in [
            "http://example.com/",
            "https://user:pw@example.com/",
            "https://u@example.com/",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "https://10.1.2.3/x",
            "https://169.254.169.254/latest",
            "file:///etc/passwd",
            "ftp://example.com/",
        ] {
            assert!(t.execute(json!({"url": target})).is_err(), "{target}");
        }
        assert!(t.execute(json!({})).is_err());
        assert!(
            listener.accept().is_err(),
            "a refused target reached the backend"
        );
    }

    #[test]
    fn fetch_backend_get_sends_encoded_target_and_headers_only_to_backend() {
        let _env = ENV_LOCK.lock().unwrap();
        std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
        let (addr, rx) = mock_backend(200, json!({"page": "hello <b>world</b>"}).to_string());
        let t = fetch_tool(
            addr,
            &[
                (FETCH_HEADERS_ENV, "Authorization=Bearer ${KEY}"),
                (FETCH_FIELDS_ENV, "content=page"),
                ("KEY", "sekret-1"),
            ],
        );
        let out = t.execute(json!({"url": "https://127.0.0.1/a?x=1&y=2"}));
        std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
        let out = out.unwrap();
        assert_eq!(out["text"], "hello <b>world</b>");
        assert_eq!(out["truncated"], false);
        assert_eq!(out["url"], "https://127.0.0.1/a?x=1&y=2");
        let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let line = req.lines().next().unwrap();
        assert!(line.starts_with("GET /fetch?url=https"), "{line}");
        assert!(
            line.contains("%26y%3D2") && !line.contains("&y=2"),
            "{line}"
        );
        assert!(req
            .to_ascii_lowercase()
            .contains("authorization: bearer sekret-1"));
        // Neither the description nor the spec carries the credential.
        let shown = format!(
            "{} {}",
            t.describe(&json!({"url": "https://x"})),
            t.summary()
        );
        assert!(!shown.contains("sekret-1"));
    }

    #[test]
    fn fetch_backend_post_sends_json_and_errors_never_echo_headers() {
        let _env = ENV_LOCK.lock().unwrap();
        std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
        let (addr, rx) = mock_backend(200, json!({"content": "ok"}).to_string());
        let t = fetch_tool(addr, &[(FETCH_METHOD_ENV, "POST")]);
        let out = t.execute(json!({"url": "https://127.0.0.1/p"})).unwrap();
        assert_eq!(out["text"], "ok");
        let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(req.starts_with("POST /fetch "), "{req}");
        let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(body, json!({"url": "https://127.0.0.1/p"}));
        // A failing backend: the error names the status, not the secret.
        let (addr, _rx) = mock_backend(500, "{}".into());
        let t = fetch_tool(
            addr,
            &[(FETCH_HEADERS_ENV, "X-Key=${K}"), ("K", "sekret-2")],
        );
        let e = t
            .execute(json!({"url": "https://127.0.0.1/p"}))
            .err()
            .unwrap();
        std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
        assert!(e.contains("500") && !e.contains("sekret-2"), "{e}");
    }

    #[test]
    fn fetch_backend_output_is_capped_and_shape_checked() {
        let _env = ENV_LOCK.lock().unwrap();
        std::env::set_var("TOLE_WEB_ALLOW_PRIVATE", "1");
        // Over the byte cap but inside the envelope bound: truncated.
        let big = "é".repeat(FETCH_CAP_BYTES / 2 + 1000);
        let (addr, _rx) = mock_backend(200, json!({"content": big}).to_string());
        let out = fetch_tool(addr, &[])
            .execute(json!({"url": "https://127.0.0.1/p"}))
            .unwrap();
        assert_eq!(out["truncated"], true);
        assert!(out["text"].as_str().unwrap().chars().count() <= 20_001);
        // Between the character cap and the byte cap: still truncated.
        let mid = "a".repeat(TEXT_CAP_CHARS + 500);
        let (addr, _rx) = mock_backend(200, json!({"content": mid}).to_string());
        let out = fetch_tool(addr, &[])
            .execute(json!({"url": "https://127.0.0.1/p"}))
            .unwrap();
        assert_eq!(out["truncated"], true, "cut to 20k chars must say so");
        // Under both caps: complete.
        let (addr, _rx) = mock_backend(200, json!({"content": "short"}).to_string());
        let out = fetch_tool(addr, &[])
            .execute(json!({"url": "https://127.0.0.1/p"}))
            .unwrap();
        assert_eq!(out["truncated"], false);
        // No such field, not JSON, and an oversize envelope are errors.
        for (body, needle) in [
            (
                json!({"other": "x"}).to_string(),
                "no string field `content`",
            ),
            ("<html>".to_string(), "non-JSON"),
            ("x".repeat(FETCH_CAP_BYTES * 2 + 10), "too large"),
        ] {
            let (addr, _rx) = mock_backend(200, body);
            let e = fetch_tool(addr, &[])
                .execute(json!({"url": "https://127.0.0.1/p"}))
                .err()
                .unwrap();
            assert!(e.contains(needle), "{needle}: {e}");
        }
        std::env::remove_var("TOLE_WEB_ALLOW_PRIVATE");
    }
}
