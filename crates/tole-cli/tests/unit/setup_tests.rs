//! Unit tests of `setup`, moved out of the module unchanged (size guard).

use super::*;

const OK: Status = Status::Supported((0, 20, 0));

#[test]
fn a_supported_binary_is_never_touched() {
    for (check, yes, tty) in [
        (false, false, true),
        (false, true, false),
        (true, true, true),
    ] {
        assert_eq!(decide(&OK, true, check, yes, tty), Action::Nothing);
        assert_eq!(decide(&OK, false, check, yes, tty), Action::Nothing);
    }
}

#[test]
fn check_only_reports_for_every_non_supported_state() {
    for st in [
        Status::Missing,
        Status::TooOld((0, 18, 0)),
        Status::Unknown("?".into()),
    ] {
        assert_eq!(decide(&st, true, true, true, true), Action::ReportOnly);
        assert_eq!(decide(&st, false, true, false, false), Action::ReportOnly);
    }
}

#[test]
fn an_install_needs_cargo_and_a_yes_or_a_terminal() {
    let st = Status::Missing;
    assert_eq!(decide(&st, false, false, true, true), Action::NoCargo);
    assert_eq!(decide(&st, true, false, true, false), Action::Install);
    assert_eq!(decide(&st, true, false, false, true), Action::Prompt);
    // Never silent: no terminal and no --yes is a refusal.
    assert_eq!(decide(&st, true, false, false, false), Action::NeedsYes);
}

#[test]
fn the_cora_entry_is_the_floor_and_command_the_doctor_prints() {
    let s = Tool::Cora.sibling();
    assert_eq!(s.bin, "cora");
    assert_eq!(s.install, "cargo install cora-code --locked");
}
