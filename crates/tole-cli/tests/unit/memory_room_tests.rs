/// #584: a profile moves the memory loop to its own room, but a child's
/// mailbox room (the result channel back to its parent) always wins.
#[test]
fn child_mailbox_beats_profile_room_beats_repo_default() {
    let r = super::memory_room;
    assert_eq!(r("repo-tole", None, None), "repo-tole");
    assert_eq!(r("repo-tole", Some("profile-coder"), None), "profile-coder");
    assert_eq!(r("repo-tole", Some("  "), None), "repo-tole");
    assert_eq!(
        r("repo-tole", Some("profile-coder"), Some("agent-a-1")),
        "agent-a-1"
    );
    assert_eq!(r("repo-tole", None, Some("-bad room")), "_-bad_room");
}
