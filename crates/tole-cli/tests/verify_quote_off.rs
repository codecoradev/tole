//! #1519: `verify_quote = false` in the user config leaves the tool out of the
//! roster every face builds from. One test in its own process: the switch is
//! process-wide.

mod common;
use common::TestDir;
use tole_cli::tool_roster::{build, Roster};
use tole_core::approval::{Approver, ToolRequest, Verdict};

struct Deny;
impl Approver for Deny {
    fn decide(&self, _req: &ToolRequest<'_>) -> Verdict {
        Verdict::Deny
    }
}

#[test]
fn the_user_config_turns_verify_quote_off_and_a_project_config_cannot() {
    let dir = TestDir::new("tole-verify-quote-off");
    let parse = |s: &str| tole_cli::config::parse(s, std::path::Path::new("c.toml")).unwrap();
    let (off, on, unset) = (
        parse("verify_quote = false\n"),
        parse("verify_quote = true\n"),
        parse(""),
    );
    // (project, user) -> offered
    for (project, user, offered) in [
        (&unset, &unset, true),
        (&unset, &on, true),
        (&off, &unset, true),
        (&off, &on, true),
        (&unset, &off, false),
        (&on, &off, false),
    ] {
        let cfg = tole_cli::config::layered(project, user);
        tole_cli::tool_config::set_from(Some(&cfg));
        let reg = build(Deny, Roster::new(dir.to_path_buf())).unwrap();
        assert_eq!(reg.get("verify_quote").is_some(), offered);
        assert!(reg.get("web_fetch").is_some(), "only verify_quote goes");
        // A mission is asked for receipts only when it can make them.
        let rule = tole_cli::mission_goal::receipt_rule(&reg);
        assert_eq!(rule.is_empty(), !offered);
    }
    // The project's key is reported, not silently dropped.
    let shown =
        tole_cli::config::render_with(&off, tole_cli::config::PROJECT_TAG, &Default::default());
    let line = shown.iter().find(|l| l.starts_with("verify_quote = false"));
    assert!(line.is_some_and(|l| l.contains("IGNORED")), "{shown:?}");
    let warned = tole_cli::config::project_ignored(&off, "p.toml");
    assert!(warned.iter().any(|w| w.contains("`verify_quote`")));
}
