//! The task list of the sidebar (#1374, shell reference section 4.6): one row
//! per task, grouped by working folder with the quick chats as a final group.
//!
//! The rows are fed from `GET /sessions/index` by the driver, as [`RawTaskRow`]
//! (the model names no tole type). The route returns the session's name, its
//! folder, `lastActivity`, whether it is live and busy, and counts; it carries
//! **no preview line and no waiting-for-OK flag**, so the preview is an
//! `Option` filled by whoever has a transcript line, and "needs you" comes from
//! the approvals queue, passed in. Nothing here reads a clock: the relative
//! time is made from a `now` the caller gives ([`relative_time`]).

mod filter;
#[cfg(test)]
mod filter_tests;
mod group;
mod index;
#[cfg(test)]
mod index_tests;
mod row;
mod time;
mod view;

pub use filter::{FilterAction, SidebarFilter, SidebarTab, StatusFilter, MAX_SEARCH_CHARS};
pub use group::{group_rows, TaskGroup, TaskGroupAction, TaskGroupKey};
pub use index::{
    IndexGroups, IndexLoad, IndexRead, ListNote, SessionIndex, MAX_FOLDER_BYTES, MAX_INDEX_ROWS,
};
pub use row::{needs_you, RawTaskRow, RowKind, TaskRow, MAX_PREVIEW_CHARS};
pub use time::relative_time;
pub use view::{SidebarStop, SidebarView};
