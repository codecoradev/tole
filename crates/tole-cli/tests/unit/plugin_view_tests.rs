//! Unit tests of `plugin::view`, moved out of the module unchanged (size guard).

use super::trust;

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
