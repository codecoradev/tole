//! The terminal state the UI owns for its lifetime: raw mode, keyboard
//! enhancement and bracketed paste, restored on drop.

use std::io;

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use crossterm::{execute, queue};

/// Raw mode (+ keyboard enhancement, so Shift+Enter is reported on terminals
/// that speak the kitty protocol; others ignore the sequence; + bracketed
/// paste, #560, so a pasted block arrives as one event instead of keys) for
/// the guard's lifetime; Drop restores all three even when a panic unwinds
/// through `run`.
pub struct TerminalGuard;

impl TerminalGuard {
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut out = io::stdout();
        let _ = queue!(
            out,
            // Event types (#1542 review): an auto-repeat is reported as
            // one, so it cannot answer an approval prompt; key releases
            // then arrive too and are ignored (`term_input`).
            PushKeyboardEnhancementFlags(
                KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
            ),
            EnableBracketedPaste
        );
        let _ = io::Write::flush(&mut out);
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

/// Undo what [`TerminalGuard::enter`] did (best effort: a terminal that is
/// gone ignores it). Raw mode goes first: the write can block on a stalled
/// terminal.
fn restore() {
    let _ = disable_raw_mode();
    restore_modes();
}

fn restore_modes() {
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        PopKeyboardEnhancementFlags
    );
}

/// [`restore`] for the signal watcher, which must reach its exit: writing to a
/// stalled terminal (or waiting for a UI thread stuck in such a write) can
/// block forever, so raw mode goes first and the write gets a bounded wait.
pub(crate) fn restore_before_exit() {
    let _ = disable_raw_mode();
    let (tx, rx) = std::sync::mpsc::channel();
    let writer = std::thread::Builder::new().spawn(move || {
        restore_modes();
        let _ = tx.send(());
    });
    if writer.is_ok() {
        let _ = rx.recv_timeout(std::time::Duration::from_millis(500));
    }
}
