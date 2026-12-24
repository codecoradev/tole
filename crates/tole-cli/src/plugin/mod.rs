//! Plugin support: the approval `gate` for plugin specs and the `plugin`
//! subcommand implementation (`cmd`, behind the `mcp` feature).

#[cfg(feature = "mcp")]
mod audit;
pub mod bundle;
#[cfg(feature = "mcp")]
pub mod cmd;
pub mod gate;
mod ledger;
pub mod lock_edit;
#[cfg(feature = "mcp")]
mod revoke;
#[cfg(feature = "mcp")]
pub mod view;
pub mod warn;
