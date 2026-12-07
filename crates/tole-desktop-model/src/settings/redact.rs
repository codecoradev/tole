//! A value from the serve that may be a credential is never drawn.
//!
//! The serve already redacts what it sends (`GET /profiles` runs its rows
//! through the secret set), and a settings page never asks for a key. This is
//! the second line: a text that looks like a credential, or that sits under a
//! key whose name says it is one, is shown only as "set", whatever its
//! characters are. The check is deliberately wide: hiding a harmless value is
//! a small loss, drawing a key is not.

use crate::plain::printable;

/// The most characters looked at in one value: a longer one is cut first, so a
/// hostile megabyte costs no more than a long line.
const LOOKED_AT: usize = 4096;

/// A value as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// The cleaned, cut text.
    Text(String),
    /// The value looks like a credential: only the fact that it is set is
    /// shown, never one character of it.
    Secret,
}

impl Shown {
    /// `text` cleaned (`printable`) and cut to `max`; a credential-looking text
    /// is [`Shown::Secret`]. The check runs on the whole cleaned text, before
    /// the cut and after the cleaning, so neither can hide a key from it.
    pub fn of(text: &str, max: usize) -> Shown {
        let clean = printable(&head(text), LOOKED_AT);
        if looks_secret(&clean) {
            Shown::Secret
        } else {
            Shown::Text(printable(&clean, max))
        }
    }

    /// The value of a setting called `name`: a name that says it holds a
    /// credential hides any value.
    pub fn named(name: &str, value: &str, max: usize) -> Shown {
        if is_secret_name(&printable(&head(name), LOOKED_AT)) {
            Shown::Secret
        } else {
            Shown::of(value, max)
        }
    }

    /// `text` for a label that is drawn as plain words (a name, a version, an
    /// error): cleaned, cut and, if it looks like a credential, the words that
    /// say a value is set and hidden.
    pub fn plain(text: &str, max: usize) -> String {
        match Shown::of(text, max) {
            Shown::Text(t) => t,
            Shown::Secret => crate::strings::settings::SECRET_SET.to_owned(),
        }
    }

    /// The text, `None` for a hidden value.
    pub fn text(&self) -> Option<&str> {
        match self {
            Shown::Text(t) => Some(t),
            Shown::Secret => None,
        }
    }
}

fn head(s: &str) -> String {
    s.chars().take(LOOKED_AT).collect()
}

/// Whether a setting's name says its value is a credential.
pub fn is_secret_name(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "key",
        "token",
        "secret",
        "passw",
        "credential",
        "auth",
        "bearer",
        "cookie",
        "private",
    ]
    .iter()
    .any(|word| name.contains(word))
}

/// The starts of the credentials the well-known services hand out, and how
/// many characters of token body must follow for it to count: a name such as
/// `npm_install` starts like a token and is not one.
const PREFIXES: [(&str, usize); 25] = [
    ("sk-", 16),
    ("sk_", 16),
    ("pk_", 16),
    ("rk_", 16),
    ("ghp_", 20),
    ("gho_", 20),
    ("ghu_", 20),
    ("ghs_", 20),
    ("ghr_", 20),
    ("github_pat_", 10),
    ("glpat-", 20),
    ("xoxb-", 10),
    ("xoxp-", 10),
    ("xoxa-", 10),
    ("xoxs-", 10),
    ("xoxe-", 10),
    ("xoxr-", 10),
    ("xapp-", 10),
    ("SG.", 20),
    ("dop_v1_", 40),
    ("AKIA", 12),
    ("ASIA", 12),
    ("AIza", 30),
    ("hf_", 30),
    ("npm_", 30),
];

/// A name, lowercased with `_ - .` and spaces removed, that ENDS in one of
/// these says its value is a credential (`client_secret`, `X-Auth-Token`,
/// `db_password`, `openai_api_key`).
const NAME_ENDINGS: [&str; 15] = [
    "token",
    "secret",
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "apikey",
    "authorization",
    "credential",
    "credentials",
    "cookie",
    "privatekey",
    "secretkey",
    "accesskey",
    "bearer",
];

/// Whole segments of a name (split on `_ - .` and camelCase boundaries) that
/// say so on their own, wherever they stand in the name (`token_count` too).
const NAME_SEGMENTS: [&str; 12] = [
    "token",
    "tokens",
    "secret",
    "secrets",
    "password",
    "passwords",
    "passwd",
    "passphrase",
    "credential",
    "credentials",
    "cookie",
    "authorization",
];

/// Words that make a bare `key` segment a credential (`api_key`, `secretKey`).
const KEY_QUALIFIERS: [&str; 8] = [
    "api",
    "secret",
    "access",
    "private",
    "signing",
    "encryption",
    "master",
    "client",
];

/// Names that are credentials only as a query parameter of a URL.
const QUERY_NAMES: [&str; 6] = [
    "key",
    "sig",
    "signature",
    "code",
    "xamzsignature",
    "xamzcredential",
];

/// The segments of a name: split on anything that is not a letter or digit and
/// at camelCase boundaries (`apiKey`, `ClientSecret`, `APIKey`), lowercased.
fn segments(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let boundary = c.is_ascii_uppercase()
            && prev.is_some_and(|p| {
                p.is_ascii_lowercase()
                    || p.is_ascii_digit()
                    || (p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
            });
        if boundary && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether the name of an assignment (`name=value`, `name: value`) says its
/// value is a credential. Whole segments, not substrings: `Keywords`,
/// `Author`, `Monkey`, `keychain` and `Unauthorized` are plain words. A bare
/// `key` is not enough (`api key: missing` is a sentence); `api_key` is.
/// `Shown::named` keeps the wider substring check ([`is_secret_name`]): there
/// the name is a config key, not a word of a sentence.
fn name_is_credential(name: &str) -> bool {
    let segs = segments(name);
    let glued: String = segs.concat();
    NAME_ENDINGS.iter().any(|e| glued.ends_with(e))
        || segs.iter().any(|s| NAME_SEGMENTS.contains(&s.as_str()))
        || segs
            .windows(2)
            .any(|w| w[1] == "key" && KEY_QUALIFIERS.contains(&w[0].as_str()))
}

/// The characters a token is made of (base64, base64url and the dots of a
/// JWT); every other character, a quote, a bracket, a backtick, a comma, ends
/// a word.
fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=')
}

/// Whether `text` holds a credential: a known prefix after any non-letter, a
/// JSON web token, a long unbroken base64 run, a lone hex string, `Bearer`, a
/// PEM header, a user and password (or a token) in a URL, or a `name=value`
/// pair whose name says it holds one (in a query string, a config line, JSON,
/// escaped JSON or a percent-encoded query).
///
/// This is a heuristic, and these are its accepted limits: free text such as
/// `the password is hunter2`, a bare `Basic <base64>` header and a short
/// credential with no known prefix under a name that does not say so are not
/// found; a hex string inside a sentence or a path (a git SHA) is shown, a hex
/// string that is the whole value is hidden; a `name: value` whose name ends in
/// a credential word is hidden even in an allow pattern (`mcp:token:*`).
pub fn looks_secret(text: &str) -> bool {
    if secret_in(text) {
        return true;
    }
    // A percent-encoded query (`password%3Dhunter2`) is read as it is meant.
    text.contains('%') && secret_in(&percent_decode(text))
}

fn secret_in(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("bearer ") || lower.contains("-----begin") {
        return true;
    }
    is_lone_hex(text)
        || has_prefixed_token(text)
        || text.split(|c: char| !token_char(c)).any(piece_looks_secret)
        || url_has_userinfo(text)
        || assigns_a_secret(text)
}

/// `%XX` escapes decoded (an invalid one is left as it is).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The whole value is one hex string of 32 or more digits (a key, a token, a
/// dashless id), whatever quotes or brackets surround it. A hex string inside
/// a sentence, a path or a URL is not looked at: a git SHA there is a SHA.
fn is_lone_hex(text: &str) -> bool {
    let core = text.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    core.len() >= 32 && core.chars().all(|c| c.is_ascii_hexdigit())
}

/// A known prefix that does not continue a longer word, with a token body.
fn has_prefixed_token(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    PREFIXES.iter().any(|(prefix, body_min)| {
        let p: Vec<char> = prefix.chars().collect();
        (0..chars.len().saturating_sub(p.len() - 1)).any(|i| {
            chars[i..i + p.len()] == p[..]
                && (i == 0 || !chars[i - 1].is_ascii_alphanumeric())
                && chars[i + p.len()..]
                    .iter()
                    .take_while(|c| token_char(**c))
                    .count()
                    >= *body_min
        })
    })
}

/// `scheme://user:password@host`, or `scheme://<token>@host` when the user
/// part is itself shaped like a token: a credential is in the text.
fn url_has_userinfo(text: &str) -> bool {
    text.match_indices("://").any(|(at, _)| {
        let rest = &text[at + 3..];
        let authority = rest
            .split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .next()
            .unwrap_or("");
        authority.rsplit_once('@').is_some_and(|(userinfo, _)| {
            userinfo.contains(':')
                || is_lone_hex(userinfo)
                || has_prefixed_token(userinfo)
                || word_looks_secret(userinfo)
        })
    })
}

/// `name=value`, `name: value`, `"name": "value"` and the same escaped
/// (`\"name\": \"value\"`), with any spaces, quotes and backslashes around the
/// name and the separator, where the name says it holds a credential. A query
/// parameter (after `?` or `&`) is also a credential when it is a signature
/// or a code.
fn assigns_a_secret(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let quote = |c: char| matches!(c, '"' | '\'' | '`' | '\\');
    (0..chars.len()).any(|at| {
        let sep = chars[at];
        if sep != '=' && sep != ':' {
            return false;
        }
        // The name: back over spaces, quotes and backslashes, then name
        // characters.
        let mut i = at;
        while i > 0 && (chars[i - 1].is_whitespace() || quote(chars[i - 1])) {
            i -= 1;
        }
        let end = i;
        while i > 0
            && (chars[i - 1].is_ascii_alphanumeric() || matches!(chars[i - 1], '_' | '-' | '.'))
        {
            i -= 1;
        }
        let name: String = chars[i..end].iter().collect();
        // The value: past spaces, quotes and backslashes, something is there.
        let mut j = at + 1;
        while j < chars.len() && (chars[j].is_whitespace() || quote(chars[j])) {
            j += 1;
        }
        if name.is_empty() || j >= chars.len() {
            return false;
        }
        let in_query = sep == '=' && i > 0 && matches!(chars[i - 1], '?' | '&');
        name_is_credential(&name)
            || (in_query && QUERY_NAMES.contains(&segments(&name).concat().as_str()))
    })
}

fn piece_looks_secret(token: &str) -> bool {
    // The whole token (base64 holds `/`, `+`, `=`), then the parts a path or
    // an assignment puts in front of it (`key/<token>`, `k=<token>`).
    word_looks_secret(token)
        || token
            .split(['/', '='])
            .filter(|p| p.len() < token.len())
            .any(word_looks_secret)
}

fn word_looks_secret(word: &str) -> bool {
    let n = word.chars().count();
    if word.starts_with("ya29.") && n >= 20 {
        return true;
    }
    if word.starts_with("eyJ") && n >= 20 {
        return true;
    }
    // An unbroken run of 40 or more base64 characters with all three kinds. A
    // dot is not base64 (a file name has one), and a path (a leading `/` or
    // three slashes) is a path.
    let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '_' | '-' | '=');
    let path = word.starts_with('/') || word.matches('/').count() >= 3;
    n >= 40
        && !path
        && word.chars().all(base64)
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_shapes;
