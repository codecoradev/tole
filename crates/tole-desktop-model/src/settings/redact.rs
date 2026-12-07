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
const PREFIXES: [(&str, usize); 20] = [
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
    ("AKIA", 12),
    ("ASIA", 12),
    ("AIza", 30),
    ("hf_", 30),
    ("npm_", 30),
];

/// Names that, written bare before a colon (`password:x`), say what follows is
/// a credential. A longer name (`mcp:oauth:*`) is not enough there: an allow
/// pattern is a review list, and hiding it hides what the owner came to see.
const STRONG_NAMES: [&str; 14] = [
    "token",
    "secret",
    "password",
    "passwd",
    "pwd",
    "apikey",
    "api_key",
    "api-key",
    "apitoken",
    "authorization",
    "credential",
    "credentials",
    "cookie",
    "private_key",
];

/// The characters a token is made of (base64, base64url and the dots of a
/// JWT); every other character, a quote, a bracket, a backtick, a comma, ends
/// a word.
fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=')
}

/// Whether `text` holds a credential: a known prefix after any non-letter, a
/// JSON web token, a long run of hex, a long mixed-case base64 run, `Bearer`,
/// a PEM header, a user and password in a URL, or a `name=value` pair whose
/// name says it holds one (in a query string, a config line or JSON).
pub fn looks_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("bearer ") || lower.contains("-----begin") {
        return true;
    }
    has_prefixed_token(text)
        || text.split(|c: char| !token_char(c)).any(piece_looks_secret)
        || url_has_userinfo(text)
        || assigns_a_secret(text)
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

/// `scheme://user:password@host`: the password is in the text.
fn url_has_userinfo(text: &str) -> bool {
    text.match_indices("://").any(|(at, _)| {
        let rest = &text[at + 3..];
        let authority = rest
            .split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
            .next()
            .unwrap_or("");
        authority
            .rsplit_once('@')
            .is_some_and(|(userinfo, _)| userinfo.contains(':'))
    })
}

/// `name=value`, `name: value`, `"name": "value"`, with any spaces and quotes
/// around the name and the separator, where the name says it holds a
/// credential. A colon with nothing after it but the value (`password:x`)
/// counts only for a name that is itself a credential word.
fn assigns_a_secret(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let quote = |c: char| matches!(c, '"' | '\'' | '`');
    (0..chars.len()).any(|at| {
        let sep = chars[at];
        if sep != '=' && sep != ':' {
            return false;
        }
        // The name: back over spaces and quotes, then name characters.
        let mut i = at;
        while i > 0 && (chars[i - 1].is_whitespace() || quote(chars[i - 1])) {
            i -= 1;
        }
        let quoted = i < at && chars[i..at].iter().any(|c| quote(*c));
        let end = i;
        while i > 0
            && (chars[i - 1].is_ascii_alphanumeric() || matches!(chars[i - 1], '_' | '-' | '.'))
        {
            i -= 1;
        }
        let name: String = chars[i..end].iter().collect();
        // The value: past spaces and quotes, something is there.
        let mut j = at + 1;
        while j < chars.len() && (chars[j].is_whitespace() || quote(chars[j])) {
            j += 1;
        }
        let spaced = j > at + 1;
        if name.is_empty() || j >= chars.len() {
            return false;
        }
        if sep == '=' || quoted || spaced {
            is_secret_name(&name)
        } else {
            STRONG_NAMES.contains(&name.to_lowercase().as_str())
        }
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
    if n >= 32 && word.chars().all(|c| c.is_ascii_hexdigit()) {
        return true;
    }
    n >= 40
        && word.chars().all(token_char)
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_credential_shapes_are_hidden() {
        for secret in [
            "sk-abcdefghijklmnop",
            "ghp_0123456789abcdef0123",
            "github_pat_11AAAAAAAAAA",
            "xoxb-123-456-abc",
            "AKIAIOSFODNN7EXAMPLE",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.e30.abc",
            "0123456789abcdef0123456789abcdef",
            "Zm9vYmFyQmF6MTIzNDU2Nzg5MEFiQ2RlRmdIaUprTG1O",
            "Bearer abc",
            "-----BEGIN PRIVATE KEY-----",
        ] {
            assert!(looks_secret(secret), "{secret}");
            assert_eq!(Shown::of(secret, 80), Shown::Secret, "{secret}");
        }
    }

    #[test]
    fn ordinary_words_and_model_names_are_drawn() {
        for plain in [
            "read_file",
            "mcp:nginjen:*",
            "mcp:oauth:*",
            "mcp:keycloak:read",
            "mcp:authzed:*",
            "npm_install",
            "npm_install_dependencies",
            "task-force-assessment-plan",
            "https://example.com/docs?page=2&sort=asc",
            "ssh://git@github.com/org/repo",
            "claude-sonnet-4-5-20250929",
            "meta-llama/llama-3.1-70b-instruct",
            "profile-reviewer",
            "Checks the result before it goes out",
        ] {
            assert!(!looks_secret(plain), "{plain}");
            assert_eq!(Shown::of(plain, 80), Shown::Text(plain.to_owned()));
        }
    }

    #[test]
    fn a_secret_inside_a_sentence_hides_the_whole_value() {
        assert_eq!(
            Shown::of("use key sk-abcdefghijklmnop please", 80),
            Shown::Secret
        );
        assert_eq!(Shown::of("api_key=abcdef123456", 80), Shown::Secret);
        assert_eq!(Shown::of("password: hunter2", 80), Shown::Secret);
        assert_eq!(Shown::of("mcp:nginjen:*", 80).text(), Some("mcp:nginjen:*"));
    }

    #[test]
    fn a_credential_is_found_behind_any_delimiter() {
        let key = "sk-abcdefghijklmnop";
        let ghp = "ghp_0123456789abcdef0123";
        let aws = "AKIAIOSFODNN7EXAMPLE";
        for text in [
            format!("`{key}`"),
            format!("<{ghp}>"),
            format!("{{{{{aws}}}}}"),
            format!("key/{key}"),
            format!("\"{key}\""),
            format!("'{key}'"),
            format!("[{key}]"),
            format!("{{{key}}}"),
            format!("a,{key},b"),
            format!("a;{key};b"),
            format!("a|{key}|b"),
            format!("a>{key}<b"),
            format!("*{key}*"),
            format!("({key})"),
            format!("x={key}"),
            format!("path/to/{ghp}/more"),
            "https://user:pw@example.com/repo".to_owned(),
            "postgres://admin:hunter2@db:5432/app".to_owned(),
            "https://example.com/cb?token=abc123".to_owned(),
            "https://example.com/cb?a=1&key=abc123".to_owned(),
            "https://example.com/?access_token=abc123".to_owned(),
            "`0123456789abcdef0123456789abcdef`".to_owned(),
            "<eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.e30.abc>".to_owned(),
        ] {
            assert!(looks_secret(&text), "{text}");
            assert_eq!(Shown::of(&text, 200), Shown::Secret, "{text}");
        }
    }

    #[test]
    fn an_assignment_is_found_with_any_spaces_and_quotes() {
        for text in [
            "api_key = x1",
            "api_key=x1",
            "api_key =x1",
            "password : hunter2",
            "password: hunter2",
            "password:hunter2",
            "\"token\" : \"abc\"",
            "\"token\": \"abc\"",
            "{\"api-key\":\"abc\"}",
            "'secret' = 'abc'",
            "`password`: `abc`",
            "export CLIENT_SECRET = abc",
            "Authorization: abc",
            "token=abc",
        ] {
            assert!(looks_secret(text), "{text}");
        }
        for text in [
            "token",
            "api_key =",
            "password:",
            "key",
            "name: Bob",
            "a = b",
        ] {
            assert!(!looks_secret(text), "{text}");
        }
    }

    #[test]
    fn a_name_that_only_starts_like_a_token_is_not_one() {
        assert!(!looks_secret("npm_install"));
        assert!(!looks_secret("sk-short"));
        assert!(!looks_secret("risk-assessment-for-the-whole-team"));
        // The same prefix with a real token body is.
        assert!(looks_secret("npm_abcdefghijklmnopqrstuvwxyz0123456789"));
        assert!(looks_secret("hf_abcdefghijklmnopqrstuvwxyz0123456789"));
    }

    #[test]
    fn plain_words_hide_a_credential_and_cut_the_rest() {
        assert_eq!(Shown::plain("`sk-abcdefghijklmnop`", 80), "Set (hidden)");
        assert_eq!(Shown::plain("fine\u{202e}", 80), "fine");
        assert_eq!(Shown::plain(&"y".repeat(500), 10).chars().count(), 10);
    }

    #[test]
    fn a_name_that_says_credential_hides_its_value_whatever_it_is() {
        for name in [
            "api_key",
            "API-TOKEN",
            "client_secret",
            "password",
            "Authorization",
        ] {
            assert_eq!(Shown::named(name, "hello", 80), Shown::Secret, "{name}");
        }
        assert_eq!(
            Shown::named("light", "gpt-4o-mini", 80).text(),
            Some("gpt-4o-mini")
        );
    }

    #[test]
    fn hidden_characters_cannot_split_a_key_out_of_the_check() {
        // Cleaned first, then looked at: the zero-width marks do not hide it.
        assert_eq!(Shown::of("s\u{200B}k-abcdefghijklmnop", 80), Shown::Secret);
        assert_eq!(Shown::of("sk-\u{202E}abcdefghijklmnop", 80), Shown::Secret);
    }

    #[test]
    fn the_cut_cannot_hide_a_key_either() {
        let long = format!("{} sk-abcdefghijklmnop", "x".repeat(200));
        assert_eq!(Shown::of(&long, 40), Shown::Secret);
        let plain = Shown::of(&"y".repeat(500), 40);
        assert_eq!(plain.text().map(|t| t.chars().count()), Some(40));
    }

    #[test]
    fn hostile_text_is_cleaned_before_it_is_drawn() {
        let shown = Shown::of("a\nb\u{202E}c\u{1b}[31m", 80);
        let text = shown.text().expect("plain");
        assert!(!text.chars().any(crate::is_hidden_char), "{text:?}");
    }
}
