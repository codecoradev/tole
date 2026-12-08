//! The sidebar preferences persistence (#1387): the host saves the model's
//! preferences through the injected saver exactly when they drift from the
//! stored ones, and the restore path applies the stored section before the
//! first pump.

mod common;

use common::{boot_shell, installed};
use std::path::PathBuf;
use tole_desktop_model::tokens::size;
use tole_desktop_model::PrefsAction;
use tole_desktop_model::Section;
use tole_rune_app::host::LiveHost;

use tole_rune_ui::Host as _;

/// A temp config dir as HOME, so the test never touches the real file.
fn temp_home() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tole-1447-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn a_prefs_change_is_saved_once_and_equal_values_are_not_saved_again() {
    let home = temp_home();
    std::env::set_var("HOME", &home);
    let (handle, slot) = installed();
    let saved_handle = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let saved_ref = std::rc::Rc::clone(&saved_handle);
    let mut host = LiveHost::with_prefs(
        boot_shell(),
        std::rc::Rc::clone(&slot),
        Box::new(move |prefs: &tole_desktop_model::ViewPrefs| {
            saved_ref.borrow_mut().push(prefs.sidebar_width());
            Ok(())
        }),
    )
    .with_debounce(0);
    host.pump();
    let saves_before = saved_handle.borrow().len();
    // A real change: fold a group through the model's reducer.
    let folder = host.shell().state.folders[0].id;
    host.shell_mut()
        .prefs
        .apply(PrefsAction::ToggleGroup(folder));
    host.pump();
    assert_eq!(
        saved_handle.borrow().len(),
        saves_before + 1,
        "the change is saved"
    );
    // The same values again: no save (the stored snapshot now matches).
    host.pump();
    assert_eq!(
        saved_handle.borrow().len(),
        saves_before + 1,
        "no change, no save"
    );
    let _ = handle;
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn the_restored_section_selects_the_page_the_window_opens_with() {
    let home = temp_home();
    std::env::set_var("HOME", &home);
    // The stored prefs name the Approvals section (index 2 of ALL).
    let restored = view_prefs_restored(320, &[], 2);
    assert_eq!(restored.last_section(), Section::Approvals);
    std::fs::remove_dir_all(&home).ok();
}

// A tiny alias so the test reads without the full path each time.
fn view_prefs_restored(
    width: u32,
    collapsed: &[u32],
    index: usize,
) -> tole_desktop_model::ViewPrefs {
    tole_desktop_model::ViewPrefs::restored(width, collapsed, index, size::WINDOW_WIDTH as u32)
}
