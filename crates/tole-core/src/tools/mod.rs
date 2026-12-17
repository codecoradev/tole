//! The built-in file tools (`file_tools`, `read_file`) and the `todo`
//! tools: leaf tools that only depend on `tool`; `history`
//! (`search_history`) reads the session's entries, so it also depends on
//! the session model (`entry`, `storage`, `turn::compaction`).

pub mod edit_file;
pub mod file_tools;
pub mod history;
pub mod read_file;
pub mod todo;
