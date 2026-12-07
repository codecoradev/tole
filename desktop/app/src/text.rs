//! What the binary says for `--help` and `--version`. The command line itself
//! is the one of the GPUI binary (`tole_desktop::cli::parse`): no argument opens
//! the window, `--help` and `--version` print, anything else is refused by name.

/// The text of `--help`.
pub const USAGE: &str = "\
usage: tole-desktop-rune [--help | --version]

Opens the Tole window (the Rune build). The folder you run it from is the first
working folder, and Tole is started in the background for it (or an already
running one is used). Closing the window leaves Tole running.";

/// The text of `--version`.
pub fn version() -> String {
    format!("tole-desktop-rune {}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_name_this_binary() {
        assert!(USAGE.starts_with("usage: tole-desktop-rune"));
        assert!(version().starts_with("tole-desktop-rune "));
    }
}
