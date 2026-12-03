//! One group of the list: a header and, unless it is folded, its rows.

use rune::{col, el, icon, row, text, El};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{strings, SidebarStop, TaskGroup, TaskGroupAction, TaskGroupKey};

use super::task_row;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::{Host, ShellModel};
use crate::{icons, keys, tokens};

/// The name of a group: a folder's own name, and for the quick chats the
/// model's one word for them (the row chip's; the string table has no plural).
fn name(m: &ShellModel, key: TaskGroupKey) -> String {
    match key {
        TaskGroupKey::Folder(id) => m
            .state
            .folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.name.clone())
            .unwrap_or_default(),
        TaskGroupKey::QuickChats => strings::SIDEBAR_CHIP_QUICK_CHAT.to_owned(),
    }
}

fn collapsed(m: &ShellModel, key: TaskGroupKey) -> bool {
    matches!(key, TaskGroupKey::Folder(id) if m.prefs.is_collapsed(id))
}

/// The group: its header, then its rows.
pub fn group<S: Host>(m: &Build, group: &TaskGroup) -> El {
    let folded = collapsed(m, group.key);
    let title = name(m, group.key);
    let mut rows = col().w_full().gap(size::ROW_GAP);
    if !folded {
        rows = rows.children(group.rows.iter().map(|t| task_row::view::<S>(m, t)));
    }
    col()
        .role("group")
        .label(match group.count() {
            0 => title.clone(),
            n => format!("{title}, {n}"),
        })
        .w_full()
        .gap(size::ROW_GAP)
        .child(header::<S>(m, group, &title, folded))
        .child(rows)
}

/// The header. A folder's is a button that folds the group, with the action
/// the model lists next to it, "New task" in that folder. The quick chats'
/// is a heading: the model lists it as a Tab stop (`SidebarView::stops`, and
/// `TaskGroup::actions` offers it "Collapse"), but `ViewPrefs` folds a
/// `FolderId` only, so there is nothing to press. The stop stays, because Tab
/// must follow the model's order, and it is announced as a heading, not as a
/// button or as an expanded group that does nothing.
fn header<S: Host>(m: &Build, group: &TaskGroup, title: &str, folded: bool) -> El {
    let p = tokens::palette();
    let key = group.key;
    let mut line = row().w_full().items_center().gap(size::GUTTER / 2.0);
    let mut fold = row()
        .key(keys::group(key))
        .label(title.to_owned())
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Sidebar(SidebarStop::Group(key))))
        .grow(1.0)
        .min_w(0.0)
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS);
    // Only a folder folds, so only a folder looks like it does: the chevron
    // and the hover fill belong to the control that answers a press.
    if let TaskGroupKey::Folder(_) = key {
        fold = fold.hover_fill(tokens::color(p.raised)).child(
            icon(icons::disclosure(!folded), size::ICON)
                .color(tokens::color(p.text_muted))
                .a11y_hidden(),
        );
    }
    fold = fold.child(
        text(title.to_owned())
            .font(tokens::body_medium())
            .color(tokens::color(p.text_secondary))
            .grow(1.0)
            .min_w(0.0)
            .truncate()
            .a11y_hidden(),
    );
    if group.count() > 0 {
        let count = group.count().to_string();
        fold = fold.description(count.clone()).child(
            text(count)
                .font(tokens::caption())
                .color(tokens::color(p.text_faint))
                .nowrap()
                .a11y_hidden(),
        );
    }
    fold = if let TaskGroupKey::Folder(id) = key {
        fold.role("button")
            .expanded(!folded)
            .on_press(move |s: &mut S| s.shell_mut().toggle_group(id))
    } else {
        fold.role("heading").level(3)
    };
    line = line.child(fold);
    if let (TaskGroupKey::Folder(id), true) =
        (key, group.actions().contains(&TaskGroupAction::NewTask))
    {
        line = line.child(new_task::<S>(title, id));
    }
    line
}

/// "New task" in a folder. Tab skips it (the model's order has no stop for
/// it); a pointer and a reader's press reach it.
fn new_task<S: Host>(folder: &str, id: tole_desktop_model::FolderId) -> El {
    let p = tokens::palette();
    let label = format!(
        "{}, {folder}",
        strings::sidebar_group_action_label(TaskGroupAction::NewTask)
    );
    el().key(keys::group_new_task(id))
        .role("button")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .tab_index(-1)
        .size(size::ROW_HEIGHT, size::ROW_HEIGHT)
        .radius(size::RADIUS)
        .center()
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().new_task_in(id))
        .child(
            icon(icons::plus(), size::ICON)
                .color(tokens::color(p.text_muted))
                .a11y_hidden(),
        )
}
