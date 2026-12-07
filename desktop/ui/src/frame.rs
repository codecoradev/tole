//! The page frame: the column right of the rail and the sidebar. It holds the
//! header, the notice while there is one, the page and the status line. The
//! page's heading is the section's name (the owner's decision of 2026-12-03).
//! The window around it (rail, sidebar) is composed by `shell`.

use rune::{col, el, El};

use crate::build::Build;
use crate::model::{Host, ShellModel};
use crate::{header, keys, moment, notice, pages, status, tokens};

/// The header and the body of the page, as the model's section picks it.
pub fn page<S: Host>(m: &ShellModel) -> El {
    let b = Build::new(m);
    page_with::<S>(&b, pages::body_in::<S>(&b))
}

/// The header and `body`, for a host whose page is not one of the shell's own
/// (the harness's transcript).
pub fn page_with<S: Host>(m: &Build, body: El) -> El {
    let p = tokens::palette();
    let title = m.breadcrumb().pop().unwrap_or_default();
    col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .fill(tokens::color(p.panel))
        .child(header::header::<S>(m))
        .children(notice::line::<S>(m))
        .children(moment::card::card::<S>(m))
        .child(
            el().key(keys::MAIN)
                .role("main")
                .label(title)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body),
        )
        .child(status::line(m))
}
