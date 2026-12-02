//! Unit-style tests of the delegated-approvals queue (#714), moved out of `src/`
//! (#1249, size guard): they use the public API of the crate only.

mod builder;
mod fingerprint_and_decisions;
mod log_integrity;
mod support;
mod window_and_consume;
