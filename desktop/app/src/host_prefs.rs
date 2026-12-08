//! The sidebar preferences persistence wired into the live host (#1387):
//! the stored snapshot, the saver, and the debounced save-on-change.

use std::rc::Rc;

use super::host::system_now_ms;
use super::host::LiveHost;
use super::host::{PrefsSaver, DEBOUNCE_MS};
use crate::hooks::NoPages;
use crate::live::Slot;
use tole_desktop_model::ShellState;
use tole_rune_ui::ShellModel;

impl LiveHost {
    /// Sets the debounce window for the preferences save (DEBOUNCE_MS by
    /// default; a test can set 0 to save immediately).
    pub fn with_debounce(mut self, ms: u64) -> Self {
        self.debounce_ms = ms;
        self
    }

    /// Points the host at the stored preferences (read and applied onto
    /// `state` here) and at the saver. Called once before the first pump.
    pub fn with_prefs(state: ShellState, slot: Rc<Slot>, saver: PrefsSaver) -> Self {
        let restored =
            crate::prefs_store::load(tole_desktop_model::tokens::size::WINDOW_WIDTH as u32);
        Self::with_prefs_from(state, slot, saver, restored)
    }

    /// [`with_prefs`](Self::with_prefs) over preferences already read: the
    /// host does not look for a file, so a test names what was "stored".
    pub fn with_prefs_from(
        state: ShellState,
        slot: Rc<Slot>,
        saver: PrefsSaver,
        restored: tole_desktop_model::ViewPrefs,
    ) -> Self {
        // The restored values ride on the shell model's own prefs (clamped by
        // `ViewPrefs::restored`); the stored section selects the page the
        // window opens with, and the folder list is synced after so unknown
        // ids drop. The stored snapshot equals what was restored — the pump
        // then saves exactly when the owner changes something.
        let mut shell = ShellModel::new(state);
        // The same seeding `LiveHost::new` does, plus the restored prefs: the
        // app is there to press the notice's buttons on (actionable), and the
        // first-setup moment reports nothing known until the first pump.
        shell.actionable = slot.is_live();
        shell.moments = Some(tole_desktop_model::Reads::none());
        shell.prefs = restored.clone();
        shell.state.section = restored.last_section();
        // The folder list is synced after the restore so unknown ids drop; the
        // stored snapshot is built from the SYNCED prefs — otherwise the first
        // pump would see a difference and save the dropped ids back (erasing
        // the stored collapsed groups).
        shell.prefs.sync_folders(&shell.state.folders);
        let synced = shell.prefs.clone();
        Self {
            shell,
            slot,
            stored_prefs: Some(crate::prefs_store::StoredPrefs::of(
                &synced,
                tole_desktop_model::tokens::size::WINDOW_WIDTH as u32,
            )),
            save_prefs: Some(saver),
            pages: Box::new(NoPages),
            clock: Box::new(system_now_ms),
            open_problem: None,
            starting: None,
            refreshed: false,
            minute: None,
            last_change_ms: None,
            debounce_ms: DEBOUNCE_MS,
        }
    }

    /// Saves the sidebar preferences when the model's differ from the stored
    /// ones (#1387): compared on the values the file holds, saved through the
    /// injected saver, and the stored snapshot is replaced by what was saved.
    /// A failed save is retried on the next change; nothing is shown to the
    /// owner.
    pub(super) fn save_prefs_when_changed(&mut self) {
        let Some(saver) = self.save_prefs.as_ref() else {
            return;
        };
        let window_width = tole_desktop_model::tokens::size::WINDOW_WIDTH as u32;
        let now = crate::prefs_store::StoredPrefs::of(&self.shell.prefs, window_width);
        if self.stored_prefs.as_ref() == Some(&now) {
            self.last_change_ms = None;
            return;
        }
        // Throttled: a sidebar drag changes the width every frame, and a write
        // with fsync per frame would stutter it. The first drift starts the
        // clock and the save runs once the debounce window has passed, so a
        // long drag saves once per window (the clock is not restarted by each
        // further change). A debounce of 0 saves on the first pump after the
        // drift (a test's setting; the window uses DEBOUNCE_MS).
        let now_ms = (self.clock)();
        if self.debounce_ms == 0 {
            // No debounce: save on the first pump after the drift (a test's
            // setting).
            self.last_change_ms = None;
        } else {
            let drifted = match self.last_change_ms {
                None => {
                    self.last_change_ms = Some(now_ms);
                    false
                }
                Some(t) => {
                    if now_ms.saturating_sub(t) >= self.debounce_ms {
                        self.last_change_ms = None;
                        true
                    } else {
                        false
                    }
                }
            };
            if !drifted {
                return;
            }
        }
        // The attempted values become the stored snapshot whether the save
        // succeeded or not: a failing saver would otherwise be retried (and
        // its words printed) on every pump. The next real change retries it.
        self.stored_prefs = Some(now);
        if let Err(why) = saver(&self.shell.prefs) {
            eprintln!("tole-desktop-rune: the sidebar preferences could not be stored: {why}");
        }
    }
}
