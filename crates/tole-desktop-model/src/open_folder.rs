//! "Open the folder": the one thing the desktop asks of the computer itself.
//!
//! The serve has no route that names or lists files, on purpose, so the
//! window does not ask it. Opening a folder is the desktop process showing a
//! directory in the computer's own file manager. This module is the model's
//! side of it: which folder a task has ([`task_folder`]), what the window may
//! ask the host to open ([`FolderTarget`], never more than a folder the owner
//! added), and what the host answers ([`OpenOutcome`]). Nothing here opens
//! anything or touches the disk: the host does that behind a small trait, and
//! checks the disk itself.
//!
//! The path is never taken from a task. It is the path of a folder in the
//! shell's own list ([`ShellState::folders`](crate::ShellState)), which the
//! owner added; a sample folder of the preview is not a folder and has no
//! target. A task whose folder is not known (a quick chat, a list not read yet)
//! has none, and the window then offers no button, never a guess.

use crate::plain::is_hidden_char;
use crate::{FolderId, ShellState, TaskGroup};

/// The longest folder path a request carries, in bytes (PATH_MAX of the
/// systems the desktop runs on).
pub const MAX_FOLDER_PATH_BYTES: usize = 4096;

/// A folder the window may ask the host to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTarget {
    id: FolderId,
    name: String,
    path: String,
}

impl FolderTarget {
    /// The target for `path`, or `None` when it is not one the host may be
    /// handed: it must be an absolute path (so it can never read as an option
    /// of the program that opens it), within [`MAX_FOLDER_PATH_BYTES`], with no
    /// control or hidden character in it.
    pub fn new(id: FolderId, name: &str, path: &str) -> Option<FolderTarget> {
        if path.is_empty() || path.len() > MAX_FOLDER_PATH_BYTES || !is_absolute(path) {
            return None;
        }
        if path.chars().any(is_hidden_char) {
            return None;
        }
        Some(FolderTarget {
            id,
            name: name.to_owned(),
            path: path.to_owned(),
        })
    }

    /// The folder in the shell's list this is.
    pub fn id(&self) -> FolderId {
        self.id
    }

    /// The folder's display name (already cleaned when the folder was added).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The path, as the owner added it.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// A POSIX absolute path, a Windows drive path or a UNC path.
fn is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || path.starts_with("\\\\")
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'\\' | b'/'))
}

/// What the host says of an open it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    /// The file manager was asked to show the folder.
    Opened,
    /// There is no such folder now.
    NotFound,
    /// The host would not open it (it is not an ordinary folder).
    Refused,
    /// The program that opens folders could not be run.
    Failed,
}

/// The folder of task `id`: the folder of the row the list has for it, when
/// that folder is one the owner added. `None` when the list is not known, the
/// task is in no group, it is a quick chat, the folder is a sample, or its
/// path is not one a host may open.
pub fn task_folder(
    state: &ShellState,
    groups: Option<&[TaskGroup]>,
    id: &str,
) -> Option<FolderTarget> {
    let folder_id = groups?
        .iter()
        .flat_map(|g| &g.rows)
        .find(|row| row.id == id)?
        .folder?;
    let folder = state
        .folders
        .iter()
        .find(|f| f.id == folder_id && !f.sample)?;
    FolderTarget::new(folder.id, &folder.name, &folder.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, RawTaskRow, ShellState};

    fn real(path: &str) -> ShellState {
        let mut state = ShellState::placeholder();
        state.apply(Action::AddFolder {
            name: "Invoices".to_owned(),
            path: path.to_owned(),
        });
        state
    }

    fn raw(id: &str, folder: &str) -> RawTaskRow {
        RawTaskRow {
            id: id.into(),
            folder: folder.into(),
            ..RawTaskRow::default()
        }
    }

    #[test]
    fn an_absolute_path_is_a_target_and_anything_else_is_not() {
        let id = FolderId(1);
        for ok in [
            "/home/o/Invoices",
            "C:\\Users\\o",
            "D:/Work",
            "\\\\pc\\share",
        ] {
            assert!(FolderTarget::new(id, "n", ok).is_some(), "{ok}");
        }
        for bad in [
            "",
            "relative/dir",
            "-rf",
            "--help",
            "./x",
            "~/x",
            "/a\nb",
            "/a\u{202e}b",
            "/a\u{0}b",
            "C:",
        ] {
            assert!(FolderTarget::new(id, "n", bad).is_none(), "{bad:?}");
        }
        let long = format!("/{}", "a".repeat(MAX_FOLDER_PATH_BYTES));
        assert!(FolderTarget::new(id, "n", &long).is_none());
    }

    #[test]
    fn a_task_has_the_folder_its_row_belongs_to() {
        let state = real("/home/o/Invoices");
        let groups = state.task_groups(
            &[raw("t1", "/home/o/Invoices"), raw("t2", "/elsewhere")],
            &[],
        );
        let found = task_folder(&state, Some(&groups), "t1").expect("a folder");
        assert_eq!(found.path(), "/home/o/Invoices");
        assert_eq!(found.name(), "Invoices");
        assert_eq!(found.id(), state.folders[0].id);
    }

    #[test]
    fn a_quick_chat_an_unknown_task_or_an_unread_list_has_no_folder() {
        let state = real("/home/o/Invoices");
        let groups = state.task_groups(&[raw("t2", "/elsewhere")], &[]);
        assert_eq!(task_folder(&state, Some(&groups), "t2"), None);
        assert_eq!(task_folder(&state, Some(&groups), "t9"), None);
        assert_eq!(task_folder(&state, None, "t2"), None);
    }

    #[test]
    fn a_sample_folder_of_the_preview_is_not_a_folder() {
        let state = ShellState::placeholder();
        assert!(state.folders.iter().all(|f| f.sample));
        let path = state.folders[0].path.clone();
        let groups = state.task_groups(&[raw("t1", &path)], &[]);
        assert_eq!(task_folder(&state, Some(&groups), "t1"), None);
    }
}
