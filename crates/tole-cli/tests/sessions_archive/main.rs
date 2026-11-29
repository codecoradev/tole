//! #1020 step 3: `tole sessions archive`. A dry run changes nothing; a move is
//! byte for byte, under the writer lock, never replaces a file, and every
//! interrupted state leaves the whole source or the whole verified copy. `e2e`
//! runs the real binary (owner-only, the CLI itself).
#![cfg(unix)]

mod basic;
#[path = "../common/mod.rs"]
mod common;
mod crash;
mod e2e;
mod hardening;
mod support;
