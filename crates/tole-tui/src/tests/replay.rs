use super::*;

#[test]
fn a_switched_session_replays_its_tail() {
    let (out, stale, _) = host_says(
        HostCmd::Switch("s-2".into()),
        Ok(HostReply::Session {
            id: "s-2".into(),
            replay: vec![
                ReplayLine::User("hello".into()),
                ReplayLine::Tool {
                    ok: true,
                    summary: "▸ write_file out.txt".into(),
                },
                ReplayLine::Text("STREAM-ANSWER".into()),
            ],
        }),
    );
    assert!(stale);
    assert!(out.iter().any(|t| t == "(resumed s-2)"), "{out:?}");
    assert!(
        out.iter()
            .any(|t| t == "(replay: the last 3 line(s) of the session log)"),
        "{out:?}"
    );
    assert!(out.iter().any(|t| t == "> hello"), "{out:?}");
    assert!(out.iter().any(|t| t == "▸ write_file out.txt"), "{out:?}");
    assert!(out.iter().any(|t| t == "STREAM-ANSWER"), "{out:?}");
}

/// A fresh `/new` session has nothing to replay: the note, and no replay.
#[test]
fn a_new_session_replays_nothing() {
    let (out, _, _) = host_says(
        HostCmd::New,
        Ok(HostReply::Session {
            id: "s-3".into(),
            replay: Vec::new(),
        }),
    );
    assert!(out.iter().any(|t| t == "(new session s-3)"), "{out:?}");
    assert!(out.iter().all(|t| !t.contains("replay")), "{out:?}");
}

/// A failed tool call in the replayed tail carries the ✗.
#[test]
fn a_failed_tool_in_the_replay_is_marked() {
    let (out, _, _) = host_says(
        HostCmd::Fork(None),
        Ok(HostReply::Session {
            id: "s-4".into(),
            replay: vec![ReplayLine::Tool {
                ok: false,
                summary: "▸ run_command false".into(),
            }],
        }),
    );
    assert!(out.iter().any(|t| t == "(forked → s-4)"), "{out:?}");
    assert!(out.iter().any(|t| t == "✗ run_command false"), "{out:?}");
}
