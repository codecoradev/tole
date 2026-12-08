//! "Open the folder": the one thing the window asks of the computer that is not
//! a call to the serve.
//!
//! The window records a request ([`FolderRequest`](tole_rune_ui::FolderRequest):
//! the task and the folder the model chose) and the host, on its next pump,
//! hands it to a [`FolderOpener`]. The real one ([`SystemOpener`]) shows the
//! folder in the computer's file manager; a test puts a fake in its place, so no
//! test opens a window on a developer's machine.
//!
//! What the real one does, and does not:
//!
//! - it looks at the path first (it must be a folder that exists), then starts
//!   `open` (macOS) or `xdg-open` (anywhere else) with the path as **one
//!   argument**, with no shell, no standard streams and no input, and a thread
//!   that only waits for the program so it does not stay a zombie;
//! - it never waits for the file manager (the pump never blocks), so what it
//!   answers is whether the program started, not whether a window came up;
//! - it opens what [`FolderTarget`] says and nothing else: that value is an
//!   absolute path of a folder the owner added, made printable and bounded by
//!   the model, so no argument here starts with `-`.

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

use tole_desktop_model::{FolderTarget, OpenOutcome};

/// Shows a folder in the computer's file manager.
pub trait FolderOpener {
    /// Open `target`. Never blocks.
    fn open(&self, target: &FolderTarget) -> OpenOutcome;
}

/// The program that shows a folder on this computer.
pub fn program() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

/// What looking at `path` says before anything is started: `None` for a folder
/// that can be opened.
pub fn check(path: &Path) -> Option<OpenOutcome> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => None,
        // A file, or anything else that is not a folder: not asked of the
        // file manager (it would run the file's program).
        Ok(_) => Some(OpenOutcome::Refused),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(OpenOutcome::NotFound),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Some(OpenOutcome::Refused),
        Err(_) => Some(OpenOutcome::Failed),
    }
}

/// The file manager of this computer, started as a program.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemOpener;

impl FolderOpener for SystemOpener {
    fn open(&self, target: &FolderTarget) -> OpenOutcome {
        let path = Path::new(target.path());
        if let Some(refused) = check(path) {
            return refused;
        }
        let started = Command::new(program())
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match started {
            Ok(mut child) => {
                // Only to collect the exit: the answer does not wait for it.
                let _ = std::thread::Builder::new()
                    .name("open-folder-reaper".into())
                    .spawn(move || {
                        let _ = child.wait();
                    });
                OpenOutcome::Opened
            }
            Err(_) => OpenOutcome::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_that_exists_may_be_opened() {
        assert_eq!(check(&std::env::temp_dir()), None);
        let gone = std::env::temp_dir().join("tole-open-folder-no-such-dir-7f3a");
        assert_eq!(check(&gone), Some(OpenOutcome::NotFound));
        let exe = std::env::current_exe().expect("this test's own file");
        assert_eq!(check(&exe), Some(OpenOutcome::Refused));
    }

    #[test]
    fn the_program_is_one_the_computer_names_never_a_path_from_text() {
        assert!(matches!(program(), "open" | "xdg-open"));
    }

    #[test]
    fn a_folder_that_is_gone_is_answered_without_starting_anything() {
        let gone = std::env::temp_dir().join("tole-open-folder-no-such-dir-9c1e");
        let target = FolderTarget::new(
            tole_desktop_model::FolderId(0),
            "Gone",
            &gone.to_string_lossy(),
        )
        .expect("an absolute path");
        assert_eq!(SystemOpener.open(&target), OpenOutcome::NotFound);
    }
}
