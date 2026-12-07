//! The bodies the page frame holds for the shell's own states: the home page
//! (board S2, in [`crate::home`]) and a section whose page is not built yet.
//! The pages of the sections (approvals, automations, skills and tools,
//! discussions, settings) are their own modules, written model first; a
//! section whose module is not there yet says so, in the model's words.

use rune::{col, text, El};
use tole_desktop_model::{strings, Section};

use crate::build::Build;
use crate::model::{Host, ShellModel};
use crate::tokens;

/// The body of the section the shell is on.
pub fn body<S: Host>(m: &ShellModel) -> El {
    body_in::<S>(&Build::new(m))
}

/// The body of the section the shell is on, in a build that is already
/// started (the window makes its Tab order once, see [`Build`]).
pub fn body_in<S: Host>(m: &Build) -> El {
    if m.settings.page.is_open() {
        return crate::settings::page::<S>(m);
    }
    if let Some(id) = m.task.shown() {
        return crate::task::view::page::<S>(m, id);
    }
    match m.state.section {
        Section::NewTask => crate::home::home::<S>(m),
        Section::Approvals => crate::approvals::page::<S>(m),
        Section::Automations => crate::automations::page::<S>(m),
        Section::SkillsAndTools => crate::skills::page::<S>(m),
        Section::Discussions => crate::discussions::page::<S>(m),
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
