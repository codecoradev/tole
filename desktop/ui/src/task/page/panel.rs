//! The presses of the side panel: the owner's tab, whether it is shown, the
//! Files search and the sort. The rules are the model's (`TaskPanel`); this
//! finds the panel of the task and calls them.

use rune::TextEdit;
use tole_desktop_model::task::{PanelTab, TaskPanel};

use super::TaskPage;

impl TaskPage {
    /// A tab of the panel of `id` was chosen.
    pub fn select_panel_tab(&mut self, id: &str, tab: PanelTab) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.panel.select(tab);
        }
    }

    /// The button that hides the panel of `id`, or shows it again.
    pub fn toggle_panel(&mut self, id: &str) {
        if let Some(pane) = self.panes.get_mut(id) {
            pane.panel.toggle_open();
        }
    }

    /// The sort button of the Files tab of `id`: the next order.
    pub fn cycle_panel_sort(&mut self, id: &str) {
        if let Some(pane) = self.panes.get_mut(id) {
            let next = pane.panel.files_sort().next();
            pane.panel.set_files_sort(next);
        }
    }

    /// The search box of `id` to edit (a spare one for a task that is gone).
    pub fn panel_search_mut(&mut self, id: &str) -> &mut TextEdit {
        match self.panes.get_mut(id) {
            Some(pane) => &mut pane.search,
            None => &mut self.spare,
        }
    }

    /// The owner typed in the search box of `id`: the panel keeps the cleaned
    /// form and filters. The box is given the cleaned text back only when it
    /// differs by more than a space at the end (a space typed in the middle
    /// of a name is not lost).
    pub fn panel_search_changed(&mut self, id: &str) {
        let Some(pane) = self.panes.get_mut(id) else {
            return;
        };
        let typed = pane.search.text.clone();
        pane.panel.set_files_search(&typed);
        let kept = pane.panel.files_search().to_owned();
        if typed.trim_end() != kept {
            pane.search.replace_text(&kept);
        }
    }
}

impl TaskPage {
    /// The panel of `id`, to put it in a state a serve does not (a failed read)
    /// for a scene or a test.
    pub fn panel_mut(&mut self, id: &str) -> Option<&mut TaskPanel> {
        self.panes.get_mut(id).map(|pane| &mut pane.panel)
    }
}
