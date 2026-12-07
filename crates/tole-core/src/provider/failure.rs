//! The typed cause of a failed provider call.
//!
//! A [`FailureKind`] is decided from STRUCTURED facts only: the HTTP status
//! code, the transport's own error class (a timeout, a failed connect or
//! lookup) or the `io::ErrorKind` of a cut stream. It is never
//! read out of error text: a provider's reply body, however hostile or odd, is
//! prose, and prose cannot pick the kind. Anything the facts do not settle is
//! [`FailureKind::Unknown`].
//!
//! The kind is recorded as the optional `failure_kind` key of the durable
//! `provider failed` error entry (a missing key reads as `Unknown`, so old
//! session files replay unchanged) and rides in the `problem` of a turn answer.

use crate::entry::{Entry, EntryType};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::io::ErrorKind;

/// Declares [`FailureKind`] together with its list of every kind
/// ([`FailureKind::ALL`]) and its wire names ([`FailureKind::as_str`]) in ONE
/// place, so a kind cannot be added to the enum and left out of the list or
/// the names (a kind missing from the list would read back as `Unknown`).
macro_rules! failure_kinds {
    ($($(#[$m:meta])* $v:ident => $name:literal,)+) => {
        /// Why a provider call failed, in terms a front end can word for its
        /// owner. `#[non_exhaustive]`: new kinds will come, so a match outside
        /// this crate keeps a fallback arm. The wire name is
        /// [`FailureKind::as_str`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        #[non_exhaustive]
        pub enum FailureKind {
            $($(#[$m])* $v,)+
        }

        impl FailureKind {
            /// Every kind, for a host that checks its own mapping covers each one.
            pub const ALL: [FailureKind; [$(stringify!($v)),+].len()] =
                [$(FailureKind::$v),+];

            /// The wire name (snake_case).
            pub fn as_str(self) -> &'static str {
                match self {
                    $(FailureKind::$v => $name,)+
                }
            }
        }
    };
}

failure_kinds! {
    /// The provider could not be reached or the connection dropped: a failed
    /// connect or lookup, a refused or reset connection, a stream cut short.
    /// A TLS fault is not here: see [`FailureKind::from_transport`].
    Network => "network",
    /// The call ran out of time (the transport's timeout, or HTTP 408).
    Timeout => "timeout",
    /// The provider refused the credential or the access (HTTP 401 or 403).
    AuthRefused => "auth_refused",
    /// A limit was reached: too many requests (429) or no balance left (402).
    LimitReached => "limit_reached",
    /// The provider failed on its side (HTTP 5xx).
    ServerError => "server_error",
    /// The provider refused the request itself (any other HTTP 4xx).
    BadRequest => "bad_request",
    /// Nothing structured says why. Also what an old log without the key reads as.
    #[default]
    Unknown => "unknown",
}

impl FailureKind {
    /// The kind of a wire name; a name this version does not know (written by a
    /// newer one) is `Unknown`, never an error.
    pub fn from_wire(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == name)
            .unwrap_or_default()
    }

    /// The kind of an HTTP status the provider answered with.
    pub fn from_status(code: u16) -> Self {
        match code {
            401 | 403 => FailureKind::AuthRefused,
            402 | 429 => FailureKind::LimitReached,
            408 => FailureKind::Timeout,
            400..=499 => FailureKind::BadRequest,
            500..=599 => FailureKind::ServerError,
            _ => FailureKind::Unknown,
        }
    }

    /// The kind of an I/O failure by its class (a cut stream, a refused connect).
    pub fn from_io(e: &std::io::Error) -> Self {
        // ureq reports a body error as an io error that wraps its own.
        if let Some(inner) = e.get_ref().and_then(|i| i.downcast_ref::<ureq::Error>()) {
            return Self::from_transport(inner);
        }
        match e.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => FailureKind::Timeout,
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::BrokenPipe
            | ErrorKind::UnexpectedEof
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable => FailureKind::Network,
            _ => FailureKind::Unknown,
        }
    }

    /// The kind of an error of the HTTP transport, by its class. A TLS fault
    /// is `Unknown` on purpose: a failed certificate check arrives as an
    /// `io` error of kind `InvalidData` and `ureq`'s own `Tls` and `Rustls`
    /// errors are local faults (a bad server name, a broken client config),
    /// none of which says the provider could not be reached.
    pub fn from_transport(e: &ureq::Error) -> Self {
        use ureq::Error as E;
        match e {
            E::Timeout(_) => FailureKind::Timeout,
            E::HostNotFound | E::ConnectionFailed => FailureKind::Network,
            E::Io(io) => Self::from_io(io),
            E::StatusCode(code) => Self::from_status(*code),
            _ => FailureKind::Unknown,
        }
    }

    /// The kind the log recorded for the provider failure that settled the
    /// newest turn: `None` when the newest `error` entry is not a provider
    /// failure; `Some(Unknown)` for one written before the key existed.
    ///
    /// A turn appends its error entry last and builds its problem right
    /// after, so the entry this reads is the one of the turn that just failed.
    /// The scan does not rely on that alone: a `message` entry after the
    /// newest error entry means a later turn began (and was not a provider
    /// failure), so an older turn's cause is never attached to it.
    pub fn recorded(entries: &[Entry]) -> Option<Self> {
        let last = entries.iter().rev().find_map(|e| match e.kind.as_str() {
            EntryType::MESSAGE => Some(None),
            EntryType::ERROR => Some(Some(e)),
            _ => None,
        })??;
        (last.payload["error"] == "provider failed").then(|| {
            last.payload["failure_kind"]
                .as_str()
                .map_or(Self::Unknown, Self::from_wire)
        })
    }
}

impl Serialize for FailureKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// Reads any JSON value: a string this version does not know, or a value of
/// another type, is `Unknown`, so a newer writer never breaks an older reader.
impl<'de> Deserialize<'de> for FailureKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(v.as_str().map_or(Self::Unknown, Self::from_wire))
    }
}
