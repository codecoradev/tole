//! The search field above the list.

use rune::{edit_access, row, text_input, El};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, Section, SidebarStop};

use crate::focus::{self, Stop};
use crate::model::{Host, ShellModel};
use crate::{icons, keys, tokens};

/// A field that narrows the list as the owner types. The text is the model's
/// to keep: it is cleaned and cut by the filter, and the field shows what the
/// filter kept (`ShellModel::search_changed`).
pub fn field<S: Host>(m: &ShellModel) -> El {
    let p = tokens::palette();
    let name = strings::section_label(Section::Search);
    let input = text_input(&m.search, tokens::body())
        .key(keys::SEARCH_INPUT)
        .label(name)
        .single_line()
        .color(tokens::color(p.text_primary))
        .placeholder(name, tokens::color(p.text_faint))
        .tab_index(focus::tab_index(m, &Stop::Sidebar(SidebarStop::Search)))
        .on_edit(edit_access(|s: &mut S| &mut s.shell_mut().search))
        .on_input_change(|s: &mut S, _| s.shell_mut().search_changed())
        .grow(1.0)
        .min_w(0.0);
    row()
        .key(keys::SEARCH)
        .role("search")
        .label(name)
        .w_full()
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .fill(tokens::color(p.raised))
        .child(
            rune::icon(icons::search(), size::ICON)
                .color(tokens::color(p.text_muted))
                .a11y_hidden(),
        )
        .child(input)
}
