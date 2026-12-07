//! Sample words for the home page's scenes: data, never a rule or a word of the
//! interface (the sample rows of the sidebar are the same kind of thing).

/// The sentence the board shows in its box.
pub const BOARD_WORDS: &str = "Put my invoices into folders by month. Keep the originals.";

/// Words from the owner that read badly if drawn raw: a bidi override, shell
/// syntax, markup and several line breaks.
pub const HOSTILE_WORDS: &str =
    "\u{202e}evil `$(rm -rf /)` <b>x</b>\nsecond line\n\n\n\nfifth line";
