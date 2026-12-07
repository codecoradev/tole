//! The rows grouped for the sidebar: one group per working folder, in the
//! order of [`ShellState::folders`], then the quick chats.

use std::cmp::Reverse;

use super::row::{RawTaskRow, TaskRow};
use crate::{Folder, FolderId, ShellState};

/// What a group is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskGroupKey {
    Folder(FolderId),
    /// Tasks that belong to no folder the owner added: the final group.
    QuickChats,
}

/// An action a group header offers, so the view and the keyboard layer act on
/// a group, not only on its rows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TaskGroupAction {
    /// Fold and unfold the group (backed by `ViewPrefs::toggle_collapsed`).
    Collapse,
    /// Start a new task in the group's folder (never offered for quick chats:
    /// they have no folder to start in).
    NewTask,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskGroup {
    pub key: TaskGroupKey,
    /// Newest activity first; a row with no time last; ties by id.
    pub rows: Vec<TaskRow>,
}

impl TaskGroup {
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// The actions the header of this group offers, in tab order. A quick
    /// chats group folds but does not offer "new task": it has no folder.
    pub fn actions(&self) -> Vec<TaskGroupAction> {
        match self.key {
            TaskGroupKey::Folder(_) => {
                vec![TaskGroupAction::Collapse, TaskGroupAction::NewTask]
            }
            TaskGroupKey::QuickChats => vec![TaskGroupAction::Collapse],
        }
    }
}

/// A path without its trailing separators, so `/w/` and `/w` are one folder.
fn trimmed(path: &str) -> &str {
    let t = path.trim_end_matches(['/', '\\']);
    if t.is_empty() {
        path
    } else {
        t
    }
}

fn folder_of(folders: &[Folder], path: &str) -> Option<FolderId> {
    let path = trimmed(path);
    folders
        .iter()
        .find(|f| trimmed(&f.path) == path)
        .map(|f| f.id)
}

/// Groups `raws`. A folder always has its group, even with no task (its header
/// still shows); the quick chats group exists only when it has a row. A row
/// whose folder is none the owner added is a quick chat. `waiting` holds the
/// session ids the approvals queue names.
pub fn group_rows(folders: &[Folder], raws: &[RawTaskRow], waiting: &[String]) -> Vec<TaskGroup> {
    let mut groups: Vec<TaskGroup> = folders
        .iter()
        .map(|f| TaskGroup {
            key: TaskGroupKey::Folder(f.id),
            rows: Vec::new(),
        })
        .collect();
    let mut quick = TaskGroup {
        key: TaskGroupKey::QuickChats,
        rows: Vec::new(),
    };
    for raw in raws {
        let folder = folder_of(folders, &raw.folder);
        let row = TaskRow::new(raw, folder, waiting.contains(&raw.id));
        match groups
            .iter_mut()
            .find(|g| Some(g.key) == folder.map(TaskGroupKey::Folder))
        {
            Some(g) => g.rows.push(row),
            None => quick.rows.push(row),
        }
    }
    groups.push(quick);
    for g in &mut groups {
        g.rows.sort_by(|a, b| {
            (Reverse(a.last_activity_ms), &a.id).cmp(&(Reverse(b.last_activity_ms), &b.id))
        });
    }
    groups.retain(|g| g.key != TaskGroupKey::QuickChats || !g.rows.is_empty());
    groups
}

impl ShellState {
    /// The sidebar's groups for the rows the index gave.
    pub fn task_groups(&self, raws: &[RawTaskRow], waiting: &[String]) -> Vec<TaskGroup> {
        group_rows(&self.folders, raws, waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action;

    fn raw(id: &str, folder: &str, at: Option<u64>) -> RawTaskRow {
        RawTaskRow {
            id: id.into(),
            folder: folder.into(),
            last_activity_ms: at,
            started: true,
            ..RawTaskRow::default()
        }
    }

    fn shell() -> ShellState {
        let mut s = ShellState::new();
        s.apply(Action::AddFolder {
            name: "A".into(),
            path: "/a".into(),
        });
        s.apply(Action::AddFolder {
            name: "B".into(),
            path: "/b".into(),
        });
        s
    }

    fn ids(g: &TaskGroup) -> Vec<&str> {
        g.rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn rows_go_to_their_folder_newest_first_and_unknown_folders_are_quick_chats() {
        let s = shell();
        let raws = [
            raw("old", "/a", Some(1)),
            raw("none", "/a", None),
            raw("new", "/a/", Some(9)),
            raw("tie2", "/a", Some(5)),
            raw("tie1", "/a", Some(5)),
            raw("x", "/elsewhere", Some(3)),
        ];
        let g = s.task_groups(&raws, &[]);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].key, TaskGroupKey::Folder(s.folders[0].id));
        assert_eq!(ids(&g[0]), ["new", "tie1", "tie2", "old", "none"]);
        assert!(g[0].rows.iter().all(|r| r.folder == Some(s.folders[0].id)));
        assert_eq!(
            (g[1].key, g[1].count()),
            (TaskGroupKey::Folder(s.folders[1].id), 0)
        );
        assert_eq!(g[2].key, TaskGroupKey::QuickChats);
        assert_eq!(ids(&g[2]), ["x"]);
        assert_eq!(g[2].rows[0].folder, None);
    }

    #[test]
    fn the_quick_chats_group_is_last_and_absent_when_empty() {
        let s = shell();
        let g = s.task_groups(&[raw("a", "/b", Some(1))], &[]);
        assert_eq!(g.len(), 2);
        assert!(g.iter().all(|g| g.key != TaskGroupKey::QuickChats));
        let none = ShellState::new().task_groups(&[raw("a", "/b", None)], &[]);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].key, TaskGroupKey::QuickChats);
        assert!(ShellState::new().task_groups(&[], &[]).is_empty());
    }

    #[test]
    fn waiting_ids_make_needs_you_rows_in_any_group() {
        let s = shell();
        let raws = [
            raw("a", "/a", Some(1)),
            raw("q", "/zzz", Some(2)),
            raw("b", "/b", Some(3)),
        ];
        let g = s.task_groups(&raws, &["q".to_owned(), "a".to_owned()]);
        let all: Vec<&TaskRow> = g.iter().flat_map(|g| &g.rows).collect();
        let mut waiting: Vec<&str> = all
            .iter()
            .filter(|r| r.needs_you())
            .map(|r| r.id.as_str())
            .collect();
        waiting.sort();
        assert_eq!(waiting, ["a", "q"]);
    }

    #[test]
    fn a_removed_folder_sends_its_rows_to_the_quick_chats() {
        let mut s = shell();
        let a = s.folders[0].id;
        s.apply(Action::RemoveFolder(a));
        let g = s.task_groups(&[raw("t", "/a", Some(1))], &[]);
        assert_eq!(g.last().map(|g| g.key), Some(TaskGroupKey::QuickChats));
    }
}

#[cfg(test)]
mod action_tests {
    use super::*;
    use crate::Action;

    fn raw(id: &str, folder: &str, at: Option<u64>) -> RawTaskRow {
        RawTaskRow {
            id: id.into(),
            folder: folder.into(),
            last_activity_ms: at,
            started: true,
            ..RawTaskRow::default()
        }
    }

    fn shell() -> ShellState {
        let mut s = ShellState::new();
        s.apply(Action::AddFolder {
            name: "A".into(),
            path: "/a".into(),
        });
        s
    }

    #[test]
    fn folder_groups_offer_collapse_and_new_task_quick_chats_only_collapse() {
        let s = shell();
        let g = s.task_groups(&[raw("a", "/a", Some(1)), raw("q", "/zzz", Some(2))], &[]);
        let folder = g
            .iter()
            .find(|g| g.key != TaskGroupKey::QuickChats)
            .expect("the one folder has its group");
        assert_eq!(folder.count(), 1);
        assert_eq!(
            folder.actions(),
            vec![TaskGroupAction::Collapse, TaskGroupAction::NewTask]
        );
        let quick = g
            .iter()
            .find(|g| g.key == TaskGroupKey::QuickChats)
            .unwrap();
        assert_eq!(quick.actions(), vec![TaskGroupAction::Collapse]);
        // An empty folder still offers both: its header shows with zero rows.
        let mut empty = ShellState::new();
        empty.apply(Action::AddFolder {
            name: "E".into(),
            path: "/e".into(),
        });
        let empty_group = empty
            .task_groups(&[], &[])
            .into_iter()
            .find(|g| g.key != TaskGroupKey::QuickChats)
            .unwrap();
        assert_eq!(empty_group.count(), 0);
        assert_eq!(empty_group.actions().len(), 2);
    }
}
