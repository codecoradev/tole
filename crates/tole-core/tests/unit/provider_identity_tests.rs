//! `provider::identity` (a child module, kept in `tests/unit` for the size guard).

use super::host_of;

#[test]
fn only_the_host_and_port_of_a_base_url_are_its_name() {
    for (url, want) in [
        ("https://api.example.com/v1", "api.example.com"),
        ("http://127.0.0.1:8080/v1", "127.0.0.1:8080"),
        ("http://[::1]:8080/v1", "[::1]:8080"),
        ("http://[::1]", "[::1]"),
        ("https://user:pass@gw.example/v1?key=abc#f", "gw.example"),
        ("https://user:p@ss@gw.example/v1", "gw.example"),
        ("https://gw.example?key=abc", "gw.example"),
    ] {
        assert_eq!(host_of(url), Some(want), "{url}");
    }
}

#[test]
fn a_url_that_could_give_away_a_credential_has_no_name() {
    for url in [
        "https://user:pa/ss@gw.example/v1",
        "https://user:pa?ss@gw.example/v1",
        "https://user:pa#ss@gw.example/v1",
        "https://user:pa\\ss@gw.example/v1",
        "https://user:secret/v1",
        "https://gw.example:/v1",
        "https:///v1",
        "https://gw example/v1",
        "sk-not-a-url",
        "",
    ] {
        assert_eq!(host_of(url), None, "{url}");
    }
}
