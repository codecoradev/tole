//! #1541: however the loop ends (an I/O error, a panic of the UI thread), a
//! turn waiting on an approval is cancelled and denied, so `event_loop`
//! returns (and `run`'s terminal guard restores the terminal) instead of
//! joining that turn forever.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// A host whose turn asks one approval and reports what it got.
struct AskingHost {
    prompter: Prompter,
    asked: AtomicBool,
    got: Mutex<Option<Verdict>>,
    cancelled: AtomicBool,
}

impl TuiHost for AskingHost {
    fn footer(&self) -> Footer {
        footer()
    }
    fn run_turn(&self, _: &str, c: &CancelToken, _: Arc<dyn TurnObserver>) -> TurnEnd {
        self.asked.store(true, Ordering::SeqCst);
        let v = self
            .prompter
            .ask(ApprovalRequest::new("write_file out.txt", Risk::Write));
        *self.got.lock().unwrap() = Some(v);
        self.cancelled.store(c.is_cancelled(), Ordering::SeqCst);
        TurnEnd::Cancelled
    }
}

/// How the scripted terminal fails once the turn is waiting on its answer.
#[derive(Clone, Copy)]
enum Failure {
    Io,
    Panic,
}

/// Run the loop on its own thread: type a prompt, wait until the turn asks,
/// let the prompt reach the screen, then fail. A watchdog turns a hang into a
/// test failure instead of a stuck CI job.
fn fail_mid_approval(how: Failure) -> (std::thread::Result<Result<(), String>>, Arc<AskingHost>) {
    let (prompter, approvals) = approval_channel();
    let host = Arc::new(AskingHost {
        prompter,
        asked: AtomicBool::new(false),
        got: Mutex::new(None),
        cancelled: AtomicBool::new(false),
    });
    let h = Arc::clone(&host);
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut term = Terminal::with_options(
                TestBackend::new(80, 14),
                TerminalOptions {
                    viewport: Viewport::Inline(VIEWPORT_HEIGHT),
                },
            )
            .unwrap();
            let mut app = App::new(footer());
            let mut script: Vec<Option<Event>> = "go"
                .chars()
                .map(|c| Some(Event::Key(key(KeyCode::Char(c)))))
                .collect();
            script.push(Some(Event::Key(key(KeyCode::Enter))));
            let mut it = script.into_iter();
            let mut quiet = 0;
            let r = event_loop(&mut term, &*h, &mut app, &approvals, |_| {
                if let Some(ev) = it.next() {
                    return Ok(ev);
                }
                // A few idle ticks after the turn asked: the prompt is drawn.
                if !h.asked.load(Ordering::SeqCst) || quiet < 5 {
                    quiet += usize::from(h.asked.load(Ordering::SeqCst));
                    std::thread::sleep(Duration::from_millis(2));
                    return Ok(None);
                }
                match how {
                    Failure::Io => Err(std::io::Error::other("tty gone")),
                    Failure::Panic => panic!("draw blew up"),
                }
            });
            r.map_err(|e| e.to_string())
        }));
        let _ = done_tx.send(res);
    });
    let res = done_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("event_loop hung on a turn waiting for an approval (#1541)");
    (res, host)
}

#[test]
fn a_failing_terminal_mid_approval_returns_the_error_and_denies() {
    let (res, host) = fail_mid_approval(Failure::Io);
    let r = res.expect("no panic");
    assert_eq!(r, Err("tty gone".to_string()));
    assert_eq!(*host.got.lock().unwrap(), Some(Verdict::Deny));
    assert!(
        host.cancelled.load(Ordering::SeqCst),
        "the turn is cancelled"
    );
}

#[test]
fn a_ui_panic_mid_approval_propagates_and_denies() {
    let (res, host) = fail_mid_approval(Failure::Panic);
    let payload = res.expect_err("the panic reaches the caller");
    let msg = payload.downcast_ref::<&str>().copied().unwrap_or_default();
    assert_eq!(msg, "draw blew up");
    assert_eq!(*host.got.lock().unwrap(), Some(Verdict::Deny));
    assert!(
        host.cancelled.load(Ordering::SeqCst),
        "the turn is cancelled"
    );
}
