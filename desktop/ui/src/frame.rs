//! The page frame: the column right of the rail and the sidebar. It holds the
//! header, then the page, whose heading is the section's name (the owner's
//! decision of 2026-12-03). The window around it (rail, sidebar, status line)
//! is composed by `shell`.

use rune::{col, el, El};

use crate::model::{Host, ShellModel};
use crate::{header, keys, pages, tokens};

/// The header and the body of the page, as the model's section picks it.
pub fn page<S: Host>(m: &ShellModel) -> El {
    page_with::<S>(m, pages::body::<S>(m))
}

/// The header and `body`, for a host whose page is not one of the shell's own
/// (the harness's transcript).
pub fn page_with<S: Host>(m: &ShellModel, body: El) -> El {
    let p = tokens::palette();
    let title = m.state.breadcrumb().pop().unwrap_or_default();
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .fill(tokens::color(p.panel))
        .child(header::header::<S>(m))
        .child(
            el().key(keys::MAIN)
                .role("main")
                .label(title)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body),
        )
}
