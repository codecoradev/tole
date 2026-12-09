//! The home page: the title, the folders to work in, the composer, the problem
//! of the last try and the starter cards.

use rune::{col, el, row, text, El};
use tole_desktop_model::strings::home as words;
use tole_desktop_model::tokens::size;
use tole_desktop_model::{start_button, strings, Action, HomeFolder, HomeStop, StartButton};

use super::{composer, starters};
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::{keys, tokens};

/// The home page.
pub fn home<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let (top, bottom) = tokens::backdrop_gradient();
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
    // What the page tells of the last try is the model's call (`Home::problem`).
    let problem = home
        .problem(m.start_problem)
        .map(strings::start_problem_text)
        .map(|said| {
            text(said.clone())
                .key(keys::HOME_PROBLEM)
                .role("status")
                .label(said)
                .font(tokens::caption())
                .color(tokens::color(p.danger))
        });
    // The note under the button follows the button's own state, so the two
    // cannot disagree (`start_button` is the model's one rule).
    let state = start_button(home.can_start, m.starting());
    let blocked = (state == StartButton::Blocked).then(|| {
        text(strings::HOME_START_BLOCKED)
            .font(tokens::caption())
            .color(tokens::color(p.text_faint))
    });
    let starting = (state == StartButton::Starting).then(|| {
        text(words::STARTING_NOTE)
            .key(keys::HOME_STARTING)
            .role("status")
            .label(words::STARTING_NOTE)
            .font(tokens::caption())
            .color(tokens::color(p.text_muted))
    });
    col().w_full().h_full().center().child(
        col()
            .w_full()
            .max_w(size::PAGE_MAX_WIDTH)
            .gradient(top, bottom)
            .px(size::PADDING)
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
            .child(composer::composer::<S>(m, home.can_start))
            .children(blocked)
            .children(starting)
            .children(problem)
            .children(starters::cards::<S>(m)),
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
        .tab_index(m.tab_index(&Stop::Home(HomeStop::Folder(id))))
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
