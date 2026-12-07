//! The display name of a working folder. A folder name comes from a real
//! directory, so it may carry bidirectional overrides or control characters:
//! the model cleans it once, when the folder is added, and every view (the
//! header, the sidebar groups, the home chips, the page heading) shows that
//! text. The path is not touched.

use crate::plain::printable;

/// The longest folder name shown, in characters (an ellipsis marks a cut). The
/// same cap as a skill's name.
pub const MAX_FOLDER_NAME_CHARS: usize = 80;

/// The name to show for a folder: `name` cleaned by [`printable`]. A name that
/// cleans to nothing shows the last part of the path (cleaned the same way),
/// and the whole path when it has no last part: the model has no word for an
/// untitled folder, so it shows what the folder is.
pub(crate) fn folder_name(name: &str, path: &str) -> String {
    let clean = printable(name, MAX_FOLDER_NAME_CHARS);
    if !clean.is_empty() {
        return clean;
    }
    let last = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("");
    let last = printable(last, MAX_FOLDER_NAME_CHARS);
    if !last.is_empty() {
        return last;
    }
    printable(path, MAX_FOLDER_NAME_CHARS)
}
