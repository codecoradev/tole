//! The Discussions page (boards S15 and S14) through the accessibility tree:
//! the list in the model's groups, the new-discussion form and its gate, the
//! report, what a list that was not read says, and what each press hands to
//! the app. Every word compared here is the model's own.

mod common;

use common::{press, runtime, Tree};
use rune::accesskit::{Role, Toggled};
use tole_desktop_model::discussions::{
    ActionKind, ActionSlot, DiscussionsCall, DiscussionsView, Pane, RawRow, StartGate,
};
use tole_desktop_model::strings::discussions as words;
use tole_desktop_model::Section;
use tole_rune_ui::discussions::{fixtures, keys, scenes};

fn says(tree: &Tree, line: &str) -> bool {
    tree.words().iter().any(|w| w == line)
}

fn is_checked(tree: &Tree, key: &str) -> Option<bool> {
    tree.key(key)
        .and_then(|n| n.toggled())
        .map(|t| t == Toggled::True)
}

fn taken(rt: &mut rune::Runtime<common::App>) -> Vec<DiscussionsCall> {
    std::iter::from_fn(|| rt.state.shell.take_discussions_call()).collect()
}

#[test]
fn the_list_is_the_models_groups_each_row_named_by_one_sentence() {
    let rt = runtime(scenes::shell(fixtures::read()));
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(keys::LIST).unwrap().role(), Role::Region);
    assert_eq!(tree.key(keys::ROWS).unwrap().role(), Role::List);
    let list = &rt.state.shell.discussions.page.view.list;
    assert_eq!(list.rows.len(), 4);
    // Needs you, running, then finished: the model's group order.
    let order = ["which-layout", "pick-tool", "sort-photos", "tone-email"];
    let mut at = 0;
    for group in tole_desktop_model::discussions::Group::ALL {
        for r in list.rows_in(group) {
            assert_eq!(r.id.as_str(), order[at], "drawn in group order");
            let node = tree.key(&keys::row(at)).expect("the row's button");
            assert_eq!(node.role(), Role::Button);
            assert_eq!(tree.name(node), Some(words::row_label(r)));
            at += 1;
        }
    }
    let headings: Vec<_> = (0..4)
        .filter_map(|i| tree.name_of(&keys::group(i)))
        .collect();
    assert_eq!(headings, ["Needs you", "Running", "Finished"]);
    assert!(says(&tree, words::FOOTNOTE));
    assert_eq!(rt.state.shell.state.badge(Section::Discussions), Some(1));
}

#[test]
fn a_list_that_was_not_read_is_never_an_empty_one_and_has_no_count() {
    let rt = runtime(scenes::shell(DiscussionsView::default()));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::LIST_STATUS).as_deref(),
        Some(words::LIST_READING)
    );
    assert!(!says(&tree, words::LIST_EMPTY));
    assert!(tree.key(keys::ROWS).is_none());
    assert!(rt.state.shell.state.badge_unknown(Section::Discussions));
}

#[test]
fn an_empty_list_that_was_read_says_so_and_a_failed_one_says_why() {
    let all = tole_rune_ui::scenes::all();
    let model = |name: &str| all.iter().find(|s| s.name == name).unwrap().model.clone();
    let rt = runtime(model("discussions-empty"));
    assert_eq!(
        Tree::of(&rt).name_of(keys::LIST_STATUS).as_deref(),
        Some(words::LIST_EMPTY)
    );
    let rt = runtime(model("discussions-failed"));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::LIST_STATUS).as_deref(),
        Some(words::LIST_FAILED)
    );
    assert_eq!(
        tree.key(keys::LIST_STATUS).unwrap().description(),
        Some(fixtures::NO_ANSWER)
    );
    let rt = runtime(model("discussions-stale"));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::ROWS).is_some(), "the old rows stay");
    assert!(says(&tree, words::LIST_OUT_OF_DATE));
}

#[test]
fn pressing_a_row_opens_its_report_and_hands_over_the_exact_id_once() {
    let mut rt = runtime(scenes::shell(fixtures::read()));
    press(&mut rt, &keys::row(0));
    assert_eq!(
        rt.state.shell.discussions.page.pane,
        Pane::Report(fixtures::id("which-layout"))
    );
    assert_eq!(
        taken(&mut rt),
        vec![DiscussionsCall::Select(Some(fixtures::id("which-layout")))]
    );
    assert!(taken(&mut rt).is_empty(), "taken once");
    let tree = Tree::of(&rt);
    assert_eq!(is_checked(&tree, &keys::row(0)), Some(true));
    assert_eq!(is_checked(&tree, &keys::row(1)), Some(false));
}

#[test]
fn refresh_and_new_are_controls_and_one_press_is_one_call() {
    let mut rt = runtime(scenes::shell(fixtures::read()));
    press(&mut rt, keys::REFRESH);
    press(&mut rt, keys::NEW);
    assert_eq!(rt.state.shell.discussions.page.pane, Pane::New);
    assert_eq!(taken(&mut rt), vec![DiscussionsCall::Refresh]);
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::FORM).is_some());
}

#[test]
fn the_form_has_its_fields_choices_and_a_start_that_waits_for_the_cost_check() {
    let rt = runtime(scenes::filling(fixtures::read(), false));
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(keys::FORM).unwrap().role(), Role::Form);
    assert_eq!(
        tree.name_of(keys::QUESTION).as_deref(),
        Some(words::QUESTION_LABEL)
    );
    assert_eq!(
        tree.name_of(keys::CRITERIA).as_deref(),
        Some(words::CRITERIA_LABEL)
    );
    // The two ways to choose: Tole's is not a choice without a proposal.
    assert_eq!(tree.key(&keys::mode(0)).unwrap().role(), Role::RadioButton);
    assert_eq!(is_checked(&tree, &keys::mode(0)), Some(true));
    assert!(tree.key(&keys::mode(1)).unwrap().is_disabled());
    assert!(says(&tree, words::MODE_TOLE_UNAVAILABLE));
    // The helpers, two of them chosen.
    assert_eq!(tree.key(&keys::helper(0)).unwrap().role(), Role::CheckBox);
    assert_eq!(is_checked(&tree, &keys::helper(0)), Some(true));
    assert_eq!(is_checked(&tree, &keys::helper(1)), Some(true));
    assert_eq!(is_checked(&tree, &keys::helper(2)), Some(false));
    // Rounds and the token limit: the defaults are on.
    assert_eq!(is_checked(&tree, &keys::rounds(2)), Some(true));
    assert_eq!(is_checked(&tree, &keys::budget(1)), Some(true));
    // No cost check yet: Start is a quiet label, not a stop, and says why.
    let start = tree.key(keys::START).unwrap();
    assert!(start.is_disabled());
    assert_eq!(
        tree.name_of(keys::START_HINT).as_deref(),
        Some(words::START_FIRST_ESTIMATE)
    );
    assert!(tree.key(keys::ESTIMATE).is_some_and(|n| !n.is_disabled()));
}

#[test]
fn start_is_a_control_only_for_a_form_whose_cost_was_checked_and_sends_once() {
    let mut rt = runtime(scenes::filling(fixtures::read(), true));
    assert_eq!(
        rt.state.shell.discussions.page.start_gate(),
        StartGate::Ready
    );
    let tree = Tree::of(&rt);
    assert!(says(&tree, words::ESTIMATE_TITLE));
    assert!(says(&tree, words::START_FOOT));
    assert!(!tree.key(keys::START).unwrap().is_disabled());
    press(&mut rt, keys::START);
    // The second press finds a button that is no longer a control.
    assert!(
        !rt.accessibility_action(keys::START, rune::accesskit::Action::Click, None),
        "a start on its way takes no second click"
    );
    let calls = taken(&mut rt);
    assert_eq!(calls.len(), 1, "two presses, one send: {calls:?}");
    assert!(matches!(&calls[0], DiscussionsCall::Start(r) if r.id.is_some()));
    // While it is on its way the button is a quiet label.
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::START).unwrap().is_disabled());
    assert_eq!(
        tree.name_of(keys::START).as_deref(),
        Some(words::START_SENDING)
    );
}

#[test]
fn changing_the_form_takes_the_cost_check_and_the_start_away() {
    let mut rt = runtime(scenes::filling(fixtures::read(), true));
    press(&mut rt, &keys::budget(3));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::START).unwrap().is_disabled());
    assert!(says(&tree, words::ESTIMATE_STALE));
    assert_eq!(is_checked(&tree, &keys::budget(3)), Some(true));
    press(&mut rt, &keys::helper(0));
    assert_eq!(is_checked(&Tree::of(&rt), &keys::helper(0)), Some(false));
    assert!(taken(&mut rt).is_empty(), "choosing sends nothing");
}

#[test]
fn a_start_that_did_not_arrive_says_so_and_may_be_pressed_again() {
    let all = tole_rune_ui::scenes::all();
    let scene = all
        .iter()
        .find(|s| s.name == "discussions-new-not-sent")
        .unwrap();
    let tree = Tree::of(&runtime(scene.model.clone()));
    assert!(tree.key(&keys::form_note(0)).is_some(), "a note");
    let line = tree
        .words()
        .into_iter()
        .find(|w| w.starts_with("The discussion did not start."))
        .expect("the start's failure is said");
    assert!(line.contains("safe"), "{line}");
}

#[test]
fn the_report_says_where_it_stands_and_offers_what_the_model_allows() {
    let paused = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    let tree = Tree::of(&paused);
    let report = paused
        .state
        .shell
        .discussions
        .page
        .open_report()
        .unwrap()
        .clone();
    assert_eq!(
        tree.name_of(keys::REPORT_STATUS),
        Some(words::report_status(&report))
    );
    assert!(tree.key(keys::STOP).is_some() && tree.key(keys::RESUME).is_some());
    let running = runtime(scenes::reporting(fixtures::read(), fixtures::running()));
    let tree = Tree::of(&running);
    assert!(tree.key(keys::STOP).is_some());
    assert!(
        tree.key(keys::RESUME).is_none(),
        "something already runs it"
    );
    let done = runtime(scenes::reporting(fixtures::read(), fixtures::finished()));
    let tree = Tree::of(&done);
    assert!(tree.key(keys::STOP).is_none() && tree.key(keys::RESUME).is_none());
    assert_eq!(tree.key(keys::FOUND).unwrap().role(), Role::Region);
    assert!(!says(&tree, words::NO_REPORT_YET), "it has its report");
    assert!(says(&tree, words::FOUND_TITLE));
    assert!(says(&tree, "Option A: sort by year.\nIt is how the owner already looks for photos.\n\nOption B: sort by event, with years inside."));
}

#[test]
fn the_report_lists_the_rounds_the_checked_list_the_helpers_and_the_limits() {
    let rt = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    let tree = Tree::of(&rt);
    assert_eq!(tree.key(keys::ROUND_LIST).unwrap().role(), Role::List);
    assert!(tree.key(&keys::round(1)).is_some() && tree.key(&keys::round(2)).is_none());
    assert!(says(&tree, "Round 1") && says(&tree, "Round 2"));
    assert!(says(&tree, words::SECTION_DECISIONS));
    assert!(says(&tree, "Start with invoices (planner, 3)"));
    assert!(says(
        &tree,
        "Which section first: Invoices (planner, 3) / Meetings (skeptic, 4)"
    ));
    assert_eq!(tree.key(keys::CHECKED).unwrap().role(), Role::List);
    assert_eq!(
        tree.name_of(keys::CHECKED).as_deref(),
        Some(words::CHECKED_TITLE)
    );
    assert!(says(&tree, "Met") && says(&tree, "Not met"));
    assert_eq!(tree.key(keys::SIDE_HELPERS).unwrap().role(), Role::List);
    assert!(says(&tree, "Rounds 2 of up to 5"));
    assert!(says(&tree, "Tokens 24,000 of 60,000"));
    assert!(says(&tree, words::LIMITS_NOTE));
    assert!(
        says(&tree, words::NO_REPORT_YET) && tree.key(keys::FOUND).is_none(),
        "a discussion without an outcome says there is no report yet"
    );
}

#[test]
fn a_report_being_read_or_that_failed_says_so_and_shows_no_report() {
    let all = tole_rune_ui::scenes::all();
    let model = |name: &str| all.iter().find(|s| s.name == name).unwrap().model.clone();
    let tree = Tree::of(&runtime(model("discussions-report-reading")));
    assert_eq!(
        tree.name_of(keys::REPORT_STATUS).as_deref(),
        Some(words::REPORT_READING)
    );
    assert!(tree.key(keys::REPORT).is_none());
    let tree = Tree::of(&runtime(model("discussions-report-failed")));
    assert_eq!(
        tree.name_of(keys::REPORT_STATUS).as_deref(),
        Some(words::REPORT_FAILED)
    );
    assert!(tree.key(keys::REPORT).is_none());
}

#[test]
fn stop_and_resume_hand_over_the_open_discussion_once() {
    let mut rt = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    press(&mut rt, keys::STOP);
    assert_eq!(
        taken(&mut rt),
        vec![DiscussionsCall::Stop(fixtures::id("which-layout"))]
    );
    // The page is waiting for the answer: both buttons are gone.
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::STOP).is_none() && tree.key(keys::RESUME).is_none());
    assert!(tree.key(keys::ACTION_NOTE).is_none(), "nothing to say yet");
    // The driver takes it up: the page says so, in the model's word.
    let mut view = rt.state.shell.discussions.page.view.clone();
    view.action = ActionSlot::Working(ActionKind::Stop, fixtures::id("which-layout"));
    rt.state.shell.set_discussions(view);
    rt.invalidate();
    common::settle(&mut rt);
    assert_eq!(
        Tree::of(&rt).name_of(keys::ACTION_NOTE).as_deref(),
        Some("Stopping.")
    );
    let mut rt = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    press(&mut rt, keys::RESUME);
    assert_eq!(
        taken(&mut rt),
        vec![DiscussionsCall::Resume(fixtures::id("which-layout"))]
    );
}

#[test]
fn the_empty_right_side_says_what_to_do() {
    let rt = runtime(scenes::shell(fixtures::read()));
    let tree = Tree::of(&rt);
    assert!(tree.key(keys::PANE_EMPTY).is_some());
    assert!(says(&tree, words::PANE_EMPTY));
}

#[test]
fn the_report_region_is_named_for_what_it_holds_not_for_its_question() {
    let rt = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    let tree = Tree::of(&rt);
    assert_eq!(
        tree.name_of(keys::REPORT).as_deref(),
        Some(words::REPORT_LABEL)
    );
    assert_ne!(words::REPORT_LABEL, words::QUESTION_TITLE);
}

#[test]
fn a_missing_report_is_promised_only_while_the_discussion_is_open() {
    let said = |status: &str, state: &str| {
        let mut raw = fixtures::paused();
        raw.status = status.into();
        raw.state = state.into();
        let tree = Tree::of(&runtime(scenes::reporting(fixtures::read(), raw)));
        (
            says(&tree, words::NO_REPORT_YET),
            says(&tree, words::NO_REPORT_CLOSED),
        )
    };
    assert_eq!(said("open", "running"), (true, false));
    assert_eq!(said("closed (report)", "closed"), (false, true));
    assert_eq!(
        said("unreadable", "closed"),
        (false, false),
        "nothing known"
    );
}

#[test]
fn a_list_whose_every_row_was_left_out_does_not_say_there_are_none() {
    let mut view = DiscussionsView::default();
    view.list.loaded(vec![RawRow {
        id: "A B".into(),
        status: "open".into(),
        ..RawRow::default()
    }]);
    let tree = Tree::of(&runtime(scenes::shell(view)));
    assert!(says(&tree, &words::not_shown(1)));
    assert!(!says(&tree, words::LIST_EMPTY), "the two would contradict");
    let tree = Tree::of(&runtime(scenes::shell(DiscussionsView::default())));
    assert!(!says(&tree, words::LIST_EMPTY), "a list nobody read");
}

#[test]
fn a_refused_press_is_said_beside_its_own_report_and_no_other() {
    let mut rt = runtime(scenes::reporting(fixtures::read(), fixtures::paused()));
    let page = &mut rt.state.shell.discussions.page;
    page.call_refused(&DiscussionsCall::Stop(fixtures::id("pick-tool")));
    rt.invalidate();
    common::settle(&mut rt);
    assert!(
        Tree::of(&rt).key(keys::ACTION_NOTE).is_none(),
        "a press on another discussion is not this report's"
    );
    let page = &mut rt.state.shell.discussions.page;
    page.call_refused(&DiscussionsCall::Stop(fixtures::id("which-layout")));
    rt.invalidate();
    common::settle(&mut rt);
    assert!(Tree::of(&rt).key(keys::ACTION_NOTE).is_some());
}
