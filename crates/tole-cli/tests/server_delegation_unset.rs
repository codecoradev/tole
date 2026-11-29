//! #994: a host that opens server sessions without installing the owner's
//! delegation setup gets an error, not a session with no limits. (Own test
//! binary: the setup is a process-wide cell that can be set once.)

mod common;
use common::TestDir;

#[test]
fn a_session_does_not_open_before_the_entrypoint_installs_the_setup() {
    tole_cli::session_host::set_server_skills(
        tole_cli::session::assemble::ServerSkills::new(vec![], true).unwrap(),
    );
    tole_cli::session::owner_mcp::set(vec![]).unwrap();
    let ws = TestDir::new("tole-deleg-unset");
    let open = || {
        tole_cli::session_host::open_session(
            "s-unset",
            ws.to_str().unwrap(),
            false,
            false,
            tole_core::approval::AllowlistApprover::allow_only(vec![]),
            None,
            Some(&ws.join("sessions")),
            vec![],
            vec![],
            tole_core::cancel::CancelToken::default(),
            None,
        )
    };
    let err = open().err().expect("no setup, no session");
    assert!(err.contains("delegation setup is not configured"), "{err}");
    // Nothing was created for the refused session.
    assert!(!ws.join("sessions/s-unset.jsonl").exists());
    tole_cli::session::owner_delegation::set(Default::default());
    assert!(open().is_ok(), "the same call opens once the setup is set");
}
