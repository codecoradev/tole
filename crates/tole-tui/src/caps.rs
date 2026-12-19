//! Terminal capability probe (#1524): what the hint row may promise.
//!
//! The kitty keyboard protocol is probed once, synchronously, before the
//! terminal loop starts: the query pair of kitty's spec (`CSI ? u`, then
//! primary device attributes) through crossterm's reader, where a terminal
//! that answers the attributes but not the protocol counts as not speaking
//! it. Every real terminal answers the attributes (VT100-era DA1), so the
//! probe returns in milliseconds everywhere that matters; a tty that
//! answers nothing costs its 2s timeout once, before any UI is shown. The
//! answer decides the idle row's newline hint; a terminal without the
//! protocol gets one note at start naming what degrades. Bracketed paste is
//! enabled unconditionally and NOT probed: the DECRQM reply
//! (`CSI ? 2004 ; n $ y`) is a sequence crossterm's CSI parser never
//! completes, so it would stay buffered forever and wedge all later input
//! on exactly the terminals that support the mode.

use crossterm::terminal::supports_keyboard_enhancement;

use crate::App;

/// What the terminal answered to the capability probe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    /// The terminal answered the kitty keyboard-protocol query: it reports
    /// `Shift+Enter` as a key of its own, so the hint may name it.
    pub kitty_keyboard: bool,
}

/// The newline hint of the idle row (#1524): `Shift+Enter` where the
/// terminal told us it speaks the kitty protocol, `Ctrl+J` everywhere else.
pub fn newline_hint(caps: Caps) -> &'static str {
    if caps.kitty_keyboard {
        "Shift+Enter newline"
    } else {
        "Ctrl+J newline"
    }
}

/// The one startup note in a degraded terminal (#1524): what the hints
/// elsewhere promise that this terminal cannot do, and what works instead.
/// `None` = fully capable, no note.
pub fn degraded_note(caps: Caps) -> Option<&'static str> {
    (!caps.kitty_keyboard).then_some(
        "this terminal does not speak the kitty keyboard protocol: \
         Shift+Enter submits like Enter, Ctrl+J makes a newline",
    )
}

/// The probe itself (terminal I/O, untested): one query pair at start.
pub(crate) fn probe() -> Caps {
    let kitty_keyboard = supports_keyboard_enhancement().unwrap_or(false);
    Caps { kitty_keyboard }
}

impl App {
    /// The probed capabilities the hints render from (#1524).
    pub(crate) fn with_caps(mut self, caps: Caps) -> Self {
        self.caps = caps;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newline_hint_follows_the_kitty_answer() {
        assert_eq!(
            newline_hint(Caps {
                kitty_keyboard: true
            }),
            "Shift+Enter newline"
        );
        assert_eq!(newline_hint(Caps::default()), "Ctrl+J newline");
    }

    #[test]
    fn the_degraded_note_names_what_is_missing_and_what_works() {
        assert_eq!(
            degraded_note(Caps {
                kitty_keyboard: true
            }),
            None
        );
        let note = degraded_note(Caps::default()).unwrap();
        assert!(note.contains("Shift+Enter submits like Enter"), "{note}");
        assert!(note.contains("Ctrl+J makes a newline"), "{note}");
    }

    #[test]
    fn with_caps_sets_what_the_hints_render_from() {
        let app = App::default().with_caps(Caps {
            kitty_keyboard: true,
        });
        assert_eq!(newline_hint(app.caps), "Shift+Enter newline");
        let app = App::default();
        assert_eq!(newline_hint(app.caps), "Ctrl+J newline");
    }
}
