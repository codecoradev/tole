//! The Windows named pipe transport of `tole serve` (#1051).
//!
//! `--socket <path>` on Windows binds a named pipe named after the argument
//! ([`pipe_name`]: a hash of the path, so the pipe namespace holds no paths
//! and the length rules of a socket path do not apply). Everything above the
//! [`crate::serve_support::transport::Listener`]/`Conn` seam is the TCP and
//! Unix-socket code: the routes, the bearer token, the auth-failure limiter
//! (a pipe peer counts as loopback, like a Unix-socket peer) and the event
//! stream are one code path; only where the bytes come from differs.
//!
//! The boundary (see docs/mobile-control.md and docs/threat-model.md):
//!
//! - The pipe is created with the default security descriptor and
//!   `PIPE_REJECT_REMOTE_CLIENTS`: a remote SMB client is refused by the
//!   kernel, and a local client needs what the default descriptor grants —
//!   the creator user, SYSTEM and Administrators. That is the OS-user
//!   boundary, as for the Unix socket's `0700` directory; the documented
//!   difference is that an administrator of another user also gets in.
//! - Second-start detection is `FILE_FLAG_FIRST_PIPE_INSTANCE` on the first
//!   `CreateNamedPipeW`: the kernel refuses the create while any instance of
//!   the name exists and releases the name when the last handle closes,
//!   however the process ends — the `flock` on `<socket>.lock`. A killed
//!   serve leaves no pipe file behind. The listener rearms its next instance
//!   while the accepted one is still open, so the name never lapses mid-run.
//! - The credential is the same per-launch token as everywhere
//!   (`--token-file` or `--token`); `--token-fd` stays Unix-only, since
//!   inherited descriptors have no equivalent here.
//!
//! Module layout: the kernel32 wrappers live in [`ffi`], the accepted
//! connection in [`conn`], the listener below. The unsafe opt-in covers
//! `ffi.rs` and the `unsafe impl Send` in `conn.rs` only.

use std::io;
use std::path::Path;
use std::time::Duration;

mod conn;
mod ffi;

pub use conn::NamedPipeConn;
use ffi::{
    cancel_io, close_handle, complete_result, create_instance, disconnect, is_second_start_error,
    open_event, reset_event, start_connect, to_wide, wait_for_event, HANDLE,
};

/// The pipe name for `socket`: `\\.\pipe\tole-serve-` plus a 64-bit FNV-1a of
/// the argument's bytes. A hash (not the path) keeps the name inside the pipe
/// namespace's length rules and keeps paths out of the global pipe list; the
/// first-instance check makes even a hash collision fail closed (a second
/// start is refused), never hijacked.
fn pipe_name(socket: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in socket.as_os_str().as_encoded_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!(r"\\.\pipe\tole-serve-{h:016x}")
}

/// The `--socket` listener on Windows: one pipe instance with a connect
/// already pending. Its live span is the exclusivity proof
/// (`FIRST_PIPE_INSTANCE` at bind, the next instance armed before the
/// accepted one is handed away, so an instance of the name stays open for the
/// whole life). Dropping it disconnects and closes the pending instance.
pub struct NamedPipeListener {
    name_wide: Vec<u16>,
    inner: std::cell::RefCell<ListenerInner>,
}

struct ListenerInner {
    /// The instance whose connect is pending, or null when none is (the
    /// listener could not rearm after the last accept; it refuses further
    /// accepts and the name is released at drop).
    handle: HANDLE,
    event: HANDLE,
    overlapped: ffi::OVERLAPPED,
    armed: bool,
}

impl Drop for NamedPipeListener {
    fn drop(&mut self) {
        let inner = self.inner.borrow();
        // Cancel the outstanding connect first, then disconnect: no IO may
        // be pending at a disconnect (the order the pipe API requires).
        cancel_io(inner.handle, Some(&inner.overlapped));
        disconnect(inner.handle);
        close_handle(inner.event);
        close_handle(inner.handle);
    }
}

/// Bind the named pipe for `socket` (`--socket` on Windows). Refuses when
/// another process already holds an instance of the name (the second-start
/// check), in the words the Unix refusal uses.
pub fn bind_socket(socket: &Path) -> Result<NamedPipeListener, String> {
    let name_wide = to_wide(&pipe_name(socket));
    let handle = create_instance(&name_wide, true).map_err(|e| {
        if is_second_start_error(&e) {
            format!(
                "--socket {}: another tole serve already runs on it or is starting; \
                 attach to it instead of starting another",
                socket.display()
            )
        } else {
            format!(
                "--socket {}: cannot create the named pipe: {e}",
                socket.display()
            )
        }
    })?;
    let event = match open_event() {
        Ok(ev) => ev,
        Err(e) => {
            close_handle(handle);
            return Err(format!(
                "--socket {}: cannot create the named pipe: {e}",
                socket.display()
            ));
        }
    };
    let overlapped = match start_connect(handle, event) {
        Ok(ov) => ov,
        Err(e) => {
            close_handle(event);
            close_handle(handle);
            return Err(format!(
                "--socket {}: cannot listen on the named pipe: {e}",
                socket.display()
            ));
        }
    };
    Ok(NamedPipeListener {
        name_wide,
        inner: std::cell::RefCell::new(ListenerInner {
            handle,
            event,
            overlapped,
            armed: true,
        }),
    })
}

impl NamedPipeListener {
    /// Wait up to `wait` for a client: `Ok(true)` when one connected and
    /// [`complete`](Self::complete) can finish it, `Ok(false)` when none came
    /// in time (the connect stays armed for the next call). An `Err` means
    /// the listener can no longer accept.
    pub fn wait_connect(&self, wait: Duration) -> io::Result<bool> {
        let inner = self.inner.borrow();
        if !inner.armed {
            return Err(io::Error::other("the named pipe listener is not accepting"));
        }
        // The pending connect signals the event; nothing here cancels it, so
        // a timed-out wait leaves the connect armed for the next call.
        wait_for_event(inner.event, Some(wait))
    }

    /// Finish the connect [`wait_connect`](Self::wait_connect) saw ready and
    /// return the connection. A fresh instance is armed for the next client
    /// while the accepted one is still open (the name never lapses); if that
    /// rearm fails, the accepted connection is still returned and later
    /// accepts are refused.
    pub fn complete(&self) -> io::Result<NamedPipeConn> {
        let mut inner = self.inner.borrow_mut();
        if complete_result(inner.handle, &inner.overlapped).is_err() {
            // The connect itself failed (a client vanished): replace the
            // instance, keeping the old one open until the new connect is
            // armed so the name never lapses.
            return match self.rearm(&mut inner) {
                Ok(()) => Err(io::Error::other(
                    "a named pipe client vanished before connecting",
                )),
                Err(e) => Err(e),
            };
        }
        let conn = NamedPipeConn::open(inner.handle)?;
        inner.handle = std::ptr::null_mut();
        inner.armed = false;
        match self.rearm(&mut inner) {
            Ok(()) => Ok(conn),
            // Handle exhaustion or a vanished namespace: the client is still
            // served; only further accepts are refused (wait_connect above).
            Err(_) => Ok(conn),
        }
    }

    /// Create the next instance and arm its connect, storing it in `inner`.
    /// Called with the previous instance still open, so an instance of the
    /// name exists at every moment of the listener's life.
    fn rearm(&self, inner: &mut ListenerInner) -> io::Result<()> {
        let handle = create_instance(&self.name_wide, false)?;
        // The event is reset before the new connect is armed, so the
        // completed previous operation (or its cancelled remainder) cannot
        // signal it late.
        reset_event(inner.event);
        match start_connect(handle, inner.event) {
            Ok(ov) => {
                // The replaced instance's client (if any) has been taken over
                // or reported; nothing is pending on it.
                disconnect(inner.handle);
                close_handle(inner.handle);
                inner.handle = handle;
                inner.overlapped = ov;
                inner.armed = true;
                Ok(())
            }
            Err(e) => {
                // The fresh instance's connect never armed; close it so the
                // name's instance count does not leak.
                close_handle(handle);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipe_name_is_a_stable_hash_of_the_path_without_the_path_in_it() {
        let a = pipe_name(&std::path::PathBuf::from(r"C:\Users\me\tole\serve.sock"));
        let b = pipe_name(&std::path::PathBuf::from(r"C:\Users\me\tole\serve.sock"));
        let c = pipe_name(&std::path::PathBuf::from(r"C:\Users\me\tole\other.sock"));
        assert_eq!(a, b, "the same path names the same pipe");
        assert_ne!(a, c, "a different path names a different pipe");
        assert!(a.starts_with(r"\\.\pipe\tole-serve-"), "{a}");
        assert!(
            !a.contains("Users"),
            "{a}: the path must not appear in the name"
        );
        assert_eq!(a.chars().count(), r"\\.\pipe\tole-serve-".len() + 16, "{a}");
    }
}
