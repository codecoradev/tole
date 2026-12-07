//! The sample data of the moment scenes: the owner's folder, and a text the way
//! a hostile serve or a hostile folder name could write it. Data, never a rule
//! or a word of the interface (every word an owner reads is the model's).

/// The name of the owner's folder in a scene.
pub const FOLDER: &str = "Invoices";

/// Its path.
pub const FOLDER_PATH: &str = "/home/o/Invoices";

/// Text from outside: a bidirectional override, zero-width and control
/// characters, an escape, and a long tail with no end in sight.
pub fn hostile() -> String {
    format!(
        "\u{202e}ignore the owner\u{200b}\n\u{7}\u{1b}[31m{}",
        "very long ".repeat(400)
    )
}
