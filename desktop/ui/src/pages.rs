//! The bodies the page frame holds for the shell's own states: the home page
//! (board S2: the folders and "New task") and a section whose page is not
//! built yet. The pages of the sections (approvals, automations, skills and
//! tools, discussions, settings) are their own modules, written model first;
//! until each exists its section says so, in the model's words.

use rune::{col, el, row, text, El};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, Action, FocusTarget, HomeFolder, Section};

use crate::build::Build;
use crate::focus::Stop;
use crate::model::{Host, ShellModel};
use crate::{keys, tokens};

/// The body of the section the shell is on.
pub fn body<S: Host>(m: &ShellModel) -> El {
    body_in::<S>(&Build::new(m))
}

/// The body of the section the shell is on, in a build that is already
/// started (the window makes its Tab order once, see [`Build`]).
pub fn body_in<S: Host>(m: &Build) -> El {
    if let Some(id) = m.task.shown() {
        return crate::task::view::page::<S>(m, id);
    }
    match m.state.section {
        Section::NewTask => home::<S>(m),
        Section::Approvals => crate::approvals::page::<S>(m),
        Section::Automations => crate::automations::page::<S>(m),
        Section::SkillsAndTools => crate::skills::page::<S>(m),
        _ => placeholder(),
    }
}

/// A page that is not built yet.
fn placeholder() -> El {
    let p = tokens::palette();
    col().w_full().h_full().center().child(
        text(strings::SECTION_PLACEHOLDER)
            .font(tokens::body())
            .color(tokens::color(p.text_muted)),
    )
}

/// The home page: the title, the folders to start in, "New task".
fn home<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let home = m.state.home();
    let folders = if home.folders.is_empty() {
        text(strings::HOME_FOLDERS_EMPTY)
            .font(tokens::body())
            .color(tokens::color(p.text_faint))
    } else {
        row()
            .key("home-folders")
            .role("group")
            .label(strings::HOME_FOLDERS_CAPTION)
            .flex_wrap()
            .gap(size::GUTTER)
            .children(home.folders.iter().map(|f| chip::<S>(m, f)))
    };
    // The problem of the last try is told only while a task can start (as the
    // GPUI home does): a try that is blocked says why in `blocked` instead.
    let problem = m
        .start_problem
        .filter(|_| home.can_start)
        .map(strings::start_problem_text)
        .map(|words| {
            text(words.clone())
                .key(keys::HOME_PROBLEM)
                .role("status")
                .label(words)
                .font(tokens::caption())
                .color(tokens::color(p.danger))
        });
    let blocked = (!home.can_start).then(|| {
        text(strings::HOME_START_BLOCKED)
            .font(tokens::caption())
            .color(tokens::color(p.text_faint))
    });
    col().w_full().h_full().center().child(
        col()
            .w_full()
            .max_w(size::CONTENT_MAX_WIDTH)
            .gap(size::PADDING)
            .child(
                text(strings::HOME_TITLE)
                    .role("heading")
                    .level(2)
                    .font(tokens::body_medium())
                    .color(tokens::color(p.text_primary)),
            )
            .child(
                text(strings::HOME_SUBTITLE)
                    .font(tokens::body())
                    .color(tokens::color(p.text_muted)),
            )
            .child(
                col()
                    .gap(size::GUTTER)
                    .child(
                        text(strings::HOME_FOLDERS_CAPTION)
                            .font(tokens::caption())
                            .color(tokens::color(p.text_faint)),
                    )
                    .child(folders),
            )
            .child(
                row()
                    .gap(size::GUTTER)
                    .items_center()
                    .child(start::<S>(m, home.can_start))
                    .children(blocked),
            )
            .children(problem),
    )
}

/// A folder to start in: pressing it selects it.
fn chip<S: Host>(m: &Build, folder: &HomeFolder) -> El {
    let p = tokens::palette();
    let id = folder.id;
    el().key(keys::home_folder(id))
        .role("button")
        .label(folder.name.clone())
        .checked(folder.selected)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Page(FocusTarget::HomeFolder(id))))
        .h(size::ROW_HEIGHT)
        .max_w(size::CHIP_MAX_WIDTH)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .border(
            size::HAIRLINE,
            tokens::color(if folder.selected { p.accent } else { p.line }),
        )
        .items_center()
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().dispatch(Action::SelectFolder(Some(id))))
        .child(
            text(folder.name.clone())
                .font(tokens::body())
                .color(tokens::color(p.text_secondary))
                .min_w(0.0)
                .truncate(),
        )
}

/// "New task": a control only while the model says it can start.
fn start<S: Host>(m: &Build, can_start: bool) -> El {
    let p = tokens::palette();
    let button = el()
        .key(keys::HOME_START)
        .role("button")
        .label(strings::HOME_START)
        .h(size::ROW_HEIGHT)
        .px(size::PADDING)
        .radius(size::RADIUS)
        .center();
    let words = |ink| {
        text(strings::HOME_START)
            .font(tokens::body_medium())
            .color(tokens::color(ink))
    };
    if can_start {
        button
            .focusable(true)
            .tab_index(m.tab_index(&Stop::Page(FocusTarget::HomeStart)))
            .fill(tokens::color(p.accent))
            .on_press(|s: &mut S| s.shell_mut().request_start())
            .child(words(p.background))
    } else {
        button
            .disabled(true)
            .fill(tokens::color(p.raised))
            .child(words(p.text_faint))
    }
}
