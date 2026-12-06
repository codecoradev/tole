//! The first message of a task started from the home page, on the task page's
//! state: the words wait in the new task's box until its driver is connected,
//! go out once, give way to the owner's own edit, and come back when refused.

use tole_desktop_model::task::{TaskCall, TaskView};
use tole_rune_ui::task::fixtures::finished;
use tole_rune_ui::task::{OpenTask, TaskPage};

const ID: &str = "t-1";

fn page() -> TaskPage {
    let mut page = TaskPage::default();
    page.set_open(vec![OpenTask {
        id: ID.to_owned(),
        title: None,
    }]);
    page
}

fn live() -> TaskView {
    finished().sim(false).view()
}

fn sends(page: &mut TaskPage) -> Vec<TaskCall> {
    page.take_calls()
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| matches!(c, TaskCall::Send(_)))
        .collect()
}

#[test]
fn a_task_the_page_does_not_have_takes_nothing() {
    let mut page = TaskPage::default();
    assert!(!page.first_message(ID, "words"));
    assert!(!page.first_pending(ID));
}

#[test]
fn the_words_wait_without_a_driver_and_go_once_when_the_view_says_it_is_connected() {
    let mut page = page();
    assert_eq!(page.view(ID).unwrap().link, TaskView::empty(false).link);
    assert!(page.first_message(ID, "Sort the invoices"));
    assert_eq!(page.composer_text(ID), Some("Sort the invoices"));
    assert!(page.first_pending(ID));
    assert!(sends(&mut page).is_empty(), "no driver, nothing sent");

    page.set_view(ID, live());
    assert_eq!(
        sends(&mut page),
        [TaskCall::Send("Sort the invoices".to_owned())]
    );
    assert_eq!(page.composer_text(ID), Some(""));
    assert!(!page.first_pending(ID));
    page.set_view(ID, live());
    assert!(sends(&mut page).is_empty(), "once");
}

#[test]
fn a_view_that_is_already_connected_sends_at_once() {
    let mut page = page();
    page.set_view(ID, live());
    assert!(page.first_message(ID, "Now"));
    assert_eq!(sends(&mut page), [TaskCall::Send("Now".to_owned())]);
}

#[test]
fn words_the_owner_changed_before_they_were_sent_are_theirs_and_nothing_is_sent() {
    let mut page = page();
    page.first_message(ID, "Sort the invoices");
    page.composer_mut(ID)
        .replace_text("Sort the invoices by month");
    page.set_view(ID, live());
    assert!(sends(&mut page).is_empty());
    assert!(!page.first_pending(ID));
    assert_eq!(page.composer_text(ID), Some("Sort the invoices by month"));
    // And they are not sent later by a view that comes after.
    page.set_view(ID, live());
    assert!(sends(&mut page).is_empty());
}

#[test]
fn a_send_the_app_refused_as_it_was_made_gives_the_words_back_with_the_note() {
    let mut page = page();
    page.set_view(ID, live());
    page.first_message(ID, "Do it");
    let calls = page.take_calls();
    let (id, call) = &calls[0];
    page.call_refused(id, call);
    assert_eq!(page.composer_text(ID), Some("Do it"));
    assert!(page.refused(ID));
    page.set_view(ID, live());
    assert!(sends(&mut page).is_empty(), "never sent twice");
}

#[test]
fn words_already_in_the_box_are_kept_and_go_with_the_first_message_in_one() {
    let mut page = page();
    page.composer_mut(ID).replace_text("typed first");
    page.first_message(ID, "from home");
    // The words from home come first: that is the order the doc promises.
    assert_eq!(page.composer_text(ID), Some("from home\ntyped first"));
    // Both go out as ONE message, once, and neither part is sent on its own.
    page.set_view(ID, live());
    assert_eq!(
        sends(&mut page),
        [TaskCall::Send("from home\ntyped first".to_owned())]
    );
    assert_eq!(page.composer_text(ID), Some(""));
    page.set_view(ID, live());
    assert!(sends(&mut page).is_empty(), "once");
}
