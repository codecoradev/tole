use super::*;

fn env<'a>(k: &'a str, v: &'a str) -> impl Fn(&str) -> Option<String> + 'a {
    move |n: &str| (n == k).then(|| v.to_string())
}

#[test]
fn a_terminal_passes_and_a_session_is_refused() {
    assert!(check(&|_: &str| None, "tole cron create").is_ok());
    assert!(check(&env("TOLE_UNDER_SESSION", "1"), "tole cron create").is_err());
    assert!(check(&env("TOLE_AGENT_DEPTH", "1"), "tole cron resume").is_err());
    assert!(check(&env("TOLE_AGENT_DEPTH", "0"), "x").is_ok());
    assert!(check(&env("TOLE_UNDER_SESSION", ""), "x").is_ok());
}
