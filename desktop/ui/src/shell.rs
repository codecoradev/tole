//! The window: the rail, the sidebar (while the model says it is shown) and
//! the page frame side by side.

use rune::{row, El};

use crate::build::Build;
use crate::model::{Host, ShellModel};
use crate::{frame, pages, rail, sidebar, tokens};

/// The shell with the page the model's section picks.
pub fn shell<S: Host>(m: &ShellModel) -> El {
    let b = Build::new(m);
    compose::<S>(&b, pages::body_in::<S>(&b))
}

/// The shell around `body`, for a host whose page is not one of the shell's own
/// (the harness's transcript).
pub fn with_body<S: Host>(m: &ShellModel, body: El) -> El {
    compose::<S>(&Build::new(m), body)
}

/// The window of one build: every view reads its Tab index from `m`.
fn compose<S: Host>(m: &Build, body: El) -> El {
    let p = tokens::palette();
    let mut window = row()
        .w_full()
        .h_full()
        .fill(tokens::color(p.background))
        .child(rail::rail::<S>(m));
    if m.state.sidebar_visible() {
        window = window.child(sidebar::sidebar::<S>(m));
    }
    window.child(frame::page_with::<S>(m, body))
}
