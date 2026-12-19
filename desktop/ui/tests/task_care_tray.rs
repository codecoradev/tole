//! The composer's care statement, the image button and the tray of chosen
//! images, through the accessibility tree and the keyboard: care is said, never
//! offered as a menu; the image button is disabled with its reason; a tray the
//! window cannot send holds the message back, says so, and gives the words back
//! when the images are taken out; names and keys are clean.

mod approvals_common;
mod common;
mod task_support;

use approvals_common::scene;
use common::{focus, press, tab, Tree};
use rune::accesskit::Role;
use task_support::*;
use tole_desktop_model::is_hidden_char;
use tole_desktop_model::strings::task as words;
use tole_desktop_model::task::{
    attach_state, AttachError, AttachState, AttachmentId, SendMode, TaskCall, TaskCare, TaskStop,
    MAX_IMAGES,
};
use tole_rune_ui::focus as focus_order;
use tole_rune_ui::task::fixtures::{finished, working};
use tole_rune_ui::task::keys;

fn sends(rt: &mut rune::Runtime<common::App>) -> Vec<TaskCall> {
    rt.state
        .shell
        .task
        .take_calls()
        .into_iter()
        .map(|(_, call)| call)
        .filter(|c| matches!(c, TaskCall::Send(_) | TaskCall::Steer(_)))
        .collect()
}

fn attach(rt: &mut rune::Runtime<common::App>, name: &str, bytes: u64) -> AttachmentId {
    let id = rt
        .state
        .shell
        .task
        .attach(ID, name, bytes)
        .expect("the task is open")
        .expect("the image is taken");
    rt.invalidate();
    common::settle(rt);
    id
}

/// The keys Tab visits, from the first stop round once.
fn tab_keys(rt: &mut rune::Runtime<common::App>) -> Vec<String> {
    let n = focus_order::order(&rt.state.shell).len();
    (0..n + 1)
        .filter_map(|_| {
            tab(rt, false);
            Tree::of(rt).focused_key()
        })
        .collect()
}

#[test]
fn care_is_a_statement_with_its_reason_for_both_cares_and_never_a_stop() {
    for look_only in [false, true] {
        let sim = finished().sim(look_only);
        let mut rt = open(host_shell(&[(ID, &sim)]));
        // A plan-mode task says look only; one the serve has not stated a care
        // for says it does not know (never a guess).
        let care = look_only.then_some(TaskCare::LookOnly);
        assert_eq!(view(&rt, ID).status.care, care);
        let tree = Tree::of(&rt);
        let node = tree.key(keys::CARE).expect("the care is said");
        assert_eq!(tree.name(node).as_deref(), Some(words::care_label(care)));
        assert_eq!(node.description(), Some(words::care_reason(care)));
        // Not a button, a menu or a combo: nothing to open.
        assert!(
            !matches!(
                node.role(),
                Role::Button | Role::ComboBox | Role::Menu | Role::MenuItem
            ),
            "{:?}",
            node.role()
        );
        let visited = tab_keys(&mut rt);
        assert!(!visited.is_empty());
        assert!(!visited.iter().any(|k| k == keys::CARE || k == keys::ATTACH));
    }
    // The cares are different statements, the unknown one included.
    assert_ne!(
        words::care_label(Some(TaskCare::AskFirst)),
        words::care_label(Some(TaskCare::LookOnly))
    );
    assert_ne!(
        words::care_label(None),
        words::care_label(Some(TaskCare::AskFirst))
    );
}

#[test]
fn the_image_button_is_disabled_and_says_why_in_every_state() {
    for (sim, mode) in [
        (finished().sim(false), SendMode::Send),
        (working().sim(false), SendMode::Steer),
    ] {
        let rt = open(host_shell(&[(ID, &sim)]));
        assert_eq!(view(&rt, ID).status.send, mode);
        let tree = Tree::of(&rt);
        let node = tree.key(keys::ATTACH).expect("the button is drawn");
        assert!(node.is_disabled());
        assert_eq!(tree.name(node).as_deref(), Some(words::ATTACH_LABEL));
        let why =
            words::attach_unavailable(attach_state(mode, tole_rune_ui::task::page::IMAGE_ROUTE));
        assert_eq!(node.description(), Some(why));
        assert_eq!(
            attach_state(mode, tole_rune_ui::task::page::IMAGE_ROUTE),
            AttachState::NoRoute
        );
        assert!(tree.key(keys::TRAY).is_none() && tree.key(keys::IMAGES_HELD).is_none());
    }
}

#[test]
fn the_tray_draws_one_chip_per_image_and_a_press_takes_one_out_in_tab_order() {
    let sim = finished().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    let a = attach(&mut rt, "shot.png", 348_160);
    let b = attach(&mut rt, "wide.webp", 1_572_864);
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(keys::TRAY).as_deref(), Some(words::TRAY_LABEL));
    assert_eq!(
        tree.name_of(&keys::image(ID, a)).as_deref(),
        Some("shot.png \u{b7} 340 KB")
    );
    assert_eq!(
        tree.name_of(&keys::image(ID, b)).as_deref(),
        Some("wide.webp \u{b7} 1.5 MB")
    );
    assert_eq!(
        tree.name_of(&keys::remove_image(ID, a)).as_deref(),
        Some("Remove shot.png")
    );
    // The remove buttons come before the box, in the order the images were added.
    let visited = tab_keys(&mut rt);
    let at = |k: String| visited.iter().position(|v| *v == k).expect(&k);
    assert!(at(keys::remove_image(ID, a)) < at(keys::remove_image(ID, b)));
    assert!(at(keys::remove_image(ID, b)) < at(keys::composer_input(ID)));
    // The page's own order is the model's.
    assert_eq!(
        rt.state.shell.task.stops(None, false)[..2],
        [TaskStop::Tab(0), TaskStop::CloseTab(0)]
    );
    assert!(rt
        .state
        .shell
        .task
        .stops(None, false)
        .contains(&TaskStop::RemoveImage(a)));
    press(&mut rt, &keys::remove_image(ID, a));
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::image(ID, a)).is_none());
    assert!(tree.key(&keys::image(ID, b)).is_some());
    press(&mut rt, &keys::remove_image(ID, b));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::TRAY).is_none());
    assert!(!rt
        .state
        .shell
        .task
        .stops(None, false)
        .iter()
        .any(|s| matches!(s, TaskStop::RemoveImage(_))));
}

#[test]
fn a_message_waits_while_the_tray_holds_an_image_and_goes_once_it_is_out() {
    let sim = finished().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    focus(&mut rt, &keys::composer_input(ID));
    rt.state.shell.task.take_calls();
    type_text(&mut rt, "What is this?");
    let a = attach(&mut rt, "shot.png", 10);
    let tree = Tree::of(&rt);
    assert!(tree.words().iter().any(|w| w == words::IMAGES_HELD_BACK));
    // Neither Enter nor the button sends; the words stay in the box.
    assert!(tree.key(&keys::send(ID)).is_some_and(|n| n.is_disabled()));
    enter(&mut rt, false);
    assert!(sends(&mut rt).is_empty());
    assert_eq!(page(&rt).composer_text(ID), Some("What is this?"));
    assert!(!rt
        .state
        .shell
        .task
        .stops(None, false)
        .contains(&TaskStop::Send));
    // Out of the tray, the same words go once, and the line goes.
    press(&mut rt, &keys::remove_image(ID, a));
    assert!(Tree::of(&rt).key(keys::IMAGES_HELD).is_none());
    enter(&mut rt, false);
    assert_eq!(sends(&mut rt), vec![TaskCall::Send("What is this?".into())]);
}

#[test]
fn a_hostile_file_name_is_cleaned_and_never_in_a_key() {
    let rt = open(scene("task-tray-hostile"));
    let tree = Tree::of(&rt);
    for w in tree.words() {
        assert!(!w.chars().any(is_hidden_char), "{w:?}");
    }
    let image = keyed(&rt, "task-image-");
    assert_eq!(
        image.len(),
        2, // the chip and its remove button
        "{image:?}"
    );
    for k in &image {
        assert!(
            k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{k:?}"
        );
        assert!(
            !k.contains("evil") && !k.contains("png") && !k.contains("exe"),
            "{k:?}"
        );
    }
    // A refused image changes nothing and says why in the model's words.
    let sim = finished().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    assert_eq!(
        rt.state.shell.task.attach(ID, "notes.txt", 5),
        Some(Err(AttachError::NotAnImage))
    );
    assert_eq!(
        rt.state.shell.task.attach("t-9", "a.png", 5),
        None,
        "a task that is not open takes none"
    );
    for _ in 0..MAX_IMAGES {
        rt.state.shell.task.attach(ID, "a.png", 5).unwrap().unwrap();
    }
    assert_eq!(
        rt.state.shell.task.attach(ID, "a.png", 5),
        Some(Err(AttachError::TooMany))
    );
}

#[test]
fn the_footer_fits_the_box_with_the_tray_and_never_overlaps() {
    let rt = open(scene("task-tray"));
    let [bx, by, bw, bh] = rect(&rt, &keys::composer(ID));
    let inside = |r: [f32; 4]| {
        r[0] >= bx - 0.5
            && r[1] >= by - 0.5
            && r[0] + r[2] <= bx + bw + 0.5
            && r[1] + r[3] <= by + bh + 0.5
    };
    let tray = rect(&rt, keys::TRAY);
    let care = rect(&rt, keys::CARE);
    let attach = rect(&rt, keys::ATTACH);
    for (name, r) in [("tray", tray), ("care", care), ("attach", attach)] {
        assert!(
            inside(r),
            "{name} {r:?} is outside the box {:?}",
            [bx, by, bw, bh]
        );
    }
    // Left to right: the image button, then the care statement; the tray is above.
    assert!(attach[0] + attach[2] <= care[0] + 0.5);
    assert!(tray[1] + tray[3] <= care[1] + 0.5);
    // The held-back line is why the send button is quiet, and it is above too.
    let held = rect(&rt, keys::IMAGES_HELD);
    assert!(held[1] + held[3] <= tray[1] + 0.5 || tray[1] + tray[3] <= held[1] + 0.5);
    // Both chips fit in the width of the box (they wrap rather than overflow).
    for k in keyed(&rt, "task-image-t-1-") {
        assert!(inside(rect(&rt, &k)), "{k}");
    }
}
