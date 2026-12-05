//! The Automations page (board S6) through the accessibility tree: the table
//! and its switches, what a list that was not read says, the notices, the
//! history and the link to Approvals, and what each press hands to the app.
//! Every word compared here is the model's own.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::{Role, Toggled};
use tole_desktop_model::strings::automations as words;
use tole_desktop_model::{
    AutomationId, AutomationRow, AutomationsView, Notice, Scheduler, Section, Switch, Target,
};
use tole_rune_ui::automations::{fixtures, keys, row_words, scenes::shell, AutomationsCall};

fn rt_of(view: AutomationsView) -> rune::Runtime<common::App> {
    runtime(shell(view))
}

fn id(s: &str) -> AutomationId {
    AutomationId::new(s)
}

fn rows(rt: &rune::Runtime<common::App>) -> Vec<AutomationRow> {
    rt.state.shell.automations.page.rows.clone()
}

fn texts(tree: &Tree) -> Vec<String> {
    tree.words()
}

fn says(tree: &Tree, line: &str) -> bool {
    texts(tree).iter().any(|w| w == line)
}

#[test]
fn the_table_has_a_line_for_each_job_named_by_one_sentence_and_a_switch_of_its_own() {
    let rt = rt_of(fixtures::read(fixtures::jobs()));
    let tree = Tree::of(&rt);
    let table = tree.key(keys::TABLE).expect("the table");
    assert_eq!(table.role(), Role::Table);
    let rows = rows(&rt);
    assert_eq!(rows.len(), 4);
    for (at, row) in rows.iter().enumerate() {
        let pick = tree.key(&keys::row(at)).expect("the row's button");
        assert_eq!(pick.role(), Role::Button);
        assert_eq!(tree.name(pick), Some(row_words(row).join(", ")));
        assert_eq!(tree.key(&keys::line(at)).unwrap().role(), Role::Row);
        let switch = tree.key(&keys::switch(at)).expect("the row's switch");
        assert_eq!(switch.role(), Role::Switch);
        assert_eq!(tree.name(switch).as_deref(), Some(row.name.as_str()));
        let want = if row.switch == Switch::On {
            Toggled::True
        } else {
            Toggled::False
        };
        assert_eq!(switch.toggled(), Some(want), "{}", row.name);
    }
    // The sentence is the model's cells, in the order they stand in the row.
    let first = tree.name_of(&keys::row(0)).unwrap();
    assert!(first.starts_with("Nightly report, Every night at 02:00 (UTC)"));
    assert!(first.ends_with("Passed"), "{first}");
}

#[test]
fn the_column_titles_are_the_models_and_each_is_a_column_header() {
    let rt = rt_of(fixtures::read(fixtures::jobs()));
    let tree = Tree::of(&rt);
    let titles: Vec<String> = tree
        .with_role(Role::ColumnHeader)
        .into_iter()
        .filter_map(|n| tree.name(n))
        .collect();
    assert_eq!(titles, words::COLUMN_NAMES);
}

#[test]
fn the_page_says_what_it_is_for_and_the_count_is_the_models_top_line() {
    let rt = rt_of(fixtures::read(fixtures::jobs()));
    let tree = Tree::of(&rt);
    assert!(says(&tree, words::TITLE) && says(&tree, words::SUBTITLE));
    let top = rt.state.shell.automations.standing().top_line();
    assert_eq!(top.as_deref(), Some("2 on, 2 paused"));
    assert_eq!(tree.name_of(keys::COUNT), top);
    // The rail's count is the number that are on.
    assert_eq!(rt.state.shell.state.badge(Section::Automations), Some(2));
}

#[test]
fn a_list_that_was_not_read_is_never_an_empty_one_and_has_no_count() {
    let rt = rt_of(AutomationsView::default());
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::TABLE).is_none());
    assert_eq!(
        tree.name_of(keys::STAND_IN).as_deref(),
        Some(words::CHECKING)
    );
    assert!(!says(&tree, words::EMPTY));
    assert!(
        tree.key(keys::COUNT).is_none(),
        "no count of a list nobody read"
    );
    assert!(
        tree.key(keys::SCHEDULER).is_none(),
        "nothing is said about the scheduler"
    );
    assert!(rt.state.shell.state.badge_unknown(Section::Automations));
}

#[test]
fn an_empty_list_that_was_read_says_so_and_has_a_count_and_a_scheduler_note() {
    let rt = rt_of(fixtures::read(Vec::new()));
    let tree = Tree::of(&rt);
    assert_eq!(tree.name_of(keys::STAND_IN).as_deref(), Some(words::EMPTY));
    assert!(tree.key(keys::TABLE).is_none());
    assert_eq!(tree.name_of(keys::COUNT).as_deref(), Some("0 on, 0 paused"));
    assert!(tree.key(keys::SCHEDULER).is_some());
}

#[test]
fn a_first_read_that_failed_says_so_with_the_servers_words_and_no_count() {
    let rt = rt_of(fixtures::failed());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::STAND_IN).as_deref(),
        Some(words::LOAD_FAILED)
    );
    assert_eq!(
        tree.key(keys::STAND_IN)
            .and_then(|n| n.description().map(str::to_owned))
            .as_deref(),
        Some("connection refused"),
        "the reason is read after the name"
    );
    assert!(tree.key(keys::COUNT).is_none());
    assert!(tree.key(keys::SCHEDULER).is_none());
    assert!(!says(&tree, words::EMPTY));
}

#[test]
fn a_list_that_may_be_out_of_date_keeps_its_rows_and_says_so_without_a_count() {
    let rt = rt_of(fixtures::stale());
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::TABLE).is_some());
    assert_eq!(
        tree.name_of(&keys::notice(0)).as_deref(),
        Some(words::OUT_OF_DATE)
    );
    assert!(tree.key(keys::COUNT).is_none());
    assert!(
        tree.key(keys::SCHEDULER).is_none(),
        "the scheduler is not assumed"
    );
}

#[test]
fn jobs_the_table_has_no_room_for_are_counted_and_make_the_count_unknown() {
    let rt = rt_of(fixtures::left_out());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(&keys::notice(0)).as_deref(),
        Some(words::more_not_shown(3).as_str())
    );
    assert!(tree.key(keys::COUNT).is_none());
    assert!(rt.state.shell.state.badge_unknown(Section::Automations));
}

#[test]
fn the_scheduler_note_is_the_models_and_a_remote_serve_says_that_computer() {
    let mut m = shell(fixtures::read(fixtures::jobs()));
    let rt = runtime(m.clone());
    let want = words::scheduler_note(&Scheduler::new(true, Some("serve")), false);
    assert!(says(&Tree::of(&rt), &want));
    m.dispatch(tole_desktop_model::Action::SetConnection(
        tole_desktop_model::Connection {
            target: Target::Remote {
                name: "Office".to_owned(),
            },
            status: tole_desktop_model::ConnectionStatus::Connecting,
        },
    ));
    let rt = runtime(m);
    let remote = words::scheduler_note(&Scheduler::new(true, Some("serve")), true);
    assert!(remote.contains("that computer"));
    assert!(says(&Tree::of(&rt), &remote));

    let rt = rt_of(fixtures::no_scheduler());
    let off = words::scheduler_note(&Scheduler::NotRunning, false);
    assert!(off.contains("do not run"));
    assert!(says(&Tree::of(&rt), &off));
}

#[test]
fn a_press_on_a_row_selects_it_and_hands_its_id_to_the_app_once() {
    let mut rt = rt_of(fixtures::read(fixtures::jobs()));
    assert!(Tree::of(&rt).key(keys::HISTORY).is_none(), "nothing picked");
    press(&mut rt, &keys::row(2));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::Select(id("backups")))
    );
    assert_eq!(rt.state.shell.take_automations_call(), None, "taken once");
    assert_eq!(
        rt.state.shell.automations.page.selected,
        Some(id("backups"))
    );
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.key(&keys::row(2)).unwrap().toggled(),
        Some(Toggled::True)
    );
    assert_ne!(
        tree.key(&keys::row(0)).unwrap().toggled(),
        Some(Toggled::True)
    );
    // The history starts reading: it does not say nothing has run.
    assert_eq!(
        tree.name_of(keys::HISTORY_TEXT).as_deref(),
        Some(words::HISTORY_LOADING)
    );
    assert!(!says(&tree, words::HISTORY_EMPTY));
    assert_eq!(
        tree.name_of(keys::HISTORY),
        Some(words::history_title("Check backups"))
    );
}

#[test]
fn a_press_on_a_switch_asks_for_the_other_state_by_id_and_moves_nothing() {
    let mut rt = rt_of(fixtures::read(fixtures::jobs()));
    press(&mut rt, &keys::switch(0));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::SetEnabled {
            id: id("nightly"),
            enabled: false
        })
    );
    press(&mut rt, &keys::switch(1));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::SetEnabled {
            id: id("cleanup"),
            enabled: true
        })
    );
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.key(&keys::switch(0)).unwrap().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        tree.key(&keys::switch(1)).unwrap().toggled(),
        Some(Toggled::False)
    );
    assert!(
        rt.state.shell.automations.page.selected.is_none(),
        "the switch is not a press on the row"
    );
}

#[test]
fn a_switch_whose_call_is_out_is_busy_and_no_other_switch_asks_meanwhile() {
    let mut rt = rt_of(fixtures::busy());
    let tree = Tree::of(&rt);
    assert!(tree.key(&keys::switch(0)).unwrap().is_busy());
    assert!(!tree.key(&keys::switch(1)).unwrap().is_busy());
    press(&mut rt, &keys::switch(1));
    assert_eq!(rt.state.shell.take_automations_call(), None);
}

#[test]
fn a_refused_switch_is_a_notice_with_the_owners_action_and_a_dismiss_button() {
    let mut rt = rt_of(fixtures::refused());
    let tree = Tree::of(&rt);
    let notice = rt
        .state
        .shell
        .automations
        .page
        .notice
        .clone()
        .expect("a notice");
    assert!(matches!(notice, Notice::NeedsOwnerReview { .. }));
    let text = words::notice_text(&notice);
    assert!(text.contains("tole cron resume"));
    assert_eq!(tree.name_of(&keys::notice(0)), Some(text));
    let dismiss = tree.key(keys::DISMISS).expect("the dismiss button");
    assert_eq!(dismiss.role(), Role::Button);
    assert_eq!(tree.name(dismiss).as_deref(), Some(words::DISMISS));

    press(&mut rt, keys::DISMISS);
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::DismissNotice)
    );
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::DISMISS).is_none() && tree.key(&keys::notice(0)).is_none());
}

#[test]
fn the_job_tole_made_says_who_made_it_and_the_missed_runs_are_in_its_row() {
    let rt = rt_of(fixtures::read(fixtures::jobs()));
    let tree = Tree::of(&rt);
    let made = tree.name_of(&keys::row(3)).unwrap();
    assert!(
        made.contains("Made by Tole. Paused until you turn it on."),
        "{made}"
    );
    assert!(made.contains(words::NEVER_RAN));
    let asking = tree.name_of(&keys::row(2)).unwrap();
    assert!(asking.contains("2 run(s) were missed"), "{asking}");
    assert!(asking.contains("Stopped to ask you"));
    let failed = tree.name_of(&keys::row(1)).unwrap();
    assert!(
        failed.contains("Failed") && failed.contains("Paused"),
        "{failed}"
    );
}

#[test]
fn the_history_lists_each_run_and_only_the_run_that_asked_links_to_approvals() {
    let mut rt = rt_of(fixtures::with_history("nightly", fixtures::runs()));
    let tree = Tree::of(&rt);
    let entries = rt.state.shell.automations.page.history.clone();
    assert_eq!(entries.len(), 3);
    assert_eq!(tree.key(keys::RUNS).unwrap().role(), Role::List);
    for (at, e) in entries.iter().enumerate() {
        assert_eq!(tree.key(&keys::run(at)).unwrap().role(), Role::ListItem);
        assert!(says(&tree, &words::run_line(e)), "{}", words::run_line(e));
        assert_eq!(
            tree.key(&keys::open(at)).is_some(),
            e.approval_link().is_some(),
            "run {at}"
        );
    }
    assert!(says(&tree, "Moved 12 files into folders."));
    assert!(says(&tree, words::OUTPUT_CUT), "the cut run says so");
    let link = tree.key(&keys::open(1)).unwrap();
    assert_eq!(link.role(), Role::Button);
    assert_eq!(
        tree.name(link),
        Some(format!(
            "{}, {}",
            words::OPEN_IN_APPROVALS,
            words::run_time(entries[1].scheduled_for)
        ))
    );

    press(&mut rt, &keys::open(1));
    assert_eq!(
        rt.state.shell.take_automations_call(),
        Some(AutomationsCall::OpenInApprovals("apr-1".to_owned()))
    );
    assert_eq!(rt.state.shell.state.section, Section::Approvals);
}

#[test]
fn a_history_read_in_part_says_what_it_does_not_show_and_what_it_does_not_know() {
    let rt = rt_of(fixtures::partial_history());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(&keys::history_notice(0)).as_deref(),
        Some(words::history_more(5).as_str())
    );
    assert_eq!(
        tree.name_of(&keys::history_notice(1)).as_deref(),
        Some(words::LINKS_UNKNOWN)
    );
    assert!(
        tree.key(&keys::open(0)).is_none(),
        "no link that goes nowhere"
    );
}

#[test]
fn a_history_that_failed_says_so_and_never_that_nothing_has_run() {
    let rt = rt_of(fixtures::history_failed());
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HISTORY_TEXT).as_deref(),
        Some(words::HISTORY_FAILED)
    );
    assert!(!says(&tree, words::HISTORY_EMPTY));
}

#[test]
fn a_history_that_was_read_and_is_empty_says_nothing_has_run() {
    let rt = rt_of(fixtures::with_history("nightly", Vec::new()));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::HISTORY_TEXT).as_deref(),
        Some(words::HISTORY_EMPTY)
    );
}
