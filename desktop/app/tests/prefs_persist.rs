//! The sidebar preferences persistence (#1387): the host saves the model's
//! preferences through the injected saver exactly when they drift from the
//! stored ones, and the restore path applies the stored section before the
//! first pump.

mod common;

use common::{boot_shell, installed};
use tole_desktop_model::tokens::size;
use tole_desktop_model::PrefsAction;
use tole_desktop_model::Section;
use tole_rune_app::host::LiveHost;

use tole_rune_ui::Host as _;

#[test]
fn a_prefs_change_is_saved_once_and_equal_values_are_not_saved_again() {
    let (handle, slot) = installed();
    let saved_handle = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let saved_ref = std::rc::Rc::clone(&saved_handle);
    // The stored preferences are named, not read from a file: the host looks
    // at no environment variable and no directory in this test.
    let mut host = LiveHost::with_prefs_from(
        boot_shell(),
        std::rc::Rc::clone(&slot),
        Box::new(move |prefs: &tole_desktop_model::ViewPrefs| {
            saved_ref.borrow_mut().push(prefs.sidebar_width());
            Ok(())
        }),
        tole_desktop_model::ViewPrefs::default(),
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
}

/// A change made after the last pump, inside the debounce window, is saved when
/// the window closes, and only once.
#[test]
fn a_change_inside_the_debounce_window_is_saved_on_quit() {
    let (handle, slot) = installed();
    let saves = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let counter = std::rc::Rc::clone(&saves);
    let mut host = LiveHost::with_prefs_from(
        boot_shell(),
        std::rc::Rc::clone(&slot),
        Box::new(move |_: &tole_desktop_model::ViewPrefs| {
            counter.set(counter.get() + 1);
            Ok(())
        }),
        tole_desktop_model::ViewPrefs::default(),
    )
    .with_debounce(60_000);
    host.pump();
    let folder = host.shell().state.folders[0].id;
    host.shell_mut()
        .prefs
        .apply(PrefsAction::ToggleGroup(folder));
    // The change is made after the pump and the window has not passed.
    host.flush_pending_prefs();
    assert_eq!(saves.get(), 1, "the quit saves the pending change");
    host.flush_pending_prefs();
    assert_eq!(saves.get(), 1, "nothing is pending the second time");
    let _ = handle;
}

#[test]
fn the_restored_section_selects_the_page_the_window_opens_with() {
    // The stored prefs name the Approvals section (index 2 of ALL).
    let restored = view_prefs_restored(320, &[], 2);
    assert_eq!(restored.last_section(), Section::Approvals);
}

// A tiny alias so the test reads without the full path each time.
fn view_prefs_restored(
    width: u32,
    collapsed: &[u32],
    index: usize,
) -> tole_desktop_model::ViewPrefs {
    tole_desktop_model::ViewPrefs::restored(width, collapsed, index, size::WINDOW_WIDTH as u32)
}
