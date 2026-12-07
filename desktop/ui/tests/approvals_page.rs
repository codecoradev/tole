//! The Approvals page (board S5) through the accessibility tree: the list, its
//! tabs and counts, what it says when it does not know, and the clock.
//!
//! Every word is compared with the model's own (`Standing`, `ApprovalsState`,
//! `strings`), scene by scene.

mod approvals_common;
mod common;

use approvals_common::{has, open, redraw};
use common::{press, App, Tree};
use rune::accesskit::{Role, Toggled};
use rune::Runtime;
use tole_desktop_model::approvals::{strings, Outcome, Tab};
use tole_desktop_model::{strings as shell_strings, Badge, Section};
use tole_rune_ui::approvals::{keys, row_words};
use tole_rune_ui::scenes;

fn names() -> Vec<&'static str> {
    scenes::all()
        .into_iter()
        .map(|s| s.name)
        .filter(|n| n.starts_with("approvals-"))
        .collect()
}

fn words(rt: &Runtime<App>) -> Vec<String> {
    Tree::of(rt).words()
}

/// Whether some word holds `text` (a line the page joins to another).
fn mentions(rt: &Runtime<App>, text: &str) -> bool {
    words(rt).iter().any(|w| w.contains(text))
}

#[test]
fn the_page_is_what_the_model_says_in_every_approvals_scene() {
    let names = names();
    assert!(names.len() >= 25, "the scenes of the page and of the card");
    for name in names {
        let rt = open(name);
        let m = &rt.state.shell;
        let tree = Tree::of(&rt);
        let st = m.approvals.standing();
        assert!(tree.key(keys::PAGE).is_some(), "{name}: no page");
        let main = tree.key("main").expect("the main area");
        assert_eq!(tree.name(main).as_deref(), Some("Approvals"), "{name}");
        // The bar.
        assert!(has(&rt, &st.top_line()), "{name}: {}", st.top_line());
        // The tabs, named by the model, the shown one on.
        for tab in [Tab::Waiting, Tab::Decided] {
            let node = tree.key(keys::tab(tab)).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(node.role(), Role::Tab);
            assert_eq!(tree.name(node), Some(st.tab_label(tab)), "{name}");
            assert_eq!(
                node.toggled() == Some(Toggled::True),
                m.approvals.tab() == tab,
                "{name}"
            );
        }
        // The rows of the shown tab, one sentence each, in the model's order.
        let tab = m.approvals.tab();
        let rows = m.approvals.queue.rows(tab, m.now_ms);
        let drawn: Vec<String> = tree
            .walk()
            .into_iter()
            .filter(|n| {
                n.author_id()
                    .is_some_and(|k| k.starts_with("approvals-row-"))
            })
            .filter_map(|n| tree.name(n))
            .collect();
        let want: Vec<String> = rows.iter().map(|r| row_words(r).join(", ")).collect();
        assert_eq!(drawn, want, "{name}");
        // An empty list says why, in the model's words, and only then.
        assert_eq!(tree.key(keys::EMPTY).is_some(), rows.is_empty(), "{name}");
        if rows.is_empty() {
            assert!(has(&rt, st.empty_text(tab)), "{name}");
        }
        // The lines about what cannot be trusted.
        for line in st.notices(rows.len()) {
            assert!(has(&rt, &line), "{name}: {line}");
        }
    }
}

#[test]
fn the_rails_count_is_the_queues_in_every_approvals_scene() {
    for name in names() {
        let rt = open(name);
        let m = &rt.state.shell;
        assert_eq!(
            m.state.approvals_pending,
            m.approvals.queue.waiting_badge(),
            "{name}"
        );
        let tile = Tree::of(&rt);
        let tile = tile
            .key(&tole_rune_ui::keys::section(Section::Approvals))
            .unwrap();
        assert_eq!(
            tile.description().map(str::to_owned),
            m.state.badge_text(Section::Approvals),
            "{name}"
        );
    }
}

#[test]
fn a_list_that_is_not_known_is_never_nothing_and_never_a_zero() {
    let rt = open("approvals-page-unknown");
    let m = &rt.state.shell;
    assert_eq!(m.approvals.queue.waiting_badge(), Badge::Unknown);
    assert!(has(&rt, strings::CHECKING));
    // The top line says it is checking, never that nothing waits.
    assert!(mentions(&rt, strings::CHECKING_WAITING));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::tab(Tab::Waiting)).as_deref(),
        Some("Waiting ?")
    );
    for w in words(&rt) {
        assert_ne!(w, "0");
        assert!(!w.contains(strings::NOTHING_WAITING), "{w}");
        assert!(
            w != strings::EMPTY_WAITING && w != strings::EMPTY_DECIDED,
            "{w}"
        );
    }
    // The rail shows the unknown mark, not nothing.
    let rail = tree
        .key(&tole_rune_ui::keys::section(Section::Approvals))
        .unwrap();
    assert_eq!(rail.description(), Some(shell_strings::BADGE_UNKNOWN));
    // The Decided tab does not claim that nothing was decided either.
    let mut rt = rt;
    press(&mut rt, keys::tab(Tab::Decided));
    assert!(has(&rt, strings::CHECKING));
    assert!(!has(&rt, strings::EMPTY_DECIDED));
}

#[test]
fn a_server_that_cannot_be_reached_says_so_instead_of_nothing() {
    let rt = open("approvals-page-unreachable");
    assert!(has(&rt, strings::UNREACHABLE));
    assert!(!has(&rt, strings::EMPTY_WAITING));
    assert!(!has(&rt, strings::CHECKING));
}

#[test]
fn a_list_that_was_read_and_is_empty_says_nothing_is_waiting() {
    let mut rt = open("approvals-page-empty");
    assert!(has(&rt, strings::EMPTY_WAITING));
    assert!(has(
        &rt,
        &format!(
            "{}{}{}",
            strings::NOTHING_WAITING,
            strings::TOP_SEPARATOR,
            strings::EVERY_ANSWER_FINAL
        )
    ));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::tab(Tab::Waiting)).as_deref(),
        Some("Waiting")
    );
    press(&mut rt, keys::tab(Tab::Decided));
    assert!(has(&rt, strings::EMPTY_DECIDED));
    assert!(has(&rt, strings::NO_CARD_DECIDED));
}

#[test]
fn a_list_read_only_in_part_says_what_is_certain_and_that_it_may_be_incomplete() {
    let rt = open("approvals-page-partial");
    let line = strings::top_line(&strings::at_least_waiting(1));
    assert_eq!(rt.state.shell.approvals.standing().top_line(), line);
    assert!(has(&rt, &line));
    assert!(has(&rt, strings::INCOMPLETE_NOTICE));
    assert_eq!(
        Tree::of(&rt).name_of(keys::tab(Tab::Waiting)).as_deref(),
        Some("Waiting ?")
    );
}

#[test]
fn a_row_that_could_not_be_read_and_a_parked_task_are_said_above_the_list() {
    let rt = open("approvals-page-refused");
    assert!(has(&rt, &strings::refused_notice(1)));
    assert_eq!(
        rt.state.shell.approvals.queue.waiting_badge(),
        Badge::Unknown
    );
    let rt = open("approvals-page-parked");
    assert!(has(&rt, strings::PARKED_NOTICE));
    // A notice is a note, with a key per line.
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(&keys::notice(0)).unwrap().role(), Role::Note);
    assert!(tree.key(&keys::notice(1)).is_none());
}

#[test]
fn nothing_picked_says_to_pick_one_and_a_card_appears_when_a_row_is() {
    let mut rt = open("approvals-page-none-picked");
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::NO_CARD).is_some());
    assert!(has(&rt, strings::NO_CARD));
    assert!(rt.state.shell.approvals.queue.selected().is_none());
    press(&mut rt, &keys::row("apr-4"));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::NO_CARD).is_none());
    assert!(tree.key(&keys::card("apr-4")).is_some());
    assert_eq!(
        tree.key(&keys::row("apr-4")).unwrap().toggled(),
        Some(Toggled::True)
    );
    assert_ne!(
        tree.key(&keys::row("apr-1")).unwrap().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(rt.state.shell.approvals.queue.selected(), Some("apr-4"));
}

#[test]
fn the_decided_tab_lists_how_each_request_ended() {
    let mut rt = open("approvals-page-three-waiting");
    press(&mut rt, keys::tab(Tab::Decided));
    // Nothing was decided in this scene, and the list is known.
    assert!(has(&rt, strings::EMPTY_DECIDED));
    let mut rt = open("approvals-page-decided");
    let tree = Tree::of(&rt);
    let rows: Vec<String> = tree
        .walk()
        .into_iter()
        .filter(|n| {
            n.author_id()
                .is_some_and(|k| k.starts_with("approvals-row-"))
        })
        .filter_map(|n| tree.name(n))
        .collect();
    assert_eq!(rows.len(), 3);
    for label in ["Allowed", "Not allowed", "Expired"] {
        assert!(rows.iter().any(|r| r.contains(label)), "{label}: {rows:?}");
    }
    // Back to Waiting: the waiting rows and their time left.
    press(&mut rt, keys::tab(Tab::Waiting));
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::row("apr-1")).is_some());
    assert!(tree.key(&keys::row("apr-8")).is_none());
}

#[test]
fn the_countdown_is_the_models_and_follows_the_hosts_clock() {
    let mut rt = open("approvals-page-one-waiting");
    // Made 60 s before the clock, with 900 s to wait: 14 minutes are left.
    assert!(has(&rt, &strings::waits_line(840)));
    let key = keys::row("apr-1");
    let before = Tree::of(&rt).name_of(&key).unwrap();
    assert!(before.ends_with(&strings::left_short(840)), "{before}");
    let now = rt.state.shell.now_ms;
    rt.state.shell.approvals_tick(now + 120_000);
    redraw(&mut rt);
    assert!(has(&rt, &strings::waits_line(720)));
    let after = Tree::of(&rt).name_of(&key).unwrap();
    assert!(after.ends_with(&strings::left_short(720)), "{after}");
    assert_ne!(before, after);
    // The count goes on, second by second, at the end.
    rt.state.shell.approvals_tick(now + 825_000);
    redraw(&mut rt);
    assert!(has(&rt, &strings::waits_line(15)));
    let last = Tree::of(&rt).name_of(&key).unwrap();
    assert!(last.ends_with(&strings::left_short(15)), "{last}");
}

#[test]
fn when_the_900_seconds_run_out_the_request_leaves_waiting_as_expired() {
    let mut rt = open("approvals-page-one-waiting");
    assert_eq!(
        rt.state.shell.approvals.queue.waiting_badge(),
        Badge::Count(1)
    );
    let tile = |rt: &Runtime<App>| {
        Tree::of(rt)
            .key(&tole_rune_ui::keys::section(Section::Approvals))
            .unwrap()
            .description()
            .map(str::to_owned)
    };
    assert_eq!(tile(&rt).as_deref(), Some("1"));
    let now = rt.state.shell.now_ms;
    rt.state.shell.approvals_tick(now + 901_000);
    redraw(&mut rt);
    assert_eq!(
        rt.state.shell.approvals.queue.waiting_badge(),
        Badge::Count(0)
    );
    assert_eq!(tile(&rt), None, "no count at zero");
    assert!(has(&rt, strings::EMPTY_WAITING));
    press(&mut rt, keys::tab(Tab::Decided));
    let name = Tree::of(&rt).name_of(&keys::row("apr-1")).unwrap();
    assert!(
        name.ends_with(strings::outcome_label(Outcome::Expired)),
        "{name}"
    );
    assert!(has(&rt, strings::EXPIRED_NOTE));
}

#[test]
fn a_request_whose_time_is_up_but_still_listed_offers_no_answer() {
    let rt = open("approvals-page-expired-listed");
    let tree = Tree::of(&rt);
    let row = tree.name_of(&keys::row("apr-1")).unwrap();
    assert!(row.ends_with(&strings::left_short(0)), "{row}");
    assert!(has(&rt, strings::EXPIRED_NOTE));
    assert!(!tree.walk().iter().any(|n| n
        .author_id()
        .is_some_and(|k| k.starts_with("approvals-answer-"))));
}

#[test]
fn a_waiting_row_that_is_outside_the_folder_says_so_in_its_name_and_in_a_chip() {
    let rt = open("approvals-page-three-waiting");
    let tree = Tree::of(&rt);
    let name = tree.name_of(&keys::row("apr-5")).unwrap();
    assert!(
        name.starts_with("Create a file (outside the folder)"),
        "{name}"
    );
    // The chip is decoration for the tree (the name says it): hidden from it,
    // but drawn, inside the row, with room of its own.
    assert!(!tree.words().iter().any(|w| w == strings::LIST_OUTSIDE_CHIP));
    let drawn = rt.elements();
    let row = drawn
        .iter()
        .find(|e| e.key.as_deref() == Some(keys::row("apr-5").as_str()))
        .expect("the row is drawn")
        .rect;
    let chip = drawn
        .iter()
        .find(|e| e.text.as_deref() == Some(strings::LIST_OUTSIDE_CHIP))
        .expect("the chip is drawn")
        .rect;
    assert!(chip[2] > 0.0 && chip[3] > 0.0, "{chip:?}");
    assert!(
        chip[0] >= row[0] && chip[0] + chip[2] <= row[0] + row[2] + 0.5,
        "inside the row: {chip:?} in {row:?}"
    );
    let m = &rt.state.shell;
    let rows = m.approvals.queue.rows(Tab::Waiting, m.now_ms);
    assert!(
        rows.iter()
            .find(|r| r.id == "apr-5")
            .unwrap()
            .outside_folder
    );
}

#[test]
fn a_helper_row_says_where_it_came_from() {
    let mut rt = open("approvals-page-decided");
    let name = Tree::of(&rt).name_of(&keys::row("dap-10")).unwrap();
    assert!(name.contains(&strings::from_helper("")), "{name}");
    press(&mut rt, &keys::row("dap-10"));
    assert!(has(&rt, &strings::from_helper("researcher")));
}

#[test]
fn nothing_is_a_third_answer_on_the_page() {
    for name in names() {
        let rt = open(name);
        let tree = Tree::of(&rt);
        let answers = tree
            .walk()
            .into_iter()
            .filter(|n| {
                n.author_id()
                    .is_some_and(|k| k.starts_with("approvals-answer-"))
            })
            .count();
        assert!(answers == 0 || answers == 2, "{name}: {answers} answers");
    }
}

#[test]
fn the_folder_scope_is_heard_once_from_the_list_landmark() {
    for name in ["approvals-page-three-waiting", "approvals-page-empty"] {
        let rt = open(name);
        let tree = Tree::of(&rt);
        let list = tree.key(keys::LIST).expect("the list landmark");
        assert_eq!(list.role(), Role::Region);
        assert_eq!(
            tree.name(list).as_deref(),
            Some(strings::ALL_FOLDERS),
            "{name}"
        );
        // Nothing else in the tree repeats the words: the visible copy of
        // them is hidden from it.
        let heard = tree
            .words()
            .iter()
            .filter(|w| w.as_str() == strings::ALL_FOLDERS)
            .count();
        assert_eq!(heard, 1, "{name}: heard {heard} times");
        // ... and it is still drawn for the eye.
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(strings::ALL_FOLDERS)),
            "{name}"
        );
    }
}
