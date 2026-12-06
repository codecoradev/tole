//! Words of the Settings pages (boards S9, S10 and S16, and the Usage and
//! Advanced groups). Wording is a draft, as in the rest of [`crate::strings`].
//!
//! Every line that says a setting cannot be changed here says so in plain
//! words and never offers a control that does nothing: the desktop reads the
//! serve and has no route that writes its configuration (writing config and
//! profiles is not a serve route, docs/desktop-design.md section 0).

use crate::settings::Group;

pub const TITLE: &str = "Settings";
/// The name of the control in the rail that opens the Settings.
pub const OPEN: &str = "Settings";
/// The name of the navigation of the groups.
pub const NAV_LABEL: &str = "Settings groups";
pub const REFRESH: &str = "Read again";
pub const REFRESHING: &str = "Reading...";

/// The navigation entry and path part of a group.
pub fn group_label(group: Group) -> &'static str {
    match group {
        Group::General => "General",
        Group::Safety => "Safety",
        Group::Helpers => "Helpers",
        Group::Usage => "Usage",
        Group::Advanced => "Advanced",
    }
}

/// The line under the title of a group's page.
pub fn group_subtitle(group: Group) -> &'static str {
    match group {
        Group::General => "Your AI service, your folders and how Tole reaches you.",
        Group::Safety => "How careful Tole is. This applies to every task and automation.",
        Group::Helpers => "Helpers are the personas Tole can work as in a task or a discussion.",
        Group::Usage => "How much of the AI service Tole is using.",
        Group::Advanced => "What this window knows about the Tole service it talks to.",
    }
}

// ---- what stands in a value's place ----

pub const NOT_READ: &str = "Not read yet";
pub const READING: &str = "Reading...";
pub const READ_FAILED: &str = "Tole could not read this. Try Read again.";
pub const NOT_OFFERED: &str = "This Tole service does not offer it.";
pub const NOT_KNOWN: &str = "Not known";
pub const NOT_AVAILABLE: &str = "Not available yet";
/// A value that looks like a credential: only that it is set.
pub const SECRET_SET: &str = "Set (hidden)";
/// The tag on a value that was cut.
pub const CUT: &str = "Cut";

/// Where the owner changes what these pages only show.
pub const CONFIG_COMMAND: &str = "tole config check";

// ---- General (S10) ----

pub const AI_SERVICE: &str = "AI service";
pub const ROW_SERVICE: &str = "Tole service";
pub const ROW_DEFAULT_MODEL: &str = "Default model";
pub const ROW_MODEL_COUNT: &str = "Models you can choose from";
pub const AI_SERVICE_NOTE: &str = "The AI service and its key are set in your config file, not here. This window never shows or changes a key. In a terminal, `tole config check` lists the files and where each setting comes from.";
pub const FOLDERS: &str = "Folders Tole can work in";
pub const FOLDERS_EMPTY: &str = "No folder yet";
pub const FOLDERS_NOTE: &str = "Adding or removing a folder here is not available yet.";
pub const REMINDERS: &str = "Reminders and display";
pub const ROW_NOTIFY_NEEDS: &str = "Tell me when a task needs me";
pub const ROW_NOTIFY_DONE: &str = "Tell me when a task finishes";
pub const NOTIFY_NOTE: &str =
    "Tole sends no desktop notification yet. A task that needs you is counted beside Approvals.";
pub const ROW_TEXT_SIZE: &str = "Text size";
pub const TEXT_SIZE_NORMAL: &str = "Normal";
pub const ROW_LANGUAGE: &str = "Language";
pub const LANGUAGE_ENGLISH: &str = "English";
pub const FIXED_NOTE: &str = "Fixed in this version.";

// ---- Safety (S9) ----

pub const CARE_TITLE: &str = "How careful should Tole be?";
pub const CARE_LEAD: &str =
    "Every task in this window starts in Ask me first. Nothing here changes that.";
pub const CARE_ASK: &str = "Ask me first";
pub const CARE_ASK_NOTE: &str =
    "Tole asks before it changes, creates or deletes anything. Reading is always free.";
pub const CARE_LOOK: &str = "Look only";
pub const CARE_LOOK_NOTE: &str = "Tole can read and answer, but cannot change anything at all.";
pub const CARE_FREE: &str = "Work freely in this folder";
pub const CARE_FREE_NOTE: &str = "Tole may create and edit files inside the folder without asking. It still asks for everything else.";
pub const TAG_RECOMMENDED: &str = "Recommended";
pub const TAG_IN_USE: &str = "In use";
pub const TAG_NOT_OFFERED_YET: &str = "Not offered yet";
pub const TAG_NOT_OFFERED: &str = "Not offered here";
pub const ALWAYS_ASKS: &str = "Tole always asks you before it:";
pub const ALWAYS_ASKS_ITEMS: [&str; 4] = [
    "deletes or replaces a file",
    "runs a program on your computer",
    "uses a tool you connected",
    "touches anything outside the folders you added",
];
pub const ALWAYS_ASKS_NOTE: &str = "This window has no switch that turns these off, on purpose. An action marked Destructive can never be allowed ahead of time.";
pub const EXPIRY_TITLE: &str = "If you do not answer";
pub const ROW_EXPIRY: &str = "A question expires after";
pub const EXPIRY_NOTE: &str = "An expired question is treated as \"Don't allow\". Tole never goes ahead on its own. The Tole service sets this time; this window cannot change it.";

/// "15 minutes", "1 minute", "45 seconds".
pub fn duration_words(secs: u64) -> String {
    match secs {
        s if s >= 120 && s % 60 == 0 => format!("{} minutes", s / 60),
        60 => "1 minute".to_owned(),
        1 => "1 second".to_owned(),
        s => format!("{s} seconds"),
    }
}

// ---- Helpers (S16) ----

pub const HELPERS_TITLE: &str = "Helpers";
pub const HELPERS_NOTE: &str =
    "A helper is chosen when a task starts and does not change while it runs.";
pub const HELPERS_EMPTY: &str = "No helpers are set up";
pub const HELPERS_EMPTY_NOTE: &str =
    "A helper is a [profiles.<name>] table in your user config. New helper and Duplicate are not available here yet.";
pub const HELPER_LIST: &str = "Helpers";
pub const HELPER_UNNAMED: &str = "Unnamed helper";
pub const HELPER_NO_PERSONA: &str = "No persona text";
pub const HELPER_BROKEN: &str = "This helper could not be loaded";
pub const THINKS: &str = "How this helper thinks";
pub const PERSONA_NOTE: &str =
    "Only the first line of the persona is shown. The rest stays in the file you edit.";
pub const ROW_MODEL: &str = "AI model";
pub const MODEL_SAME: &str = "Same as Tole";
pub const ROW_SECOND_OPINION: &str = "Second opinion model";
pub const SECOND_OPINION_NONE: &str = "None";
pub const MEMORY: &str = "Memory";
pub const ROW_MEMORY_ROOM: &str = "Notebook";
pub const MEMORY_NOTE: &str =
    "Used only when memory is switched on in your config. A helper cannot switch it on.";
pub const MAY_USE: &str = "What this helper may use";
pub const MAY_USE_LEAD: &str = "Allowed without asking, as the service resolves it for this helper. Anything else still asks you each time.";
pub const MAY_USE_NONE: &str = "Nothing is allowed ahead of time. Tole asks each time.";
pub const MAY_USE_NOTE: &str =
    "Tole never gives a helper more than you have. Change this in your config file.";
pub const TIERS: &str = "Models by size";

/// "6 helpers".
pub fn helper_count(n: usize) -> String {
    if n == 1 {
        "1 helper".to_owned()
    } else {
        format!("{n} helpers")
    }
}

/// "and 3 more": entries the page has no room for.
pub fn more(n: usize) -> String {
    format!("and {n} more")
}

// ---- Usage ----

pub const USAGE_TITLE: &str = "Usage the window shows";
pub const ROW_CONTEXT: &str = "Conversation space used";
pub const ROW_TOKENS_SENT: &str = "Tokens sent";
pub const ROW_TOKENS_RECEIVED: &str = "Tokens received";
pub const USAGE_NOTE: &str = "Tole reads usage for each task while it runs. There is no total across tasks and no price here.";

// ---- Advanced ----

pub const SERVICE_TITLE: &str = "The Tole service";
pub const ROW_VERSION: &str = "Version";
pub const ROW_PROTOCOL: &str = "Protocol";
pub const ROW_ACCESS: &str = "This window may";
pub const ACCESS_FULL: &str = "Change things, after your OK";
pub const ACCESS_READ_ONLY: &str = "Only look (read-only access)";
pub const ROW_FEATURES: &str = "Features";
pub const CLOSING_TITLE: &str = "Closing the window";
pub const ROW_CLOSING: &str = "When you close this window";
pub const CLOSING_VALUE: &str = "Tole keeps running";
pub const CLOSING_NOTE: &str = "Automations and tasks in progress continue.";
pub const FILE_TITLE: &str = "Your settings file";
pub const FILE_LEAD: &str = "What these pages show and cannot change lives in your config file. In a terminal, `tole config check` lists the files and where each setting comes from.";
