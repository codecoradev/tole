//! One accepted named-pipe connection: overlapped reads and writes bounded
//! by the timeouts set through [`NamedPipeConn::set_read_timeout`] and
//! [`NamedPipeConn::set_write_timeout`] (serve sets `SERVE_IO_TIMEOUT`), so a
//! silent or stalled client frees its thread like on TCP. The FFI wrappers
//! live in [`super::ffi`]; the event is reset before each operation is armed
//! (never after a wait), so a cancelled operation cannot leave a stale signal
//! for the next one.

use std::cell::Cell;
use std::io;
use std::time::Duration;

use super::ffi;

/// One overlapped read or write with a deadline. `arm` only calls the safe
/// FFI: `Ok(Some(t))` is an immediate completion, `Ok(None)` an armed one
/// (`ERROR_IO_PENDING`), any other error passes through. On the deadline the
/// armed operation is cancelled and drained (it completes with
/// `ERROR_OPERATION_ABORTED` and signals the event), so the event is left
/// unset for the next call and no thread stays parked on it.
fn overlapped_io<T>(
    handle: ffi::HANDLE,
    event: ffi::HANDLE,
    deadline: Option<Duration>,
    timeout_kind: &'static str,
    mut arm: impl FnMut(&mut ffi::OVERLAPPED) -> io::Result<Option<T>>,
    finish: impl Fn(u32) -> T,
) -> io::Result<T> {
    let mut ov = ffi::OVERLAPPED::default();
    ov.hEvent = event;
    ffi::reset_event(event);
    if let Some(t) = arm(&mut ov)? {
        return Ok(t);
    }
    let signalled = match ffi::wait_for_event(event, deadline) {
        Ok(signalled) => signalled,
        Err(e) => {
            // The wait itself failed: the operation is still armed, so cancel
            // and drain it before propagating — the same cleanup as the
            // deadline arm below, for the same invariant (no operation ever
            // outlives this call; Drop never cancels into a live one).
            ffi::cancel_io(handle, Some(&ov));
            ffi::drain_cancelled(handle, &ov);
            return Err(e);
        }
    };
    match signalled {
        true => Ok(finish(ffi::complete_result(handle, &ov)?)),
        false => {
            ffi::cancel_io(handle, Some(&ov));
            ffi::drain_cancelled(handle, &ov);
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("named pipe {timeout_kind} timed out"),
            ))
        }
    }
}

/// One accepted connection over the named pipe.
pub struct NamedPipeConn {
    handle: ffi::HANDLE,
    /// One manual-reset event shared by every overlapped operation of this
    /// connection; reset before each one is armed.
    event: ffi::HANDLE,
    read_timeout: Cell<Option<Duration>>,
    write_timeout: Cell<Option<Duration>>,
}

// SAFETY: the struct is a plain owner of two kernel handles and two `Cell`s;
// kernel handles are process-wide and serve moves one connection to exactly
// one request thread, so no handle is ever touched from two threads.
#[allow(unsafe_code)]
unsafe impl Send for NamedPipeConn {}

impl Drop for NamedPipeConn {
    fn drop(&mut self) {
        // No overlapped operation is outstanding here: each read or write
        // completes or is cancelled and drained before it returns.
        ffi::cancel_io(self.handle, None);
        ffi::close_handle(self.event);
        ffi::close_handle(self.handle);
    }
}

impl NamedPipeConn {
    /// Take over a connected pipe instance handle; the connection owns it
    /// from here (closing it on drop, also on this constructor's failure).
    pub(super) fn open(handle: ffi::HANDLE) -> io::Result<Self> {
        let event = match ffi::open_event() {
            Ok(ev) => ev,
            Err(e) => {
                ffi::close_handle(handle);
                return Err(e);
            }
        };
        Ok(Self {
            handle,
            event,
            read_timeout: Cell::new(None),
            write_timeout: Cell::new(None),
        })
    }

    pub fn set_read_timeout(&self, d: Option<Duration>) -> io::Result<()> {
        self.read_timeout.set(d);
        Ok(())
    }

    pub fn set_write_timeout(&self, d: Option<Duration>) -> io::Result<()> {
        self.write_timeout.set(d);
        Ok(())
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        let handle = self.handle;
        overlapped_io(
            handle,
            self.event,
            self.read_timeout.get(),
            "read",
            |ov| ffi::read_file(handle, buf, ov),
            |done| done as usize,
        )
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        let handle = self.handle;
        overlapped_io(
            handle,
            self.event,
            self.write_timeout.get(),
            "write",
            |ov| ffi::write_file(handle, buf, ov),
            |done| done as usize,
        )
    }

    /// Like [`std::net::TcpStream::flush`]: a no-op. Writes already complete
    /// through `WriteFile`; a real flush (`FlushFileBuffers`) blocks until
    /// the peer reads, which a stalled client could hold forever.
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }
}
