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

/// The starts of the credentials the well-known services hand out.
const PREFIXES: [&str; 20] = [
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxs-",
    "AKIA",
    "ASIA",
    "AIza",
    "hf_",
    "npm_",
];

/// Whether `text` holds a word that looks like a credential: a known prefix,
/// a JSON web token, a long run of hex, a long mixed-case base64 run, or the
/// word `Bearer` followed by anything.
pub fn looks_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("bearer ") || lower.contains("-----begin") {
        return true;
    }
    let words: Vec<&str> = text
        .split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '=' | ':' | ',' | ';' | '"' | '\'' | '(' | ')' | '[' | ']'
                )
        })
        .collect();
    words.iter().any(|w| word_looks_secret(w)) || assigns_a_secret(text)
}

/// `name=value` or `name: value` where the name says it holds a credential.
fn assigns_a_secret(text: &str) -> bool {
    text.match_indices(['=', ':']).any(|(at, _)| {
        let before = text[..at].rsplit(char::is_whitespace).next().unwrap_or("");
        let after = text[at + 1..].trim_start();
        !after.is_empty() && is_secret_name(before)
    })
}

fn word_looks_secret(word: &str) -> bool {
    let n = word.chars().count();
    if PREFIXES.iter().any(|p| word.starts_with(p)) && n >= 8 {
        return true;
    }
    if word.starts_with("ya29.") && n >= 20 {
        return true;
    }
    if word.starts_with("eyJ") && n >= 20 {
        return true;
    }
    if n >= 32 && word.chars().all(|c| c.is_ascii_hexdigit()) {
        return true;
    }
    let base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '_' | '-' | '=');
    n >= 40
        && word.chars().all(base64)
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
            "github_pat_11AAAA",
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
