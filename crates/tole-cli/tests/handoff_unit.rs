//! Unit test of the role child's handoff wiring (#383), moved from
//! `src/handoff.rs` (public API only) to keep the size guard's crate total down.

use tole_cli::handoff::{tool_from_env, ENV_HANDOFF, ENV_ROLE};
use tole_core::tool::Tool;

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |k| {
        pairs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    }
}

#[test]
fn a_role_child_gets_the_tool_and_nothing_else_does() {
    let t = tool_from_env(&env(&[(ENV_ROLE, "fix"), (ENV_HANDOFF, "/x/handoff.json")]));
    assert_eq!(
        t.map(|t| t.name().to_string()),
        Some("handoff_submit".into())
    );
    assert!(tool_from_env(&env(&[])).is_none());
    assert!(
        tool_from_env(&env(&[(ENV_ROLE, "fix")])).is_none(),
        "no path"
    );
    assert!(tool_from_env(&env(&[(ENV_ROLE, "boss"), (ENV_HANDOFF, "/x")])).is_none());
    assert!(tool_from_env(&env(&[(ENV_ROLE, "fix"), (ENV_HANDOFF, " ")])).is_none());
}
