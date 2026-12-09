//! The model of the tole desktop (#1028, part of #527): view state, actions,
//! reducers, design tokens and the string table.
//!
//! This crate has no dependencies today, and may never gain a GUI toolkit or
//! anything from tole. It cannot name them, because the compiler has nothing
//! to resolve them to; `scripts/desktop-check.sh deps` checks the resolved
//! graph so it stays so.
//! The `tole-desktop` crate renders it.
//!
//! - [`Section`], [`ShellState`], [`Action`]: the app shell and its reducer,
//!   tested without a window.
//! - [`Connections`], [`Endpoint`]: the servers the desktop can talk to and the
//!   rule for plain `http://` (owner decision D6); a remote entry holds a
//!   reference to its credential, never the text.
//! - [`ai`]: the owner's AI service (OpenAI, OpenRouter, another), the pasted
//!   key as a [`Secret`] and [`AiSetup`], what the window knows of the key.
//! - [`ServeState`]: what the supervisor of the local serve reports.
//! - [`open_folder`]: "Open the folder", the one thing the window asks of the
//!   computer itself: which folder a task has, and what the host answers.
//! - [`moment`]: the first-setup and recovery moments (boards S1, S11, S12):
//!   what the window says, from its connection and reads, and the one next step.
//! - [`Indicator`], [`Home`]: the header's connection indicator and the home
//!   page, derived from [`ShellState`].
//! - [`FocusTarget`]: the keyboard focus order of the shell.
//! - [`home_stops`], [`starters`], [`start_button`]: the home page's composer
//!   (board S2): the starter cards, what Start does with the words, and the
//!   controls Tab visits.
//! - [`shell_captures`]: the screens and states the offscreen render harness
//!   draws, one image each.
//! - [`TaskRow`], [`TaskGroup`]: the task list of the sidebar, grouped by
//!   folder, fed from the session index.
//! - [`SessionIndex`]: what is known of the session list (unknown, ready, partial,
//!   unreachable), and the groups built from it, with the window's own tasks.
//! - [`ViewPrefs`]: sidebar width, collapsed groups and last section (desktop-only).
//! - [`settings`]: the Settings pages (General, Safety, Helpers, Usage,
//!   Advanced): what the serve says, read-only, and what stands in for what it
//!   does not say.
//! - [`tokens`]: colours, sizes and fonts (one semantic module).
//! - [`strings`]: every word the window shows.

pub mod ai;
pub mod approvals;
mod automations;
mod captures;
mod connections;
mod credential;
pub mod discussions;
mod endpoint;
mod focus;
mod folder_name;
mod header;
mod home;
mod home_compose;
pub mod markdown;
pub mod markdown_cache;
mod moments;
pub mod open_folder;
mod plain;
mod prefs;
mod section;
mod serve_state;
pub mod settings;
mod shell;
#[cfg(test)]
mod shell_badge_tests;
#[cfg(test)]
mod shell_folder_name_tests;
mod sidebar;
mod skills;
pub mod strings;
pub mod task;
mod task_images_strings;
pub mod task_strings;
pub mod tokens;
pub use tokens::{Gradient, BACKDROP};
#[cfg(test)]
mod tokens_contrast_tests;

pub use ai::{
    bind_key, clean_key, key_ref, setup_from_fact, unbind_key, AddressError, AiEvent, AiService,
    AiSetup, KeyError, ModelError, ProviderFact, ServiceError,
};
pub use approvals::{ApprovalCard, ApprovalRequest, ApprovalsAction, ApprovalsState};
pub use automations::{
    page_stops as automations_stops, PageStop as AutomationsStop, Standing as AutomationsStanding,
};
pub use automations::{
    AutomationId, AutomationRow, AutomationsState, NextRun, Notice, Origin, RawJob, RawRun,
    RowNote, RunEntry, RunOutcome, Schedule, Scheduler, SchedulerHost, Switch, ToggleDecision,
    ToggleIntent, ToggleRequest, ToggleResult, OWNER_RESUME_COMMAND,
};
pub use automations::{AutomationsView, HistoryStanding};
pub use captures::{shell_captures, Capture};
pub use connections::{
    ConnectionId, Connections, ConnectionsError, RemoteDraft, RemoteEntry, RemoteId, SavedRemote,
    MAX_NAME_CHARS, MAX_REMOTES,
};
pub use credential::{CredentialRef, CredentialStore, Secret, StoreError};
pub use endpoint::{Endpoint, EndpointError, PlainHttp, Scheme};
pub use focus::FocusTarget;
pub use folder_name::MAX_FOLDER_NAME_CHARS;
pub use header::Indicator;
pub use home::{Home, HomeFolder};
pub use home_compose::{
    first_words, folder_chip_name, home_stops, restore_words, start_button, starter_words,
    starters, starters_offered, HomeStop, StartButton, Starter,
};
pub use moments::{
    moment, Glyph, Moment, MomentInput, MomentView, Next, Placement, Read, ReadSource, Reads, Step,
    StepState,
};
pub use open_folder::{task_folder, FolderTarget, OpenOutcome, MAX_FOLDER_PATH_BYTES};
pub use plain::{is_hidden_char, printable, Load};
pub use prefs::{
    clamp_sidebar_width, PrefsAction, ViewPrefs, BODY_MIN_WIDTH, SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH,
};
pub use section::Section;
pub use serve_state::{OwnerAction, ServeFailure, ServeState};
pub use shell::{Action, Connection, ConnectionStatus, Folder, FolderId, ShellState, Target};
pub use sidebar::{
    group_rows, needs_you, relative_time, FilterAction, IndexGroups, IndexLoad, IndexRead,
    ListNote, RawTaskRow, RowKind, SessionIndex, SidebarFilter, SidebarStop, SidebarTab,
    SidebarView, StatusFilter, TaskGroup, TaskGroupAction, TaskGroupKey, TaskRow, MAX_FOLDER_BYTES,
    MAX_INDEX_ROWS, MAX_PREVIEW_CHARS, MAX_SEARCH_CHARS,
};
pub use skills::{
    is_command_word, skills_scenes, trust_tone, Body as SkillsBody, CopyOffer, CopyPlace,
    SkillsPane, SkillsScene,
};
pub use skills::{
    ApprovedSkill, ArchivedSkill, Badge, BlockedReason, BlockedSkill, RawArchived, RawDraft,
    RawSkill, RawTool, ReviewItem, ReviewReason, SkillsPageState, SkillsView, Tab, ToolChange,
    ToolRow, ToolTrust,
};
pub use task::{status_row, Composer, Item, SendMode, StatusRow, TaskEvent, TaskState, Transcript};
