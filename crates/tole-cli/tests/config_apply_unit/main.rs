//! The config application tests (#208 parts 3a + 3b, user layer #433),
//! moved out of `src/config/apply_tests.rs` to keep `tole-cli/src` under its
//! `scripts/arch-size-allow.txt` entry (the list can only go down, #1251):
//! same coverage, now an integration-test target over the public
//! `tole_cli::config_apply` API. Pure precedence and per-key matrix in
//! `precedence`, the security-sensitive keys in `security`, the startup
//! wiring in `startup`, the per-feature keys (review gate, reasoning effort,
//! TUI theme and keys) in `features`, the timeout keys (#786, #1236) in
//! `timeouts`, the absent-user-config notices (#864) in `absent`.

mod absent;
mod features;
mod precedence;
mod security;
mod startup;
mod support;
mod timeouts;
