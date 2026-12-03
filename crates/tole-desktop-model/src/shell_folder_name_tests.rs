//! A folder's display name is cleaned once, in the model: every view reads
//! the same safe text (the header, the sidebar group, the home chips). The
//! path is never touched.

use crate::sidebar::{RawTaskRow, TaskGroupKey};
use crate::{Action, Folder, ShellState};

fn add(s: &mut ShellState, name: &str, path: &str) {
    s.apply(Action::AddFolder {
        name: name.to_owned(),
        path: path.to_owned(),
    });
}

fn only(s: &ShellState) -> &Folder {
    assert_eq!(s.folders.len(), 1);
    &s.folders[0]
}

/// The name each view of the model produces for the one folder: the header's
/// breadcrumb, the home chip and the folder the sidebar group names.
fn shown(s: &ShellState) -> (String, String, String) {
    let raws: [RawTaskRow; 0] = [];
    let groups = s.task_groups(&raws, &[]);
    let TaskGroupKey::Folder(key) = groups[0].key else {
        panic!("a folder group");
    };
    let title = s.folders.iter().find(|f| f.id == key).unwrap().name.clone();
    (
        s.breadcrumb().last().cloned().unwrap(),
        s.home().folders[0].name.clone(),
        title,
    )
}

#[test]
fn bidi_overrides_and_control_characters_never_reach_a_view() {
    let mut s = ShellState::new();
    add(&mut s, "in\u{202E}voices\u{1b}[31m\nX\u{200B}", "/w/inv");
    let want = "invoices [31m X";
    let (crumb, chip, group) = shown(&s);
    assert_eq!(crumb, want);
    assert_eq!(chip, want);
    assert_eq!(group, want);
    assert_eq!(only(&s).name, want);
}

#[test]
fn the_path_is_stored_as_given() {
    let mut s = ShellState::new();
    add(&mut s, "a\u{202E}b", "/w/a\u{202E}b\n");
    assert_eq!(only(&s).path, "/w/a\u{202E}b\n");
    assert_eq!(s.home().folders[0].path, "/w/a\u{202E}b\n");
}

#[test]
fn an_overlong_name_is_cut_with_a_mark() {
    let mut s = ShellState::new();
    add(&mut s, &"n".repeat(500), "/w/long");
    let name = &only(&s).name;
    assert_eq!(name.chars().count(), crate::MAX_FOLDER_NAME_CHARS);
    assert!(name.ends_with('\u{2026}'));
    assert_eq!(&s.breadcrumb()[1], name);
}

#[test]
fn a_name_that_cleans_to_nothing_shows_the_last_part_of_the_path() {
    let mut s = ShellState::new();
    add(&mut s, "\u{202E}\u{200B}\n\t ", "/home/me/Invoices/");
    assert_eq!(only(&s).name, "Invoices");
    assert_eq!(s.breadcrumb(), ["Tole", "Invoices"]);
    assert_eq!(s.home().folders[0].name, "Invoices");
}

#[test]
fn a_windows_path_gives_its_last_part_too() {
    let mut s = ShellState::new();
    add(&mut s, "", r"C:\Users\me\Reports\");
    assert_eq!(only(&s).name, "Reports");
}

#[test]
fn the_fallback_is_cleaned_like_the_name() {
    let mut s = ShellState::new();
    add(&mut s, "\u{200B}", "/w/x\u{202E}y\u{1b}z");
    assert_eq!(only(&s).name, "xy z");
    assert_eq!(only(&s).path, "/w/x\u{202E}y\u{1b}z");
}

#[test]
fn a_path_with_no_last_part_shows_the_path_itself() {
    let mut s = ShellState::new();
    add(&mut s, "", "/");
    assert_eq!(only(&s).name, "/");
}

#[test]
fn a_clean_name_is_kept_and_a_known_path_keeps_its_first_name() {
    let mut s = ShellState::new();
    add(&mut s, "Mine", "/mine");
    add(&mut s, "Other\u{202E}", "/mine");
    assert_eq!(only(&s).name, "Mine");
    assert_eq!(s.folders.len(), 1);
}
