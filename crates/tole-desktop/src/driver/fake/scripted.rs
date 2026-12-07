//! One scripted reply of the fake `Api`: ready, behind a gate, or a panic.

use std::collections::VecDeque;
use std::sync::mpsc::Receiver;

use tole_client::Result;

pub(super) enum Scripted<T> {
    Now(Result<T>),
    Gate(Receiver<Result<T>>),
    /// The call panics.
    Panic,
}

impl<T> Scripted<T> {
    pub(super) fn settle(self) -> Result<T> {
        match self {
            Scripted::Now(r) => r,
            Scripted::Gate(rx) => rx.recv().unwrap_or_else(|_| Err(super::refused())),
            Scripted::Panic => panic!("a scripted panic in an Api call"),
        }
    }
}

pub(super) type Queue<T> = VecDeque<Scripted<T>>;
