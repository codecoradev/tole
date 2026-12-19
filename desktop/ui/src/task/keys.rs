//! The key of every element of the task page. Like the shell's keys they hold
//! no word: they are built from the model's handles (a session id, a row, a
//! place among the open tasks). A session id comes from the serve and is never
//! shown; it only keeps the elements of one task apart from another's, so the
//! scroll and the focus of a task are its own.

use tole_desktop_model::task::{AttachmentId, PanelTab, TaskStop};

pub const STRIP: &str = "task-strip";
pub const STATUS: &str = "task-status";
pub const CHIP: &str = "task-look-only";
pub const NEW_TAB: &str = "task-new-tab";
pub const OPEN_APPROVALS: &str = "task-open-approvals";
pub const STOP: &str = "task-stop";
pub const JUMP: &str = "task-jump";
pub const NOTE: &str = "task-note";
pub const EMPTY: &str = "task-empty";
pub const MARK: &str = "task-mark";
pub const FULL: &str = "task-full";
pub const COMPOSER_NOTE: &str = "task-composer-note";
pub const COMPOSER_KEYS: &str = "task-composer-keys";
/// The area above the composer that holds the card of a request that waits.
pub const CARD_AREA: &str = "task-card-area";
/// The line under the card about more requests of the task.
pub const CARD_MORE: &str = "task-card-more";
/// The line that says the request of a waiting task has not loaded.
pub const CARD_NOT_LOADED: &str = "task-card-not-loaded";
/// The line that says the answer was not sent.
pub const CARD_REFUSED: &str = "task-card-refused";

/// The Done card of a finished task: its area above the composer, the card,
/// its parts and its two controls.
pub const DONE_AREA: &str = "task-done-area";
pub const DONE_CARD: &str = "task-done-card";
pub const DONE_TITLE: &str = "task-done-title";
pub const DONE_SUMMARY: &str = "task-done-summary";
pub const DONE_SAFE: &str = "task-done-safe";
pub const DONE_FILES: &str = "task-done-files";
pub const DONE_MORE: &str = "task-done-more";
pub const DONE_OPEN: &str = "task-done-open-folder";
pub const DONE_DETAILS: &str = "task-done-details";
pub const DONE_DETAIL_LIST: &str = "task-done-detail-list";
/// The line that says the folder could not be opened, on the card.
pub const DONE_FOLDER_NOTE: &str = "task-done-folder-note";

/// A file of the card, a note under its summary and a row of its technical
/// details, by place (never by words, which come from files).
pub fn done_file(at: usize) -> String {
    format!("task-done-file-{at}")
}

pub fn done_note(at: usize) -> String {
    format!("task-done-note-{at}")
}

pub fn done_detail(at: usize) -> String {
    format!("task-done-detail-{at}")
}

/// The care statement of the composer (a disabled control, never a menu).
pub const CARE: &str = "task-care";
/// The disabled button that would add an image.
pub const ATTACH: &str = "task-attach";
/// The row of the images of the message being written.
pub const TRAY: &str = "task-tray";
/// The line that says a message with images was held back.
pub const IMAGES_HELD: &str = "task-images-held";

/// The side panel and the controls of its head and of the Files tab.
pub const PANEL: &str = "task-panel";
pub const PANEL_TABS: &str = "task-panel-tabs";
pub const PANEL_TOGGLE: &str = "task-panel-toggle";
pub const PANEL_BODY: &str = "task-panel-body";
pub const PANEL_STATE: &str = "task-panel-state";
pub const PANEL_STALE: &str = "task-panel-stale";
pub const PANEL_PARTIAL: &str = "task-panel-partial";
pub const PANEL_SUMMARY: &str = "task-panel-summary";
pub const PANEL_NOTE: &str = "task-panel-note";
pub const PANEL_SEARCH: &str = "task-panel-search";
pub const PANEL_SEARCH_INPUT: &str = "task-panel-search-input";
pub const PANEL_SORT: &str = "task-panel-sort";
/// "Open the folder" of the Files tab, the line that says what its list is
/// and the line that says the folder could not be opened.
pub const PANEL_OPEN_FOLDER: &str = "task-panel-open-folder";
pub const PANEL_FILES_NOTE: &str = "task-panel-files-note";
pub const PANEL_FOLDER_NOTE: &str = "task-panel-folder-note";

/// A tab of the panel.
pub fn panel_tab(tab: PanelTab) -> String {
    format!(
        "task-panel-tab-{}",
        match tab {
            PanelTab::Files => "files",
            PanelTab::Changes => "changes",
            PanelTab::History => "history",
            PanelTab::Usage => "usage",
        }
    )
}

/// A row of the panel's list, by its place in the list (never by its words,
/// which come from files and models), and its two cells.
pub fn panel_row(at: usize) -> String {
    format!("task-panel-row-{at}")
}

pub fn panel_row_name(at: usize) -> String {
    format!("task-panel-row-name-{at}")
}

pub fn panel_row_tag(at: usize) -> String {
    format!("task-panel-row-tag-{at}")
}

/// A line of the Usage tab, by its place.
pub fn panel_usage(at: usize) -> String {
    format!("task-panel-usage-{at}")
}

/// The page of a task.
pub fn page(id: &str) -> String {
    format!("task-page-{id}")
}

/// The scrolling list of a task.
pub fn transcript(id: &str) -> String {
    format!("task-transcript-{id}")
}

/// The column inside the list, which holds the padding and the rows.
pub fn content(id: &str) -> String {
    format!("task-content-{id}")
}

/// The composer's box and its text input.
pub fn composer(id: &str) -> String {
    format!("task-composer-{id}")
}

pub fn composer_input(id: &str) -> String {
    format!("task-composer-input-{id}")
}

pub fn send(id: &str) -> String {
    format!("task-send-{id}")
}

/// The tab at this place of the open tasks, and its close button.
pub fn tab(at: usize) -> String {
    format!("task-tab-{at}")
}

pub fn close_tab(at: usize) -> String {
    format!("task-close-tab-{at}")
}

/// A row of the transcript.
pub fn row(row: usize) -> String {
    format!("task-row-{row}")
}

/// The fold of the "Working" group at a row, and its technical details link.
pub fn group(row: usize) -> String {
    format!("task-group-{row}")
}

pub fn technical(row: usize) -> String {
    format!("task-technical-{row}")
}

/// The list of the steps of the "Working" group at a row.
pub fn steps(row: usize) -> String {
    format!("task-steps-{row}")
}

/// A step of the "Working" group at a row, its dot, how it stands and its
/// technical line.
pub fn step(row: usize, at: usize) -> String {
    format!("task-step-{row}-{at}")
}

pub fn step_dot(row: usize, at: usize) -> String {
    format!("task-step-dot-{row}-{at}")
}

pub fn step_state(row: usize, at: usize) -> String {
    format!("task-step-state-{row}-{at}")
}

pub fn step_tech(row: usize, at: usize) -> String {
    format!("task-step-tech-{row}-{at}")
}

/// The words of a row, in its bubble (the owner's) or as they stand.
pub fn words(row: usize) -> String {
    format!("task-words-{row}")
}

/// The link of the card of request `id` to its place on the Approvals page.
pub fn card_open(id: &str) -> String {
    format!("task-card-open-{id}")
}

/// A chip of the tray of task `id` and its remove button: keyed by the task
/// and the tray's counter, never by the file name.
pub fn image(id: &str, image: AttachmentId) -> String {
    format!("task-image-{id}-{}", image.0)
}

pub fn remove_image(id: &str, image: AttachmentId) -> String {
    format!("task-image-remove-{id}-{}", image.0)
}

/// The element key of a stop of the task `id`, whose card (when a request
/// waits) is the request `card`. `None` for a card stop with no card: it is
/// not drawn.
pub fn of_stop(stop: TaskStop, id: &str, card: Option<&str>) -> Option<String> {
    use crate::approvals::keys as approvals;
    use tole_desktop_model::approvals::Button;
    Some(match stop {
        TaskStop::Tab(at) => tab(at),
        TaskStop::CloseTab(at) => close_tab(at),
        TaskStop::NewTab => NEW_TAB.to_owned(),
        TaskStop::OpenApprovals => OPEN_APPROVALS.to_owned(),
        TaskStop::Stop => STOP.to_owned(),
        TaskStop::Group(r) => group(r),
        TaskStop::Technical(r) => technical(r),
        TaskStop::Jump => JUMP.to_owned(),
        TaskStop::RemoveImage(image) => remove_image(id, image),
        TaskStop::Composer => composer_input(id),
        TaskStop::Send => send(id),
        TaskStop::CardDontAllow => approvals::answer(card?, Button::DontAllow),
        TaskStop::CardAllowOnce => approvals::answer(card?, Button::AllowOnce),
        TaskStop::CardDetails => approvals::details(card?),
        TaskStop::CardOpenInApprovals => card_open(card?),
        TaskStop::PanelToggle => PANEL_TOGGLE.to_owned(),
        TaskStop::PanelTab(tab) => panel_tab(tab),
        TaskStop::PanelSearch => PANEL_SEARCH_INPUT.to_owned(),
        TaskStop::PanelSort => PANEL_SORT.to_owned(),
        TaskStop::PanelOpenFolder => PANEL_OPEN_FOLDER.to_owned(),
        TaskStop::DoneOpenFolder => DONE_OPEN.to_owned(),
        TaskStop::DoneDetails => DONE_DETAILS.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_has_its_own_elements_and_the_rows_of_one_kind_never_collide() {
        assert_ne!(transcript("a"), transcript("b"));
        assert_ne!(composer_input("a"), composer("a"));
        assert_ne!(group(3), technical(3));
        assert_ne!(tab(1), close_tab(1));
        assert_ne!(row(1), group(1));
        let key = |stop, card| of_stop(stop, "a", card);
        assert_eq!(key(TaskStop::Composer, None), Some(composer_input("a")));
        assert_eq!(key(TaskStop::Group(4), None), Some(group(4)));
        // A card stop names the card's own request, never the task.
        let allow = key(TaskStop::CardAllowOnce, Some("apr-1")).unwrap();
        assert!(allow.contains("apr-1"));
        assert_ne!(allow, key(TaskStop::CardDontAllow, Some("apr-1")).unwrap());
        assert_ne!(allow, key(TaskStop::CardAllowOnce, Some("apr-2")).unwrap());
        assert_eq!(key(TaskStop::CardDetails, None), None);
        // An image's keys hold the tray's counter and nothing of its name.
        let (a, b) = (AttachmentId(1), AttachmentId(2));
        assert_eq!(
            key(TaskStop::RemoveImage(a), None),
            Some(remove_image("a", a))
        );
        assert_ne!(remove_image("a", a), remove_image("a", b));
        assert_ne!(remove_image("a", a), remove_image("b", a));
        assert_ne!(image("a", a), remove_image("a", a));
        assert_ne!(card_open("x"), crate::approvals::keys::card("x"));
        let tabs: Vec<_> = tole_desktop_model::task::PANEL_TABS
            .iter()
            .map(|t| panel_tab(*t))
            .collect();
        for (i, a) in tabs.iter().enumerate() {
            assert!(tabs[i + 1..].iter().all(|b| a != b), "{tabs:?}");
        }
        assert_ne!(panel_row(1), panel_row_name(1));
        let done = [
            DONE_AREA,
            DONE_CARD,
            DONE_TITLE,
            DONE_SUMMARY,
            DONE_SAFE,
            DONE_FILES,
            DONE_MORE,
            DONE_OPEN,
            DONE_DETAILS,
            DONE_DETAIL_LIST,
            DONE_FOLDER_NOTE,
            PANEL_OPEN_FOLDER,
            PANEL_FILES_NOTE,
            PANEL_FOLDER_NOTE,
        ];
        let mut all: Vec<String> = done.iter().map(|k| (*k).to_owned()).collect();
        all.extend([done_file(1), done_note(1), done_detail(1)]);
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|b| a != b), "{a} twice");
        }
        assert_eq!(
            key(TaskStop::DoneOpenFolder, None).as_deref(),
            Some(DONE_OPEN)
        );
        assert_eq!(
            key(TaskStop::DoneDetails, None).as_deref(),
            Some(DONE_DETAILS)
        );
        assert_eq!(
            key(TaskStop::PanelTab(PanelTab::Usage), None),
            Some(tabs[3].clone())
        );
    }
}
