//! The kernel32 FFI surface of the Windows named pipe transport.
//!
//! Every kernel32 call of the transport is wrapped here in a safe function
//! that documents the handle ownership it relies on; the per-connection
//! overlapped IO lives in [`super::conn`], the listener in [`super`]. The
//! module-level opt-in covers exactly this wrapper file and `conn.rs` (its
//! `unsafe impl Send`); no other file of the transport may hold `unsafe`.
#![allow(unsafe_code)] // SAFETY: kernel32 named-pipe, event and overlapped-IO FFI; each wrapper states the invariant its callers must hold.

use std::io;
use std::time::Duration;

pub(super) use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, ResetEvent, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::System::IO::CancelIoEx as RawCancelIoEx;
use windows_sys::Win32::System::IO::GetOverlappedResult;
pub(super) use windows_sys::Win32::System::IO::OVERLAPPED;

/// Read and write buffer of one pipe instance, in the range of the loopback
/// TCP socket buffers: the pipe is on the same machine, nothing here wants
/// throughput buffering.
pub(super) const PIPE_BUFFER_BYTES: u32 = 8192;

pub(super) fn last_error() -> io::Error {
    io::Error::last_os_error()
}

pub(super) fn err_is(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

/// UTF-16 with the terminating NUL `CreateNamedPipeW` needs.
pub(super) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Milliseconds for a `WaitForSingleObject` deadline.
pub(super) fn wait_ms(d: Duration) -> u32 {
    d.as_millis().min(u32::MAX as u128) as u32
}

/// Close a kernel handle this module's callers own; failures of a close are
/// not recoverable and are dropped.
pub(super) fn close_handle(h: HANDLE) {
    // SAFETY: the caller owns `h` and hands it over exactly once.
    unsafe {
        let _ = CloseHandle(h);
    }
}

/// Cancel every pending (or the one given) overlapped operation of `h`.
pub(super) fn cancel_io(h: HANDLE, ov: Option<&OVERLAPPED>) {
    // SAFETY: `h` is owned by the caller and no other thread races this
    // connection's IO (serve runs one connection on one thread).
    unsafe {
        let _ = RawCancelIoEx(h, ov.map_or(std::ptr::null(), |o| o as *const _ as *mut _));
    }
}

/// Disconnect the client end of one pipe instance.
pub(super) fn disconnect(h: HANDLE) {
    // SAFETY: the caller owns the instance and guarantees no IO is pending.
    unsafe {
        let _ = DisconnectNamedPipe(h);
    }
}

/// Create an unnamed, non-inheritable, manual-reset event, initial state
/// unset. Each operation resets it before arming, so a cancelled operation
/// can never leave a stale signal behind.
pub(super) fn open_event() -> io::Result<HANDLE> {
    // SAFETY: the event has no name and no descriptor to inherit; the
    // returned handle is stored and closed by its owner (listener or
    // connection).
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if event.is_null() || event == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    Ok(event)
}

/// Create one pipe instance of `name_wide`. `first` passes
/// `FILE_FLAG_FIRST_PIPE_INSTANCE`: only the listener's very first instance
/// may claim the name, and the kernel refuses that create while any instance
/// of the name exists (another serve, of any user that can reach the
/// namespace).
pub(super) fn create_instance(name_wide: &[u16], first: bool) -> io::Result<HANDLE> {
    let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    // SAFETY: `name_wide` is a NUL-terminated UTF-16 buffer this module owns;
    // the null security attributes select the default descriptor (module
    // header) and the returned handle is stored and closed by the listener or
    // the connection that takes it over.
    let h = unsafe {
        CreateNamedPipeW(
            name_wide.as_ptr(),
            open_mode,
            pipe_mode,
            PIPE_UNLIMITED_INSTANCES,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            0,
            std::ptr::null(),
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    Ok(h)
}

/// Arm the overlapped `ConnectNamedPipe` on `handle`; the completion signals
/// `event`, which the caller has reset.
pub(super) fn start_connect(handle: HANDLE, event: HANDLE) -> io::Result<OVERLAPPED> {
    let mut ov = OVERLAPPED::default();
    ov.hEvent = event;
    // SAFETY: `ov` is returned to the caller, which keeps it alive until the
    // operation completes; `handle` and `event` are this module's handles.
    let ok = unsafe { ConnectNamedPipe(handle, &mut ov) };
    if ok != 0 {
        return Ok(ov);
    }
    let e = last_error();
    // A client connected between create and connect: the event is signalled
    // and `GetOverlappedResult` will complete the operation.
    if err_is(&e, ERROR_PIPE_CONNECTED) || err_is(&e, ERROR_IO_PENDING) {
        return Ok(ov);
    }
    Err(e)
}

/// Wait for `event` up to `d`: `Ok(true)` when it signalled, `Ok(false)` on
/// the deadline.
pub(super) fn wait_for_event(event: HANDLE, d: Option<Duration>) -> io::Result<bool> {
    let ms = match d {
        Some(d) => wait_ms(d),
        None => INFINITE,
    };
    // SAFETY: `event` is a handle this module created and owns.
    let r = unsafe { WaitForSingleObject(event, ms) };
    match r {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(last_error()),
    }
}

/// Reset a manual-reset event this module's callers own.
pub(super) fn reset_event(event: HANDLE) {
    // SAFETY: the event belongs to the caller and is reset before the next
    // operation is armed, so no previous operation can signal it late.
    unsafe {
        let _ = ResetEvent(event);
    }
}

/// Read the result of the completed operation `ov` of `handle` (`bWait`
/// false: the caller saw the event signal first).
pub(super) fn complete_result(handle: HANDLE, ov: &OVERLAPPED) -> io::Result<u32> {
    let mut done = 0u32;
    // SAFETY: the completed operation belongs to `ov`; its event already
    // signalled, so this does not block.
    if unsafe { GetOverlappedResult(handle, ov, &mut done, 0) } == 0 {
        return Err(last_error());
    }
    Ok(done)
}

/// Drain the cancelled operation `ov` of `handle` (blocks until the kernel
/// reports it aborted), so nothing stays armed on its event.
pub(super) fn drain_cancelled(handle: HANDLE, ov: &OVERLAPPED) {
    let mut done = 0u32;
    // SAFETY: waits for the operation just cancelled; `ov` outlives the call.
    unsafe {
        let _ = GetOverlappedResult(handle, ov, &mut done, 1);
    }
}

/// One overlapped read arm: `Ok(Some(n))` bytes read immediately, `Ok(Some(0))`
/// when the peer closed the pipe (the TCP FIN analogue), `Ok(None)` when the
/// operation is armed (`ERROR_IO_PENDING`) and the caller must wait.
pub(super) fn read_file(
    handle: HANDLE,
    buf: &mut [u8],
    ov: &mut OVERLAPPED,
) -> io::Result<Option<usize>> {
    let len = buf.len().min(u32::MAX as usize) as u32;
    let mut n = 0u32;
    // SAFETY: `buf` outlives the call and `ov` is the operation the helper
    // (`overlapped_io`) owns; the handle is the connection's.
    let ok = unsafe { ReadFile(handle, buf.as_mut_ptr(), len, &mut n, ov) };
    if ok != 0 {
        return Ok(Some(n as usize));
    }
    let e = last_error();
    if err_is(&e, ERROR_BROKEN_PIPE) || err_is(&e, ERROR_NO_DATA) {
        Ok(Some(0))
    } else if err_is(&e, ERROR_IO_PENDING) {
        Ok(None)
    } else {
        Err(e)
    }
}

/// One overlapped write arm: `Ok(Some(n))` bytes written immediately,
/// `Ok(None)` when armed (`ERROR_IO_PENDING`).
pub(super) fn write_file(
    handle: HANDLE,
    buf: &[u8],
    ov: &mut OVERLAPPED,
) -> io::Result<Option<usize>> {
    let len = buf.len().min(u32::MAX as usize) as u32;
    let mut n = 0u32;
    // SAFETY: `buf` outlives the call and `ov` is the operation the helper
    // (`overlapped_io`) owns; the handle is the connection's.
    let ok = unsafe { WriteFile(handle, buf.as_ptr(), len, &mut n, ov) };
    if ok != 0 {
        return Ok(Some(n as usize));
    }
    let e = last_error();
    if err_is(&e, ERROR_IO_PENDING) {
        Ok(None)
    } else {
        Err(e)
    }
}

/// The access-denied / busy wording of a refused first instance: another
/// serve holds the name (or is starting).
pub(super) fn is_second_start_error(e: &io::Error) -> bool {
    err_is(e, ERROR_ACCESS_DENIED) || err_is(e, ERROR_PIPE_BUSY)
}
