//! The strip above the transcript: the tabs of the open tasks (up to three),
//! the button for another, and under them the status row: the model's sentence
//! with its dot, the "Look only" chip, "Open Approvals" while the task waits for
//! an OK, and Stop while a turn can be stopped. Every word, rule and colour is
//! the model's (`StatusRow`, `status_text`, `phase_tone`); this only draws them.

use rune::{col, el, row, text, El, Tx};
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{phase_tone, Phase, TaskStop, TaskView, MAX_OPEN_TASKS};
use tole_desktop_model::tokens::size;
use tole_desktop_model::{Action, Section};

use super::keys;
use super::page::TaskPage;
use crate::build::Build;
use crate::focus::Stop;
use crate::model::Host;
use crate::tokens;

/// One tab: the task's name, pressed to show it, and its close button.
fn tab<S: Host>(m: &Build, page: &TaskPage, at: usize) -> Option<El> {
    let p = tokens::palette();
    let task = page.open().get(at)?;
    let shown = page.shown() == Some(task.id.as_str());
    let title = page
        .tab_title(at)
        .unwrap_or_else(|| words::NEW_TASK_TAB.to_owned());
    let (pick, close) = (task.id.clone(), task.id.clone());
    Some(
        row()
            .h(size::ROW_HEIGHT)
            .max_w(size::TAB_MAX_WIDTH)
            .items_center()
            .radius(size::RADIUS)
            .fill(tokens::color(if shown { p.raised } else { p.panel }))
            .child(
                el().key(keys::tab(at))
                    .role("tab")
                    .label(title.clone())
                    .checked(shown)
                    .focusable(true)
                    .tab_index(m.tab_index(&Stop::Task(TaskStop::Tab(at))))
                    .h(size::ROW_HEIGHT)
                    .shrink()
                    .min_w(0.0)
                    .px(size::GUTTER)
                    .items_center()
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                        s.shell_mut().task.show(&pick);
                        tx.focus_when_shown(keys::composer_input(&pick), false);
                    })
                    .child(
                        text(title.clone())
                            .font(if shown {
                                tokens::body_medium()
                            } else {
                                tokens::body()
                            })
                            .color(tokens::color(if shown {
                                p.text_primary
                            } else {
                                p.text_muted
                            }))
                            .min_w(0.0)
                            .truncate()
                            .a11y_hidden(),
                    ),
            )
            .child(
                el().key(keys::close_tab(at))
                    .role("button")
                    .label(words::close_tab(&title))
                    .focusable(true)
                    .tab_index(m.tab_index(&Stop::Task(TaskStop::CloseTab(at))))
                    .size(size::ROW_HEIGHT - size::GUTTER, size::ROW_HEIGHT)
                    .center()
                    .hover_fill(tokens::color(p.line))
                    .radius(size::RADIUS)
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                        s.shell_mut().task.close(&close);
                        // The task that took its place is written in next.
                        if let Some(next) = s.shell().task.shown() {
                            tx.focus_when_shown(keys::composer_input(next), false);
                        }
                    })
                    .child(
                        text(words::CLOSE_MARK)
                            .font(tokens::body())
                            .color(tokens::color(p.text_muted))
                            .a11y_hidden(),
                    ),
            ),
    )
}

/// The tabs and the button for another task.
fn tabs<S: Host>(m: &Build) -> El {
    let p = tokens::palette();
    let page = &m.task;
    let add = el()
        .key(keys::NEW_TAB)
        .role("button")
        .label(words::ADD_TAB)
        .focusable(true)
        .tab_index(m.tab_index(&Stop::Task(TaskStop::NewTab)))
        .size(size::ROW_HEIGHT, size::ROW_HEIGHT)
        .center()
        .radius(size::RADIUS)
        .hover_fill(tokens::color(p.raised))
        .on_press(|s: &mut S| {
            if s.shell_mut().task.new_task() {
                s.shell_mut().dispatch(Action::NewTask);
            }
        })
        .child(
            text(words::ADD_MARK)
                .font(tokens::body())
                .color(tokens::color(p.text_muted))
                .a11y_hidden(),
        );
    let mut strip = row()
        .key(keys::STRIP)
        .role("tablist")
        .label(words::TABLIST)
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .children((0..page.open().len()).filter_map(|at| tab::<S>(m, page, at)))
        .child(add);
    if page.full() {
        strip = strip.child(
            text(words::too_many_tasks(MAX_OPEN_TASKS))
                .key(keys::FULL)
                .role("status")
                .font(tokens::small())
                .color(tokens::color(p.text_faint))
                .min_w(0.0)
                .truncate(),
        );
    }
    strip
}

/// The status row: the sentence with its dot, "Open Approvals" while it waits,
/// the "Look only" chip and Stop.
fn status<S: Host>(m: &Build, id: &str, view: &TaskView) -> El {
    let p = tokens::palette();
    let row_of = &view.status;
    let sentence = words::status_text(row_of);
    let mut line = row()
        .key(keys::STATUS)
        .role("status")
        .label(sentence.clone())
        .w_full()
        .gap(size::GUTTER)
        .items_center()
        .child(
            el().a11y_hidden()
                .size(size::DOT, size::DOT)
                .radius(size::DOT)
                .fill(tokens::tone(phase_tone(row_of))),
        )
        .child(
            text(sentence)
                .font(tokens::body())
                .color(tokens::color(p.text_secondary))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .a11y_hidden(),
        );
    if row_of.phase == Phase::WaitingApproval {
        line = line.child(
            el().key(keys::OPEN_APPROVALS)
                .role("button")
                .label(words::OPEN_APPROVALS)
                .focusable(true)
                .tab_index(m.tab_index(&Stop::Task(TaskStop::OpenApprovals)))
                .h(size::ROW_HEIGHT)
                .px(size::GUTTER)
                .items_center()
                .on_press(|s: &mut S| {
                    s.shell_mut()
                        .dispatch(Action::SelectSection(Section::Approvals));
                })
                .child(
                    text(words::OPEN_APPROVALS)
                        .font(tokens::body())
                        .color(tokens::color(p.accent))
                        .a11y_hidden(),
                ),
        );
    }
    let chip = words::look_only_chip(row_of.look_only);
    line = line.child(
        el().key(keys::CHIP)
            .role("status")
            .label(chip)
            .h(size::ROW_HEIGHT - size::GUTTER)
            .px(size::GUTTER)
            .items_center()
            .radius(size::ROW_HEIGHT)
            .border(size::HAIRLINE, tokens::color(p.line))
            .child(
                text(chip)
                    .font(tokens::small())
                    .color(tokens::color(p.text_muted))
                    .nowrap()
                    .a11y_hidden(),
            ),
    );
    if row_of.can_stop {
        let task = id.to_owned();
        line = line.child(
            el().key(keys::STOP)
                .role("button")
                .label(words::STOP_LABEL)
                .focusable(true)
                .tab_index(m.tab_index(&Stop::Task(TaskStop::Stop)))
                .h(size::ROW_HEIGHT)
                .px(size::PADDING)
                .items_center()
                .radius(size::RADIUS)
                .border(size::HAIRLINE, tokens::color(p.line))
                .hover_fill(tokens::color(p.raised))
                .on_press(move |s: &mut S| s.shell_mut().task.stop(&task))
                .child(
                    text(words::STOP_LABEL)
                        .font(tokens::body())
                        .color(tokens::color(p.text_primary))
                        .a11y_hidden(),
                ),
        );
    }
    line
}

/// The tabs and the status row of task `id`, under one line.
pub fn strip<S: Host>(m: &Build, id: &str, view: &TaskView) -> El {
    let p = tokens::palette();
    col()
        .w_full()
        .gap(size::GUTTER)
        .px(size::PADDING)
        .py(size::GUTTER)
        .border_sides([0.0, 0.0, size::HAIRLINE, 0.0], tokens::color(p.line))
        .child(tabs::<S>(m))
        .child(status::<S>(m, id, view))
}
