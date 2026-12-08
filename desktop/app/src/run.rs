//! The Rune window on a live serve: starting the app, the loop's hooks, quitting.
//!
//! [`run`] opens the window and blocks until it closes. The pieces:
//!
//! - **start**: the app is started when the window's state is made (`init`), which
//!   is after the display is up, so a machine with no display never starts a
//!   serve. [`App::start`] returns at once (the serve is started off this
//!   thread); a folder that cannot be a workspace, or threads that cannot start,
//!   is a window that says so ([`LiveHost::unstarted`]).
//! - **wake**: Rune gives `setup` a waker; it goes to the app's signal, so the
//!   loop sleeps until the app has something new (no timer polls the app), and
//!   `poll` runs [`LiveHost::pump`] each time. The only timer is the clock's,
//!   once a minute.
//! - **quit**: `on_quit` runs when the app starts to quit, `run` again once the
//!   loop has ended (whichever comes first ends the app, the other finds it
//!   gone), and the report goes to stderr in one line.
//!
//! Nothing here can be exercised without a display; the pump it calls is tested
//! without one (`tests/`).

use std::rc::Rc;

use rune::{AppSpec, Tx, Waker};
use tole_desktop::app::{App, Boot};
use tole_desktop_model::strings;
use tole_desktop_model::tokens::size;

use crate::hooks::{NoPages, PageHooks};
use crate::host::{view, LiveHost};
use crate::live::Slot;
use crate::pages::Pages;
use crate::prefs_store;

/// Start the app for `boot` and make the window's state for it. An app that
/// cannot start gives a host that says why (see [`LiveHost::unstarted`]).
pub fn start(boot: &Boot, slot: &Rc<Slot>, pages: Box<dyn PageHooks>) -> LiveHost {
    let state = boot.shell();
    // The stored preferences are restored inside `with_prefs` (they ride on
    // the shell model's own prefs, clamped by `ViewPrefs::restored`, and the
    // stored section selects the page the window opens with). The stored
    // snapshot goes to the host so the pump saves exactly when the model's
    // preferences drift from the file.
    match App::start(boot) {
        Ok(app) => {
            slot.install(Box::new(app));
            LiveHost::with_prefs(state, Rc::clone(slot), Box::new(prefs_store::save))
                .with_pages(pages)
        }
        Err(err) => LiveHost::unstarted(state, Rc::clone(slot), err.to_string()).with_pages(pages),
    }
}

/// `setup`: the loop's waker goes to the app, and the loop wakes once.
pub fn setup(host: &mut LiveHost, waker: Waker) {
    host.attach_waker(waker);
}

/// `poll`: one pump, then the clock's wake-up. True when the model changed.
pub fn poll(host: &mut LiveHost, _clock: f64, tx: &mut Tx) -> bool {
    let pump = host.pump();
    tx.wake_after(pump.look_in);
    pump.dirty
}

/// `on_quit`: the app ends in order, before the window goes.
pub fn on_quit(host: &mut LiveHost, _: &mut Tx) {
    report(host.quit_app());
}

/// The one line the end of the app leaves on stderr.
fn report(quit: Option<String>) {
    if let Some(quit) = quit {
        eprintln!("tole-desktop-rune: closed: {quit}");
    }
}

/// The window's state when Rune asks for one without the app (never used: the
/// state comes from [`start`]; Rune's spec only needs a value of the type).
fn placeholder() -> LiveHost {
    LiveHost::unstarted(
        tole_desktop_model::ShellState::new(),
        Slot::new(),
        strings::WINDOW_FAILED.to_owned(),
    )
}

/// Open the window on the live app for `boot` and block until it closes, then
/// end the app. `Err` is why the window could not open (no display, for
/// example): the app, if it was started, is ended first.
pub fn run(boot: Boot, pages: impl FnOnce() -> Box<dyn PageHooks> + 'static) -> Result<(), String> {
    let slot = Slot::new();
    let window_slot = Rc::clone(&slot);
    let spec = AppSpec::<LiveHost> {
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new(
            strings::WINDOW_TITLE,
            (size::WINDOW_WIDTH, size::WINDOW_HEIGHT),
            placeholder,
            view,
        )
    };
    let shown = rune::App::new(spec)
        // Rune reads no flag of this process: the command line is the app's.
        .args(Vec::<String>::new())
        .init(move || start(&boot, &window_slot, pages()))
        .on_quit(on_quit)
        .try_run();
    // The loop has ended. The app is ended here when `on_quit` did not (the
    // window never opened, or the platform skipped the hook).
    report(slot.quit());
    shown
}

/// [`run`] with the pages connected ([`Pages`]): the shell, its sidebar,
/// the home page and the pages of the app. This is the window the binary opens.
pub fn run_shell(boot: Boot) -> Result<(), String> {
    run(boot, || Box::new(Pages::new()))
}

/// [`run`] with no page connected: the shell, its sidebar and the home page.
pub fn run_bare(boot: Boot) -> Result<(), String> {
    run(boot, || Box::new(NoPages))
}
