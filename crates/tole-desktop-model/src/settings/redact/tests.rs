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
