//! Words of the task page's side panel (board S3, #1031), beside the ones the
//! panel already had in [`crate::strings`] (the tab names, the summaries, the
//! sort labels). Wording is a draft, as in the rest of [`crate::strings`].

use crate::task::{PanelUsage, Partial};

/// The panel's own name, for the accessibility tree.
pub const NAME: &str = "Task details";
/// The button that hides the panel, and the one that shows it again.
pub const HIDE: &str = "Hide details";
pub const SHOW: &str = "Show details";

/// A tab nothing was asked for yet: not a zero, not an empty list.
pub const NOT_READ: &str = "Not read yet";
/// A tab whose first read is on its way.
pub const READING: &str = "Reading...";
/// Over rows whose last read failed: they may be old.
pub const STALE: &str = "This may be out of date. Tole could not read it again.";
/// The words before the reason a tab could not be read.
pub const FAILED_PREFIX: &str = "Tole could not read this: ";

/// The Files tab while the serve has no way to list a task's files.
pub const FILES_UNAVAILABLE: &str = "Tole cannot list the files of a task yet.";
/// A tab (other than Files) the serve has nothing to fill.
pub const NOT_AVAILABLE: &str = "Not available yet.";
/// The Files search box: its hint, and the line when nothing matches.
pub const SEARCH_HINT: &str = "Search files";
pub const NO_MATCH: &str = "No file matches";
/// The words before the sort the button is on ("Sort: Newest").
pub const SORT_PREFIX: &str = "Sort: ";

/// The Changes tab: what a row's action reads, and the line about changes that
/// are not file edits (the count is prepended).
pub const ACTION_WRITTEN: &str = "written";
pub const ACTION_EDITED: &str = "edited";
pub const ACTION_DELETED: &str = "deleted";
pub const CHANGES_OTHER: &str =
    "other changes were made by programs and tools. They are not listed.";
pub const CHANGES_OTHER_ONE: &str =
    "other change was made by a program or a tool. It is not listed.";

/// The History tab summary: the count is prepended ("3 prompts").
pub const HISTORY_SUMMARY: &str = "prompts";
pub const HISTORY_SUMMARY_ONE: &str = "prompt";

/// A name or a prompt that was nothing but invisible marks: a row says so
/// instead of drawing a blank line.
pub const UNNAMED_FILE: &str = "(no readable name)";
pub const UNNAMED_PROMPT: &str = "(no readable text)";

/// The rows are not all there is.
pub const PARTIAL_READING: &str = "Still reading this task. The list may grow.";
/// The history read gave up: said under the rows there are, or alone when
/// there are none (after the failure prefix).
pub const PARTIAL_STOPPED: &str = "Tole stopped reading this task. The list may be incomplete.";
pub const STOPPED: &str = "the history was not read to the end.";
/// "Showing the latest 200" (the count is appended).
pub const PARTIAL_CUT: &str = "Partial: showing the latest";

/// The Usage tab's lines.
pub const USAGE_PROMPT: &str = "Read by the model";
pub const USAGE_COMPLETION: &str = "Written by the model";
pub const USAGE_CONTEXT: &str = "Context";
pub const USAGE_COST: &str = "Cost";
/// A figure the serve did not report: never drawn as zero.
pub const NOT_REPORTED: &str = "not reported";
/// "tokens" after a count.
pub const TOKENS: &str = "tokens";

/// The words under a tab's rows when they are not all there is.
pub fn partial_text(why: Partial) -> String {
    match why {
        Partial::Reading => PARTIAL_READING.to_owned(),
        Partial::Stopped => PARTIAL_STOPPED.to_owned(),
        Partial::Cut(n) => format!("{PARTIAL_CUT} {n}"),
    }
}

/// "and 32 more files" under a list the panel did not draw whole.
pub fn more_files_text(more: usize) -> String {
    let unit = if more == 1 { "file" } else { "files" };
    format!("and {more} more {unit}")
}

/// "3 prompts", "1 prompt".
pub fn history_summary(count: usize) -> String {
    let unit = if count == 1 {
        HISTORY_SUMMARY_ONE
    } else {
        HISTORY_SUMMARY
    };
    format!("{count} {unit}")
}

/// The line about changes that are not file edits.
pub fn changes_other_text(count: u32) -> String {
    let rest = if count == 1 {
        CHANGES_OTHER_ONE
    } else {
        CHANGES_OTHER
    };
    format!("{count} {rest}")
}

/// A number with a comma between thousands ("1,250").
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A count of tokens with its unit ("1,250 tokens"), thousands separated by a
/// comma so a long figure reads at a glance.
pub fn tokens_text(n: u64) -> String {
    format!("{} {TOKENS}", thousands(n))
}

/// A cost in millionths of a dollar, to ten-thousandths ("$0.0123"): a
/// session costs cents, and whole cents would show a cheap one as nothing.
pub fn cost_text(micros: u64) -> String {
    let tenths_of_a_cent = micros.saturating_add(50) / 100;
    format!(
        "${}.{:04}",
        tenths_of_a_cent / 10_000,
        tenths_of_a_cent % 10_000
    )
}

/// A size in bytes, to one decimal in the unit that fits ("1.5 kB").
pub fn bytes_text(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "kB", "MB", "GB"];
    if n < 1_000 {
        return format!("{n} B");
    }
    // Tenths of the unit, rounded, so 1,950 reads "2.0 kB" and not "1.9 kB".
    let (mut unit, mut scale) = (0, 1u128);
    while unit + 1 < UNITS.len() && u128::from(n) >= scale * 1_000 {
        scale *= 1_000;
        unit += 1;
    }
    let tenths = (u128::from(n) * 10 + scale / 2) / scale;
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

/// "48%" for a context fullness in permille.
pub fn percent_text(permille: u16) -> String {
    format!("{}%", permille.min(1_000) / 10)
}

/// The lines of the Usage tab: what each figure is and its words; a figure
/// the serve did not report reads [`NOT_REPORTED`], never zero.
pub fn usage_lines(usage: &PanelUsage) -> [(&'static str, String); 4] {
    let or_none = |v: Option<String>| v.unwrap_or_else(|| NOT_REPORTED.to_owned());
    [
        (USAGE_PROMPT, or_none(usage.prompt_tokens.map(tokens_text))),
        (
            USAGE_COMPLETION,
            or_none(usage.completion_tokens.map(tokens_text)),
        ),
        (
            USAGE_CONTEXT,
            or_none(usage.context_permille.map(percent_text)),
        ),
        (USAGE_COST, or_none(usage.cost_micros.map(cost_text))),
    ]
}
