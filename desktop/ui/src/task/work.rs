//! The folding "Working" group: a header that says how many steps, and, once
//! open, the steps in plain words with how each stands and a link to the
//! technical details (the tool and its target). A failed step is the danger
//! colour in its dot and in its words, so it is never only a colour.

use rune::{col, el, row, text, El};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{ink, step_look, Step, TaskStop, WorkGroup};
use tole_desktop_model::tokens::{font, size};

use super::keys;
use super::page::TaskPane;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// One step: its dot, what it did and how it stands.
fn step_row(row_at: usize, at: usize, step: &Step) -> El {
    let p = tokens::palette();
    let look = step_look(step.state);
    let state = words::step_state(step.state);
    let label = words::step_label(step);
    row()
        .key(keys::step(row_at, at))
        .role("listitem")
        .label(format!("{label}, {state}"))
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(
            el().key(keys::step_dot(row_at, at))
                .a11y_hidden()
                .size(size::STEP_DOT, size::STEP_DOT)
                .radius(size::STEP_DOT)
                .fill(tokens::color(ink(&p, look.dot))),
        )
        .child(
            text(label)
                .font(tokens::small())
                .color(tokens::color(p.text_secondary))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        )
        .child(
            text(state)
                .key(keys::step_state(row_at, at))
                .font(tokens::small())
                .color(tokens::color(ink(&p, look.state)))
                .nowrap()
                .a11y_hidden(),
        )
}

/// The tool and target of a step, as the technical details show them.
fn technical(row_at: usize, at: usize, step: &Step) -> El {
    let p = tokens::palette();
    text(words::technical_line(step))
        .key(keys::step_tech(row_at, at))
        .font(tokens::small().mono())
        .color(tokens::color(p.text_muted))
        .wrap()
        .min_w(0.0)
        .pl(size::INDENT)
        .selectable(true)
}

/// The group at transcript row `row_at`; `active` while it is going on.
pub fn group<S: Host>(
    m: &Build,
    id: &str,
    pane: &TaskPane,
    row_at: usize,
    group: &WorkGroup,
    active: bool,
) -> El {
    let p = tokens::palette();
    let steps = u32::try_from(group.steps.len()).unwrap_or(u32::MAX);
    let header = words::group_header(steps, active);
    let mark = if group.expanded {
        words::GROUP_OPEN
    } else {
        words::GROUP_FOLDED
    };
    let task = id.to_owned();
    let fold = row()
        .key(keys::group(row_at))
        .role("button")
        .label(header.clone())
        .expanded(group.expanded)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::Group(row_at))))
        .h(size::ROW_HEIGHT)
        .px(size::GUTTER)
        .gap(size::GUTTER)
        .items_center()
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(move |s: &mut S| s.shell_mut().task.toggle_group(&task, row_at))
        .child(
            text(mark)
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .a11y_hidden(),
        )
        .child(
            text(header)
                .font(tokens::small())
                .color(tokens::color(p.text_muted))
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        );
    let mut block = col().w_full().child(fold);
    if !group.expanded {
        return block;
    }
    let open = pane.technical.contains(&row_at);
    let task = id.to_owned();
    let link = if open {
        words::TECH_HIDE
    } else {
        words::TECH_SHOW
    };
    let list = col()
        .key(keys::steps(row_at))
        .role("list")
        .w_full()
        .gap(size::ROW_GAP * 2.0)
        .children(
            group
                .steps
                .iter()
                .enumerate()
                .map(|(at, step)| step_row(row_at, at, step)),
        );
    let mut steps = col()
        .w_full()
        .gap(size::ROW_GAP * 2.0)
        .pl(size::INDENT)
        .pr(size::GUTTER)
        .child(list);
    if open {
        steps = steps.children(
            group
                .steps
                .iter()
                .enumerate()
                .map(|(at, step)| technical(row_at, at, step)),
        );
    }
    steps = steps.child(
        el().key(keys::technical(row_at))
            .role("button")
            .label(link)
            .expanded(open)
            .focusable(true)
            .tab_index(m.tab_index(&Stop::Task(TaskStop::Technical(row_at))))
            .h(font::SMALL * font::LINE + size::GUTTER)
            .items_center()
            .on_press(move |s: &mut S| s.shell_mut().task.toggle_technical(&task, row_at))
            .child(
                text(link)
                    .font(tokens::small())
                    .color(tokens::color(p.accent))
                    .a11y_hidden(),
            ),
    );
    block = block.child(steps);
    block
}
