//! What the window learns from the last frame of the transcript list. The rules
//! moved to the model (`tole_desktop_model::task`), so that every window draws
//! by the same ones; this keeps the old paths.

pub use tole_desktop_model::task::{laid_rows as rows, Drawn, Reported};
