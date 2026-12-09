//! "Open the folder": the one thing the window asks of the computer that is not
//! a call to the serve.
//!
//! The window records a request ([`FolderRequest`](tole_rune_ui::FolderRequest):
//! the task and the folder the model chose) and the host, on its next pump,
//! hands it to a [`FolderOpener`] and, on later pumps, takes what it finished.
//! The real one ([`SystemOpener`]) shows the folder in the computer's file
//! manager; a test puts a fake in its place, so no test opens a window on a
//! developer's machine.
//!
//! The opener never blocks the pump. Looking at the disk can hang (a network
//! mount that does not answer), so the real one does everything on a worker
//! thread of its own, one per request, and the answer comes back through a
//! channel the pump reads without waiting ([`FolderOpener::finished`]).
//!
//! What the worker does, and does not:
//!
//! - it re-checks, on this computer, that the path is absolute
//!   ([`Path::is_absolute`]: the model's rule also accepts Windows drive and
//!   UNC paths, which are relative here and so refused), then that it is a
//!   folder that exists, then starts `open` (macOS) or `xdg-open` (anywhere
//!   else) with the path as **one argument**: no shell, no standard streams,
//!   no input ([`command`]);
//! - it waits for the program, so it does not stay a zombie, but the answer
//!   goes back as soon as the program has *started*: what it says is whether
//!   the program ran, not whether a window came up;
//! - it opens what [`FolderTarget`] says and nothing else: a folder the owner
//!   added, made printable and bounded by the model.

use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use tole_desktop_model::{FolderTarget, OpenOutcome};

/// Shows a folder in the computer's file manager, without blocking.
pub trait FolderOpener {
    /// Start opening `target`; the answer comes through [`Self::finished`]
    /// under the same `ticket`. Never blocks.
    fn start(&self, ticket: u64, target: &FolderTarget);

    /// The opens that have finished since the last call, each once. Never
    /// blocks.
    fn finished(&self) -> Vec<(u64, OpenOutcome)>;
}

/// The program that shows a folder on this computer.
pub fn program() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

/// The command that shows `path`: the program, the path as its one argument,
/// and no input or output. Not run here.
pub fn command(path: &Path) -> Command {
    let mut command = Command::new(program());
    command
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// What looking at `path` says before anything is started: `None` for an
/// absolute path of a folder that can be opened. This touches the disk and
/// may wait on it: never call it from the pump.
pub fn check(path: &Path) -> Option<OpenOutcome> {
    if !path.is_absolute() {
        return Some(OpenOutcome::Refused);
    }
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

/// One open, on the thread that runs it: check, then hand the command to
/// `spawn`, which starts it. A refusal starts nothing.
pub fn run(path: &Path, spawn: &dyn Fn(Command) -> io::Result<()>) -> OpenOutcome {
    if let Some(refused) = check(path) {
        return refused;
    }
    match spawn(command(path)) {
        Ok(()) => OpenOutcome::Opened,
        Err(_) => OpenOutcome::Failed,
    }
}

/// The most worker threads (each with the program it started, waited for)
/// that may be alive at once. A worker lives until its program ends, which can
/// be long after the answer ("opened") went back, so presses made faster than
/// the file manager exits cannot pile up threads and processes: the one past
/// the bound is told as a failure.
pub const MAX_WORKERS: usize = 8;

/// One of the [`MAX_WORKERS`] places, given back when it is dropped (also when
/// the worker panics).
#[derive(Debug)]
struct Place(Arc<AtomicUsize>);

impl Place {
    /// A place, or `None` when all are taken.
    fn take(live: &Arc<AtomicUsize>) -> Option<Place> {
        if live.fetch_add(1, Ordering::SeqCst) >= MAX_WORKERS {
            live.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Place(Arc::clone(live)))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The file manager of this computer, started as a program.
#[derive(Debug)]
pub struct SystemOpener {
    tx: Sender<(u64, OpenOutcome)>,
    rx: Receiver<(u64, OpenOutcome)>,
    live: Arc<AtomicUsize>,
}

impl Default for SystemOpener {
    fn default() -> Self {
        let (tx, rx) = channel();
        SystemOpener {
            tx,
            rx,
            live: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl FolderOpener for SystemOpener {
    fn start(&self, ticket: u64, target: &FolderTarget) {
        let path = std::path::PathBuf::from(target.path());
        let tx = self.tx.clone();
        let Some(place) = Place::take(&self.live) else {
            let _ = tx.send((ticket, OpenOutcome::Failed));
            return;
        };
        let worker = std::thread::Builder::new()
            .name("open-folder".into())
            .spawn({
                let tx = tx.clone();
                move || {
                    let _place = place;
                    let answered = tx.clone();
                    let outcome = run(&path, &|mut command| {
                        let mut child = command.spawn()?;
                        // The program started: say so now, then collect it.
                        let _ = answered.send((ticket, OpenOutcome::Opened));
                        let _ = child.wait();
                        Ok(())
                    });
                    if outcome != OpenOutcome::Opened {
                        let _ = tx.send((ticket, outcome));
                    }
                }
            });
        if worker.is_err() {
            let _ = tx.send((ticket, OpenOutcome::Failed));
        }
    }

    fn finished(&self) -> Vec<(u64, OpenOutcome)> {
        self.rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::OsString;
    use tole_desktop_model::FolderId;

    fn target(path: &str) -> FolderTarget {
        FolderTarget::new(FolderId(0), "Folder", path).expect("an absolute path")
    }

    #[test]
    fn workers_are_bounded_and_a_place_comes_back_when_its_worker_ends() {
        let live = Arc::new(AtomicUsize::new(0));
        let held: Vec<Place> = (0..MAX_WORKERS)
            .map(|_| Place::take(&live).expect("a free place"))
            .collect();
        assert!(Place::take(&live).is_none(), "all places are taken");
        assert_eq!(
            live.load(Ordering::SeqCst),
            MAX_WORKERS,
            "a refusal takes none"
        );
        drop(held);
        assert_eq!(live.load(Ordering::SeqCst), 0);
        assert!(Place::take(&live).is_some(), "a place came back");
    }

    /// What a spawn seam saw: the program and its arguments.
    type Seen = RefCell<Vec<(OsString, Vec<OsString>)>>;

    fn spawned<'a>(seen: &'a Seen) -> impl Fn(Command) -> io::Result<()> + 'a {
        move |c: Command| {
            let args = c.get_args().map(OsString::from).collect();
            seen.borrow_mut().push((c.get_program().to_owned(), args));
            Ok(())
        }
    }

    #[test]
    fn only_an_absolute_path_of_a_folder_that_exists_may_be_opened() {
        assert_eq!(check(&std::env::temp_dir()), None);
        let gone = std::env::temp_dir().join("tole-open-folder-no-such-dir-7f3a");
        assert_eq!(check(&gone), Some(OpenOutcome::NotFound));
        let exe = std::env::current_exe().expect("this test's own file");
        assert_eq!(check(&exe), Some(OpenOutcome::Refused));
    }

    #[test]
    fn a_path_that_is_not_absolute_here_is_refused_whatever_the_model_thought() {
        // Absolute by the model's rule (a drive, a UNC share, a device
        // namespace), relative on this computer.
        for path in ["C:\\Users\\o", "D:/Work", "\\\\pc\\share", "\\\\?\\C:\\x"] {
            assert!(
                FolderTarget::new(FolderId(0), "n", path).is_some(),
                "{path}"
            );
            if cfg!(unix) {
                assert_eq!(check(Path::new(path)), Some(OpenOutcome::Refused), "{path}");
            }
        }
        assert_eq!(check(Path::new("relative/dir")), Some(OpenOutcome::Refused));
        assert_eq!(check(Path::new("-rf")), Some(OpenOutcome::Refused));
    }

    #[test]
    fn a_refused_path_starts_nothing() {
        let seen = Seen::default();
        let spawn = spawned(&seen);
        for path in [
            Path::new("C:\\Users\\o"),
            Path::new("relative"),
            Path::new("/tole-open-folder-no-such-dir-1b2c"),
        ] {
            assert_ne!(run(path, &spawn), OpenOutcome::Opened, "{path:?}");
        }
        let exe = std::env::current_exe().expect("this test's own file");
        assert_eq!(run(&exe, &spawn), OpenOutcome::Refused);
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn a_folder_is_one_argument_to_one_program_with_no_shell() {
        let seen = Seen::default();
        let folder = std::env::temp_dir();
        assert_eq!(run(&folder, &spawned(&seen)), OpenOutcome::Opened);
        let seen = seen.borrow();
        assert_eq!(seen.len(), 1);
        let (program_run, args) = &seen[0];
        assert_eq!(program_run.to_str(), Some(program()));
        assert!(!matches!(program(), "sh" | "bash" | "cmd" | "explorer"));
        assert_eq!(
            args,
            &[folder.clone().into_os_string()],
            "one argv, the path"
        );
        // A path with spaces, quotes and shell marks is still that one argument.
        let odd = std::env::temp_dir().join("a b; $(x) 'y'");
        std::fs::create_dir_all(&odd).expect("a scratch folder");
        let again = Seen::default();
        assert_eq!(run(&odd, &spawned(&again)), OpenOutcome::Opened);
        assert_eq!(again.borrow()[0].1, [odd.clone().into_os_string()]);
        let _ = std::fs::remove_dir(&odd);
    }

    #[test]
    fn a_program_that_cannot_be_run_is_a_failure() {
        let folder = std::env::temp_dir();
        let failing = |_: Command| Err(io::Error::from(ErrorKind::NotFound));
        assert_eq!(run(&folder, &failing), OpenOutcome::Failed);
    }

    #[test]
    fn the_system_opener_answers_a_missing_folder_through_the_channel_not_the_call() {
        let opener = SystemOpener::default();
        let gone = std::env::temp_dir().join("tole-open-folder-no-such-dir-9c1e");
        opener.start(7, &target(&gone.to_string_lossy()));
        let mut got = Vec::new();
        for _ in 0..200 {
            got.extend(opener.finished());
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got, [(7, OpenOutcome::NotFound)]);
        assert!(opener.finished().is_empty(), "each answer once");
    }
}
