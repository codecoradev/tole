//! The Done moment (board S12) and the Files tab's "Open the folder", as the
//! accessibility tree, the keyboard and the request for the host show them: the
//! card is there only when the task is over, says "safe" only where the model
//! knows it, keeps the technical details behind their button, asks the host to
//! open the folder once, and draws text from outside clean and never into a key.

mod common;
mod task_support;

use common::{press, tab, Tree};
use rune::accesskit::Role;
use task_support::*;
use tole_desktop_model::is_hidden_char;
use tole_desktop_model::strings::done as words;
use tole_desktop_model::task::TaskStop;
use tole_desktop_model::OpenOutcome;
use tole_rune_ui::focus;
use tole_rune_ui::scenes;
use tole_rune_ui::task::fixtures::{working, FOLDER_PATH};
use tole_rune_ui::task::keys;

type Rt = rune::Runtime<common::App>;

/// A runtime on the scene called `name`.
fn scene(name: &str) -> Rt {
    let scene = scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    open(scene.model)
}

fn said(rt: &Rt, key: &str) -> Option<String> {
    Tree::of(rt).name_of(key)
}

fn has(rt: &Rt, key: &str) -> bool {
    Tree::of(rt).key(key).is_some()
}

/// The keys Tab should visit, in order, and the ones it did.
fn walk(rt: &mut Rt) -> (Vec<String>, Vec<String>) {
    // The list settles its layout (whether it is at the latest) before Tab.
    common::settle(rt);
    common::settle(rt);
    let shell = &rt.state.shell;
    let want: Vec<String> = focus::order(shell)
        .iter()
        .filter_map(|s| focus::key(s, shell))
        .collect();
    let mut seen = Vec::new();
    for _ in 0..want.len() {
        tab(rt, false);
        seen.push(Tree::of(rt).focused_key().unwrap_or_default());
    }
    (want, seen)
}

#[test]
fn a_finished_task_says_what_it_saved_by_name_and_folder_in_a_named_region() {
    let rt = scene("task-done-report");
    let tree = Tree::of(&rt);
    let card = tree.key(keys::DONE_CARD).expect("the card");
    assert_eq!(card.role(), Role::Region);
    let name = tree.name(card).expect("a name");
    assert!(name.starts_with(words::REGION), "{name}");
    assert!(name.contains("saved 1 file"), "{name}");
    assert_eq!(tree.key(keys::DONE_TITLE).unwrap().role(), Role::Heading);
    assert_eq!(said(&rt, keys::DONE_TITLE).as_deref(), Some(words::TITLE));
    let file = said(&rt, &keys::done_file(0)).expect("the file");
    assert!(file.contains("Weekly report.txt"), "{file}");
    assert!(file.contains("Documents / Reports"), "{file}");
    // Both buttons, named; the details are closed.
    assert_eq!(
        said(&rt, keys::DONE_OPEN).as_deref(),
        Some(words::OPEN_FOLDER)
    );
    assert_eq!(
        said(&rt, keys::DONE_DETAILS).as_deref(),
        Some(words::SHOW_DETAILS)
    );
    assert!(!has(&rt, keys::DONE_DETAIL_LIST));
    // A list of what was written proves nothing about what else changed.
    assert!(!has(&rt, keys::DONE_SAFE));
}

#[test]
fn the_card_waits_for_the_end_of_the_task() {
    let rt = open(shell_one(working().sim(false)));
    assert!(!has(&rt, keys::DONE_AREA));
    assert!(!has(&rt, keys::DONE_CARD));
}

#[test]
fn safe_is_said_only_where_the_model_knows_it() {
    let cases = [
        (
            "task-done-nothing-changed",
            Some(words::SAFE_NOTHING_CHANGED),
        ),
        ("task-done-look-only", Some(words::SAFE_LOOK_ONLY)),
        ("task-done-report", None),
        ("task-done-programs", None),
        ("task-done-partly-read", None),
        ("task-done-many", None),
    ];
    for (name, safe) in cases {
        let rt = scene(name);
        assert!(has(&rt, keys::DONE_CARD), "{name}");
        assert_eq!(said(&rt, keys::DONE_SAFE).as_deref(), safe, "{name}");
    }
}

#[test]
fn what_the_window_cannot_vouch_for_is_a_note_never_a_safe_line() {
    let rt = scene("task-done-programs");
    let note = said(&rt, &keys::done_note(0)).expect("a note");
    assert!(note.starts_with("2 "), "{note}");
    let rt = scene("task-done-partly-read");
    assert_eq!(
        said(&rt, &keys::done_note(0)).as_deref(),
        Some(words::NOTE_PARTLY_READ)
    );
}

#[test]
fn a_long_list_shows_a_few_files_and_counts_the_rest() {
    let rt = scene("task-done-many");
    let shown = (0..20)
        .take_while(|at| has(&rt, &keys::done_file(*at)))
        .count();
    assert_eq!(shown, tole_desktop_model::task::MAX_DONE_FILES);
    let more = said(&rt, keys::DONE_MORE).expect("the count of the rest");
    assert!(more.contains('7'), "{more}");
}

#[test]
fn the_technical_details_open_and_close_with_their_button_and_are_the_windows_own() {
    let mut rt = scene("task-done-report");
    assert!(!has(&rt, keys::DONE_DETAIL_LIST));
    press(&mut rt, keys::DONE_DETAILS);
    assert!(has(&rt, keys::DONE_DETAIL_LIST));
    assert_eq!(
        said(&rt, keys::DONE_DETAILS).as_deref(),
        Some(words::HIDE_DETAILS)
    );
    assert!(has(&rt, &keys::done_detail(0)));
    press(&mut rt, keys::DONE_DETAILS);
    assert!(!has(&rt, keys::DONE_DETAIL_LIST));
    assert!(
        rt.state.shell.task.take_calls().is_empty(),
        "no driver is asked to show details"
    );
    // The scene that starts with them open has them.
    let rt = scene("task-done-details");
    assert!(has(&rt, keys::DONE_DETAIL_LIST));
}

#[test]
fn open_the_folder_asks_the_host_once_for_the_folder_the_owner_added() {
    let mut rt = scene("task-done-report");
    press(&mut rt, keys::DONE_OPEN);
    press(&mut rt, keys::DONE_OPEN);
    let asked = rt.state.shell.take_folder_requests();
    assert_eq!(asked.len(), 1, "the same press made twice asks once");
    assert_eq!(asked[0].task, ID);
    assert_eq!(asked[0].target.path(), FOLDER_PATH);
    assert!(rt.state.shell.take_folder_requests().is_empty());
    // The serve is never asked.
    assert!(rt.state.shell.task.take_calls().is_empty());
}

#[test]
fn a_task_with_no_known_folder_has_the_card_and_no_button() {
    let rt = scene("task-done-no-folder");
    assert!(has(&rt, keys::DONE_CARD));
    assert!(!has(&rt, keys::DONE_OPEN));
    assert!(has(&rt, keys::DONE_DETAILS));
    // A press that is made anyway (a stale one) asks for nothing.
    let mut rt = rt;
    rt.state.shell.open_task_folder(ID);
    assert!(rt.state.shell.take_folder_requests().is_empty());
}

#[test]
fn a_folder_that_could_not_be_opened_says_so_in_the_models_words_until_the_next_press() {
    let mut rt = scene("task-done-folder-missing");
    let note = said(&rt, keys::DONE_FOLDER_NOTE).expect("a note");
    assert_eq!(
        Some(note.as_str()),
        words::open_outcome(OpenOutcome::NotFound)
    );
    assert_eq!(
        Tree::of(&rt).key(keys::DONE_FOLDER_NOTE).unwrap().role(),
        Role::Alert
    );
    press(&mut rt, keys::DONE_OPEN);
    assert!(!has(&rt, keys::DONE_FOLDER_NOTE), "a new press forgets it");
    // An open that worked has nothing to say.
    rt.state.shell.folder_opened(ID, OpenOutcome::Opened);
    common::settle(&mut rt);
    assert!(!has(&rt, keys::DONE_FOLDER_NOTE));
}

#[test]
fn the_files_tab_lists_what_the_history_says_and_says_so_with_the_button_above() {
    let mut rt = scene("task-panel-files-folder");
    assert_eq!(
        said(&rt, keys::PANEL_OPEN_FOLDER).as_deref(),
        Some(words::OPEN_FOLDER)
    );
    assert_eq!(
        said(&rt, keys::PANEL_FILES_NOTE).as_deref(),
        Some(words::FILES_FROM_HISTORY)
    );
    assert!(has(&rt, &keys::panel_row(0)));
    press(&mut rt, keys::PANEL_OPEN_FOLDER);
    let asked = rt.state.shell.take_folder_requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].target.path(), FOLDER_PATH);
}

#[test]
fn the_files_tab_of_a_task_that_wrote_nothing_says_so_and_keeps_the_button() {
    let rt = scene("task-panel-files-folder-empty");
    assert!(has(&rt, keys::PANEL_OPEN_FOLDER));
    assert!(!has(&rt, &keys::panel_row(0)));
    assert!(
        Tree::of(&rt)
            .words()
            .iter()
            .any(|w| w == words::FILES_EMPTY),
        "the empty list says what it is"
    );
}

#[test]
fn a_failed_open_is_told_under_the_files_button_too() {
    let rt = scene("task-panel-files-folder-missing");
    let note = said(&rt, keys::PANEL_FOLDER_NOTE).expect("a note");
    assert_eq!(
        Some(note.as_str()),
        words::open_outcome(OpenOutcome::Failed)
    );
}

#[test]
fn tab_visits_the_open_button_then_the_details_in_the_models_order() {
    let mut rt = scene("task-done-report");
    let stops = page(&rt).stops(None, true);
    let open = stops.iter().position(|s| *s == TaskStop::DoneOpenFolder);
    let details = stops.iter().position(|s| *s == TaskStop::DoneDetails);
    assert!(
        open.is_some() && details.is_some() && open < details,
        "{stops:?}"
    );
    let (want, seen) = walk(&mut rt);
    assert_eq!(seen, want);
    assert!(want.contains(&keys::DONE_OPEN.to_owned()));
    assert!(want.contains(&keys::DONE_DETAILS.to_owned()));

    // A task with no folder has no stop for the button.
    let rt = scene("task-done-no-folder");
    assert!(!page(&rt)
        .stops(None, false)
        .contains(&TaskStop::DoneOpenFolder));

    let mut rt = scene("task-panel-files-folder-empty");
    let (want, seen) = walk(&mut rt);
    assert_eq!(seen, want);
    assert!(want.contains(&keys::PANEL_OPEN_FOLDER.to_owned()));
}

#[test]
fn words_from_outside_are_drawn_clean_and_never_in_a_key() {
    let rt = scene("task-done-hostile");
    assert!(has(&rt, keys::DONE_CARD));
    // The card's words (the transcript's own text is another page's rule).
    let card = Tree::of(&rt).words_under(keys::DONE_AREA);
    assert!(!card.is_empty());
    for w in card {
        assert!(!w.chars().any(is_hidden_char), "{w:?}");
    }
    for key in keyed(&rt, "") {
        assert!(!key.chars().any(is_hidden_char), "{key:?}");
        assert!(!key.contains("evil") && !key.contains("passwd"), "{key:?}");
    }
}

#[test]
fn the_card_is_not_there_in_any_state_where_the_task_is_not_over() {
    use tole_desktop_model::task::Resume;
    use tole_rune_ui::task::fixtures::{noted, waiting, writing, wrote_report};
    use tole_rune_ui::task::TaskSim;
    let sims: Vec<(&str, TaskSim)> = vec![
        ("working", working().sim(false)),
        ("waiting for an OK", waiting().sim(false)),
        ("writing the answer", writing().sim(false)),
        ("a note sent to the turn", noted().sim(false)),
    ];
    for (name, sim) in sims {
        let rt = open(shell_one(sim));
        assert!(!has(&rt, keys::DONE_AREA), "{name}");
        assert!(!has(&rt, keys::DONE_OPEN), "{name}");
    }
    // A finished task that the serve is asked to open again is not over yet.
    let sim = wrote_report().sim(false);
    let mut rt = open(host_shell(&[(ID, &sim)]));
    assert!(has(&rt, keys::DONE_AREA), "the same task, finished");
    rt.state
        .shell
        .task
        .set_view(ID, sim.view().with_resume(Resume::Resuming));
    rt.invalidate();
    common::settle(&mut rt);
    assert!(!has(&rt, keys::DONE_AREA), "resuming");
}
