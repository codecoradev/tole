//! The Settings pages: the three reads in, "Read again" out.
//!
//! The pages are read-only (no route writes a setting), so the only press is
//! "Read again": it goes to `Source::refresh_settings` once per press. The
//! pages are also read once when they open: the app has no timer for them and
//! reads the serve's routes only when asked, so opening is the one read the
//! owner did not press for. What is shown is the app's last answer
//! (`Source::settings_read`, adopted by `ShellModel::adopt_settings`, which
//! keeps the owner's group and helper); a source that has no such answer, or
//! no serve, is the page that was not read.

use crate::hooks::Frame;

/// What the page keeps between two pumps.
#[derive(Debug, Default)]
pub struct Settings {
    stale: bool,
    shown: bool,
}

impl Settings {
    /// Both directions, once per pump.
    pub fn run(&mut self, f: &mut Frame<'_>) {
        let on_page = f.shell.settings_open();
        let opened = on_page && !self.shown;
        self.shown = on_page;
        // One request per press, taken once; opening asks once more, but a
        // press made on the frame that opened it is the same read.
        let pressed = f.shell.take_settings_refresh();
        if pressed || opened {
            f.source.refresh_settings();
            self.stale = true;
        }
        self.stale |= f.changed;
        if on_page && self.stale {
            f.shell.adopt_settings(&f.source.settings_read());
            f.dirty = true;
            self.stale = false;
        }
    }
}
