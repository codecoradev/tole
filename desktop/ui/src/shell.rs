//! The window: the rail, the sidebar (while the model says it is shown) and
//! the page frame side by side.

use rune::{row, El};

use crate::model::{Host, ShellModel};
use crate::{frame, pages, rail, sidebar, tokens};

/// The shell with the page the model's section picks.
pub fn shell<S: Host>(m: &ShellModel) -> El {
    with_body::<S>(m, pages::body::<S>(m))
}

/// The shell around `body`, for a host whose page is not one of the shell's own
/// (the harness's transcript).
pub fn with_body<S: Host>(m: &ShellModel, body: El) -> El {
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
