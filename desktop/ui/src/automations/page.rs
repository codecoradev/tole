//! The Automations page (board S6): the title with the count, the table or
//! what stands where it would be, the notices, the history of the selected
//! automation and the note about where automations run. A pure function of
//! `ShellModel::automations`; the rows, the words and the colours are the
//! model's.

use rune::{col, row, text, El, ScrollSpec};
use tole_desktop_model::strings::automations as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::Target;

use super::cells::title;
use super::history::history;
use super::keys;
use super::notices::{dismiss, notice, stand_in};
use super::table::table;
use crate::build::Build;
use crate::model::Host;
use crate::tokens;

/// The body of the section while Automations is the section.
pub fn page<S: Host>(m: &Build) -> El {
    let view = &m.automations;
    let st = view.standing();
    let rows = view.page.rows.len();
    let body = match st.table_text(rows) {
        Some(line) => stand_in(line, &view.page.load),
        None => table::<S>(m),
    };
    // The lines about the list come first, then the one about the last press,
    // which carries the button that dismisses it.
    let mut lines: Vec<(String, Option<El>)> = st
        .notices(rows)
        .into_iter()
        .map(|line| (line, None))
        .collect();
    if let Some(page_notice) = &view.page.notice {
        lines.push((words::notice_text(page_notice), Some(dismiss::<S>(m))));
    }
    let notices = lines
        .into_iter()
        .enumerate()
        .map(|(at, (line, button))| notice(keys::notice(at), line, button));
    let remote = !matches!(m.state.connection.target, Target::ThisComputer);
    let scheduler = st.scheduler_known().then(|| scheduler(m, remote));
    col()
        .key(keys::PAGE)
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(size::PAGE_MAX_WIDTH)
                .px(size::PADDING)
                .py(size::PADDING)
                .gap(size::PADDING)
                .child(heading(st.top_line()))
                .child(body)
                .children(notices)
                .children(history::<S>(m))
                .children(scheduler),
        )
}

/// The title and what it is about, with the count at the right: only for a
/// list that was read and is all of the jobs (the model's `top_line`).
fn heading(count: Option<String>) -> El {
    let p = tokens::palette();
    let mut line = row().w_full().gap(size::PADDING).items_start().child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(size::ROW_GAP)
            .child(
                text(words::TITLE)
                    .role("heading")
                    .level(2)
                    .font(title())
                    .color(tokens::color(p.text_primary)),
            )
            .child(
                text(words::SUBTITLE)
                    .font(tokens::body())
                    .color(tokens::color(p.text_muted)),
            ),
    );
    if let Some(count) = count {
        line = line.child(
            text(count)
                .key(keys::COUNT)
                .font(tokens::caption())
                .color(tokens::color(p.text_muted))
                .nowrap(),
        );
    }
    line
}

/// Where automations run: said only for a list that was read.
fn scheduler(m: &Build, remote: bool) -> El {
    let p = tokens::palette();
    text(words::scheduler_note(&m.automations.page.scheduler, remote))
        .key(keys::SCHEDULER)
        .font(tokens::small())
        .color(tokens::color(p.text_faint))
        .w_full()
}
