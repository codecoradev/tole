//! What each face's roster is built from: `FacePolicy` and `roster_for` (#943,
//! #994). Moved from `session/assemble.rs` (module `face_policy_tests`, same
//! test names) because the size guard only lets that file shrink.

use tole_cli::session::assemble::{roster_for, FacePolicy, RosterInputs};

fn inputs<'a>(allow: &'a [String], d: Option<&'a tole_cli::delegate::Setup>) -> RosterInputs<'a> {
    RosterInputs {
        workspace: std::env::temp_dir(),
        plan_mode: false,
        allow_patterns: allow,
        agents_worktree: true,
        delegation: d,
        mcp_specs: &[],
    }
}

/// The roster of each face, pinned (#943): what the face had before
/// `FacePolicy` existed.
#[test]
fn each_face_keeps_the_roster_it_had() {
    let allow = vec!["read_file".to_string()];
    let d = tole_cli::delegate::Setup::default();
    let cwd = std::env::current_dir().unwrap();

    let r = roster_for(&FacePolicy::CLI, inputs(&allow, Some(&d))).unwrap();
    assert_eq!(r.shell_dir, cwd);
    let a = r.agents.expect("cli agents");
    assert!(a.worktrees && a.delegation.is_some());
    assert_eq!(a.parent_allows, allow);

    let r = roster_for(&FacePolicy::MCP_SERVER, inputs(&allow, None)).unwrap();
    assert_eq!(r.shell_dir, cwd);
    assert!(r.agents.is_none());

    // The server session host never turns worktrees on (the CLI's flag only).
    let server = RosterInputs {
        agents_worktree: false,
        ..inputs(&allow, Some(&d))
    };
    let r = roster_for(&FacePolicy::SERVER_SESSION, server).unwrap();
    assert_eq!(r.shell_dir, r.workspace);
    let a = r.agents.expect("server agents");
    assert!(
        !a.worktrees && a.delegation.is_some(),
        "a server session delegates (#994)"
    );
    assert_eq!(a.parent_allows, allow);

    let r = roster_for(&FacePolicy::CRON, inputs(&allow, None)).unwrap();
    assert_eq!(r.shell_dir, r.workspace);
    assert!(r.agents.is_none());
}

#[test]
fn delegating_without_a_setup_is_refused() {
    assert!(roster_for(&FacePolicy::CLI, inputs(&[], None)).is_err());
}

#[cfg(feature = "mcp")]
#[test]
fn mcp_specs_reach_only_faces_that_may_use_clients() {
    let specs = vec!["fs=npx x".to_string()];
    let d = tole_cli::delegate::Setup::default();
    let mk = |p: &FacePolicy| {
        let mut i = inputs(&[], Some(&d));
        i.mcp_specs = &specs;
        roster_for(p, i).map(|r| r.mcp_servers.len())
    };
    assert_eq!(mk(&FacePolicy::CLI).unwrap(), 1);
    // A server session takes what its host passes (the owner's list, #946).
    assert_eq!(mk(&FacePolicy::SERVER_SESSION).unwrap(), 1);
    for p in [FacePolicy::MCP_SERVER, FacePolicy::CRON] {
        assert_eq!(mk(&p).unwrap(), 0, "{}", p.name);
    }
}
