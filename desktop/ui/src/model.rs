//! What the shell draws and how a press changes it.
//!
//! [`ShellModel`] holds the model values the shell is a function of
//! (`ShellState`, `ViewPrefs`, `SidebarFilter`, the task groups of the index,
//! the serve's state) and one method per kind of press. Every method hands the
//! change to the model's own reducer; nothing here decides a rule. A host
//! (the harness, later the app) owns one and exposes it through [`Host`], so
//! the views can bind their presses to it without knowing the host's state.

use rune::TextEdit;
use tole_desktop_model::strings::StartProblem;
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::{
    Action, AutomationsView, FilterAction, FolderId, IndexGroups, ListNote, OwnerAction,
    PrefsAction, Reads, Section, ServeState, ShellState, SidebarFilter, SidebarTab, SidebarView,
    StatusFilter, TaskGroup, ViewPrefs,
};

use crate::automations::AutomationsCall;
use crate::task::TaskPage;

/// The shell's inputs and the presses that change them.
#[derive(Debug, Clone, Default)]
pub struct ShellModel {
    /// Sections, folders, the connection, the counts and the sidebar toggle.
    pub state: ShellState,
    /// Sidebar width and collapsed groups (desktop-only).
    pub prefs: ViewPrefs,
    /// The tab, the search, the folder and the status filter of the list.
    pub filter: SidebarFilter,
    /// The task groups as the index gave them; `None` while the index has not
    /// answered (the list is then not known, never empty).
    pub groups: Option<Vec<TaskGroup>>,
    /// What the sidebar says under the list about how far it can be trusted
    /// (only the open tasks, a partial index); `None` for a list read whole and
    /// for one that is not known. Set with the groups ([`ShellModel::set_list`]).
    pub list_note: Option<ListNote>,
    /// What the local serve is doing; `None` for a window with no serve
    /// behind it (a preview), which has no notice.
    pub serve: Option<ServeState>,
    /// A button of the notice does something: there is an app behind the
    /// window to press it on.
    pub actionable: bool,
    /// How each list was last read, as the host reports it, when the host takes
    /// part in the first-setup and recovery moments (see `moment`). `None` is a
    /// window that draws every page as it is: a scene of one page, a host with
    /// no serve behind it. A source the host cannot report is left out of the
    /// reads, never guessed.
    pub moments: Option<Reads>,
    /// The usage the serve reports the model can use, when it reports one.
    /// `None` is unknown: the rail draws no gauge, never a gauge at zero.
    pub usage: Option<PanelUsage>,
    /// The Skills and Connected tools page: what it shows and its presses.
    pub skills: crate::skills::SkillsUi,
    /// The clock the rows' relative times are made from (the host's).
    pub now_ms: u64,
    /// Why the last try to start or open a task did nothing (the host sets it
    /// after it forwarded a press; `None` when it worked or none was tried).
    /// The home page says it under the button, in the model's words.
    pub start_problem: Option<StartProblem>,
    /// The text of the search field; the filter keeps the cleaned form.
    pub search: TextEdit,
    /// The Approvals page: the model's queue and the answers not yet taken.
    pub approvals: crate::approvals::ApprovalsPage,
    /// The Automations page: the rows, the scheduler, the selection and its
    /// history, as the host's driver gives them (see `automations`).
    pub automations: AutomationsView,
    /// The owner's presses on the Automations page the host has not taken,
    /// oldest first (bounded: see `automations::host::MAX_PENDING_CALLS`).
    pub(crate) automations_calls: std::collections::VecDeque<AutomationsCall>,
    /// The Discussions page: the model's page, the form's two fields and the
    /// presses not yet taken (see `discussions`).
    pub discussions: crate::discussions::DiscussionsUi,
    /// The open tasks and the one in the main area (board S3).
    pub task: TaskPage,
    /// The Settings pages: open or not, the group, what the serve said.
    pub settings: crate::settings::SettingsUi,
    /// The home page: the box where the first message is written, and the
    /// words held while a task is made.
    pub home: crate::home::HomeUi,
    /// The folders the host is asked to open, until it takes them (see
    /// `folder`).
    pub(crate) folder_requests: std::collections::VecDeque<crate::folder::FolderRequest>,
    owner_action: Option<OwnerAction>,
    open: Option<String>,
}

impl ShellModel {
    /// A shell showing `state`, with the defaults of everything else.
    pub fn new(state: ShellState) -> Self {
        ShellModel {
            state,
            ..ShellModel::default()
        }
    }

    /// The sidebar's list as the model gave it: the groups and their note
    /// together, so one is never shown without the other. `None` is a list that
    /// is not known.
    pub fn set_list(&mut self, list: Option<IndexGroups>) {
        let (groups, note) = match list {
            Some(IndexGroups { groups, note }) => (Some(groups), note),
            None => (None, None),
        };
        self.groups = groups;
        self.list_note = note;
    }

    /// The sidebar list under the filter, as the model builds it.
    pub fn sidebar_view(&self) -> SidebarView {
        SidebarView::build(&self.filter, self.groups.as_deref())
    }

    /// A shell action. A section also becomes the last section of the
    /// preferences, and the preferences forget the folders that are gone.
    pub fn dispatch(&mut self, action: Action) {
        if let Action::SelectSection(section) = &action {
            self.prefs.apply(PrefsAction::SelectSection(*section));
        }
        if matches!(action, Action::SelectSection(_) | Action::NewTask) {
            // A section or the home page takes the area; the tasks stay open,
            // and so do the Settings, which only give the area back.
            self.task.leave();
            self.settings.page.close();
        }
        self.state.apply(action);
        if self.state.section != Section::Approvals && self.task.shown().is_none() {
            // The owner is not on the page (a section, or "New task"): what it
            // said about a refused press is not theirs to come back to. A task
            // in the main area shows its own card, which keeps its line.
            self.approvals.forget_refusal();
        }
        self.prefs.sync_folders(&self.state.folders);
    }

    /// "New task" in a folder: select it, then go to the home page.
    pub fn new_task_in(&mut self, folder: FolderId) {
        self.dispatch(Action::SelectFolder(Some(folder)));
        self.dispatch(Action::NewTask);
    }

    /// Fold or unfold a folder's group.
    pub fn toggle_group(&mut self, folder: FolderId) {
        self.prefs.apply(PrefsAction::ToggleGroup(folder));
    }

    /// A press on a tab above the list.
    pub fn set_tab(&mut self, tab: SidebarTab) {
        self.filter.apply(FilterAction::SetTab(tab));
    }

    /// A press on a status filter: pressing the one that is on turns it off.
    pub fn toggle_status(&mut self, status: StatusFilter) {
        let next = (self.filter.status != Some(status)).then_some(status);
        self.filter.apply(FilterAction::SetStatus(next));
    }

    /// The search field changed: the filter takes the text (cleaned and cut by
    /// the model) and the field shows what the filter kept.
    pub fn search_changed(&mut self) {
        let typed = self.search.text.clone();
        self.filter.apply(FilterAction::SetSearch(typed));
        if self.search.text != self.filter.search() {
            let kept = self.filter.search().to_owned();
            self.search.replace_text(&kept);
        }
    }

    /// The button of the notice was pressed; the host takes it with
    /// [`ShellModel::take_owner_action`] and does the work off the UI.
    pub fn press_owner_action(&mut self, action: OwnerAction) {
        self.owner_action = Some(action);
    }

    /// The owner's press of a notice button, once.
    pub fn take_owner_action(&mut self) -> Option<OwnerAction> {
        self.owner_action.take()
    }

    /// A task row of the list was pressed (opening a task is the app's work:
    /// the task page is not part of the shell).
    pub fn request_open(&mut self, id: &str) {
        // A task that is already open shows at once; the host opens the others.
        self.task.show(id);
        self.open = Some(id.to_owned());
        // A task that takes the main area has taken it from the Approvals
        // page: the line about a refused press stays only when the card it was
        // said for is the one that task shows (its own request), as it does when
        // the host's open tasks change; a task the host does not open (the cap,
        // no serve) leaves the page, and its line, on screen.
        self.settle_refusal();
        if self.task.shown().is_some() {
            self.settings.page.close();
        }
    }

    /// The host's open tasks changed. A task that is opened for the first
    /// time takes the main area, so the line about a refused press is
    /// settled against what is shown now.
    pub fn set_open_tasks(&mut self, open: Vec<crate::task::OpenTask>) {
        self.task.set_open(open);
        if self.task.shown().is_some() {
            self.settings.page.close();
        }
        self.settle_refusal();
    }

    /// The owner's press of a task row, once: the session id.
    pub fn take_open(&mut self) -> Option<String> {
        self.open.take()
    }
}

/// A host state that owns a [`ShellModel`]: the views bind their presses to it
/// through this, whatever else the host's state holds.
pub trait Host: 'static {
    fn shell(&self) -> &ShellModel;
    fn shell_mut(&mut self) -> &mut ShellModel;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::{Section, ServeFailure, TaskGroupKey};

    #[test]
    fn selecting_a_section_goes_through_the_models_reducer_and_the_prefs() {
        let mut m = ShellModel::new(ShellState::placeholder());
        m.dispatch(Action::SelectSection(Section::Approvals));
        assert_eq!(m.state.section, Section::Approvals);
        assert_eq!(m.prefs.last_section(), Section::Approvals);
    }

    #[test]
    fn new_task_in_a_folder_selects_it_and_goes_home() {
        let mut m = ShellModel::new(ShellState::placeholder());
        let id = m.state.folders[1].id;
        m.dispatch(Action::SelectSection(Section::Approvals));
        m.new_task_in(id);
        assert_eq!(m.state.section, Section::NewTask);
        assert_eq!(m.state.selected_folder, Some(id));
    }

    #[test]
    fn a_status_filter_pressed_twice_turns_off() {
        let mut m = ShellModel::default();
        m.toggle_status(StatusFilter::Working);
        assert_eq!(m.filter.status, Some(StatusFilter::Working));
        m.toggle_status(StatusFilter::Done);
        assert_eq!(m.filter.status, Some(StatusFilter::Done));
        m.toggle_status(StatusFilter::Done);
        assert_eq!(m.filter.status, None);
    }

    #[test]
    fn the_search_field_shows_what_the_filter_kept() {
        let mut m = ShellModel::default();
        m.search.replace_text("x".repeat(150));
        m.search_changed();
        assert_eq!(m.filter.search().chars().count(), 100);
        assert_eq!(m.search.text, m.filter.search());
    }

    #[test]
    fn a_collapsed_group_is_the_prefs_and_an_unknown_list_is_unknown() {
        let mut m = ShellModel::new(ShellState::placeholder());
        let id = m.state.folders[0].id;
        m.toggle_group(id);
        assert!(m.prefs.is_collapsed(id));
        let view = m.sidebar_view();
        assert!(view.groups.is_empty());
        assert_eq!(view.tab_count_text(SidebarTab::All).as_deref(), Some("?"));
        m.groups = Some(m.state.task_groups(&[], &[]));
        assert!(m
            .sidebar_view()
            .groups
            .iter()
            .all(|g| matches!(g.key, TaskGroupKey::Folder(_))));
    }

    #[test]
    fn the_list_and_its_note_are_set_together_and_cleared_together() {
        let mut m = ShellModel::default();
        m.set_list(Some(IndexGroups {
            groups: Vec::new(),
            note: Some(ListNote::Partial),
        }));
        assert_eq!(m.groups, Some(Vec::new()));
        assert_eq!(m.list_note, Some(ListNote::Partial));
        m.set_list(None);
        assert_eq!((m.groups.as_ref(), m.list_note), (None, None));
    }

    #[test]
    fn a_preview_has_no_notice_and_a_failed_serve_has_one() {
        let mut m = ShellModel::default();
        assert!(m.notice().is_none());
        m.serve = Some(ServeState::Failed(ServeFailure::BinaryNotFound));
        assert!(m.notice().is_some());
    }

    #[test]
    fn an_owner_action_is_taken_once() {
        let mut m = ShellModel::default();
        m.press_owner_action(OwnerAction::Retry);
        assert_eq!(m.take_owner_action(), Some(OwnerAction::Retry));
        assert_eq!(m.take_owner_action(), None);
    }
}
