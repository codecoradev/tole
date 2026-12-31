//! Unit tests of `plugin::view`, moved out of the module unchanged (size guard).

use super::{sentence, trust};

/// Every sentence the list can give a server, and what a client reads.
#[test]
fn each_state_the_list_can_give_has_its_word() {
    for (state, want) in [
        ("approved", "trusted"),
        ("locked (not probed: this view starts no server)", "trusted"),
        ("changed", "changed"),
        ("changed (another command or URL)", "changed"),
        ("changed (another program file)", "changed"),
        ("changed (plugin manifest)", "changed"),
        ("changed (sandbox profile)", "changed"),
        ("unapproved", "not_trusted"),
        ("revoked", "removed"),
        ("approved (not configured)", "removed"),
    ] {
        assert_eq!(trust(state, false), want, "{state}");
    }
    // A revoked flag wins over the sentence.
    assert_eq!(trust("approved", true), "removed");
}

/// #1599: `tole serve --profile` said `removed` for an approved server that the
/// profile leaves out. A revoked one stays revoked.
#[test]
fn a_server_the_profile_leaves_out_is_not_removed() {
    let off = ["uteke".to_string()];
    let word = |name: &str, state: &str| trust(&sentence(name, state, &off), false);
    assert_eq!(word("uteke", "approved (not configured)"), "left_out");
    assert_eq!(word("cora", "approved (not configured)"), "removed");
    assert_eq!(word("uteke", "revoked (not configured)"), "removed");
    // Nothing to keep: the owner never approved it.
    assert_eq!(word("uteke", "unapproved (not configured)"), "removed");
}

/// The unsafe direction is closed: a sentence nobody taught this function,
/// an empty one (a row with no state) and a lookalike are never `trusted`.
#[test]
fn a_state_nobody_knows_is_never_trusted() {
    for state in [
        "",
        "refused: a future reason",
        "unreadable: bad lock",
        "unreachable: it did not start",
        "approved-ish",
        "locked",
        "TRUSTED",
    ] {
        assert_eq!(trust(state, false), "not_trusted", "{state:?}");
    }
}
