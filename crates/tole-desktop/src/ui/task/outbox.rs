//! A message on its way: when the words must come back into the composer. The
//! rules moved to the model (`tole_desktop_model::task`), so that every window
//! uses the same ones; this keeps the old paths.

pub use tole_desktop_model::task::{Outbox, Seen};
