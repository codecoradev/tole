//! A headless Rune runtime around the shell, and a reader of its accessibility
//! tree. Shared by the test files of this crate (each includes it with
//! `mod common;`, so an item one file does not use is not dead code).
#![allow(dead_code)]

use rune::accesskit::{Action, Node, NodeId, Role, TreeUpdate};
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use tole_rune_ui::{shell, Host, ShellModel};

/// The window the tests lay out (logical points).
pub const VIEWPORT: (f32, f32) = (1200.0, 780.0);

/// A host state: the shell and nothing else.
pub struct App {
    pub shell: ShellModel,
}

impl Host for App {
    fn shell(&self) -> &ShellModel {
        &self.shell
    }

    fn shell_mut(&mut self) -> &mut ShellModel {
        &mut self.shell
    }
}

/// The shell as the tests see it.
pub fn view(app: &App, _: &mut Cx<App>) -> El {
    shell::shell::<App>(&app.shell)
}

/// A runtime showing `shell`, settled, with Tab visiting controls.
pub fn runtime(shell: ShellModel) -> Runtime<App> {
    let mut rt = Runtime::new(App { shell }, view, VIEWPORT, Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    rt.set_tab_visits_controls(true);
    settle(&mut rt);
    rt
}

/// Frames until nothing more changes (a press needs a frame or two).
pub fn settle(rt: &mut Runtime<App>) {
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
}

/// One press of Tab (or Shift+Tab), then a frame.
pub fn tab(rt: &mut Runtime<App>, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt);
}

/// A press on the element keyed `key`, the way a reader's "click" does.
pub fn press(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Click, None),
        "no element keyed {key} took the click"
    );
    settle(rt);
}

/// Moves keyboard focus to the element keyed `key`, the way a reader's
/// "focus" does.
pub fn focus(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Focus, None),
        "no element keyed {key} took the focus"
    );
    settle(rt);
}

/// The accessibility tree of a runtime, read by key, role and name.
pub struct Tree(pub TreeUpdate);

impl Tree {
    pub fn of(rt: &Runtime<App>) -> Tree {
        Tree(rt.accessibility_tree())
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        self.0.nodes.iter().find(|(i, _)| *i == id).map(|(_, n)| n)
    }

    /// The element keyed `key`.
    pub fn key(&self, key: &str) -> Option<&Node> {
        self.0
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(key))
            .map(|(_, n)| n)
    }

    /// Every node in the order a reader walks them.
    pub fn walk(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        let root = self.0.tree.as_ref().map(|t| t.root);
        if let Some(root) = root {
            self.visit(root, &mut out);
        }
        out
    }

    fn visit<'a>(&'a self, id: NodeId, out: &mut Vec<&'a Node>) {
        if let Some(n) = self.node(id) {
            out.push(n);
            for c in n.children() {
                self.visit(*c, out);
            }
        }
    }

    /// The name a reader hears: the label, or a text's own words.
    pub fn name(&self, n: &Node) -> Option<String> {
        if let Some(l) = n.label() {
            return Some(l.to_owned());
        }
        if n.role() == Role::Label {
            return n.value().map(str::to_owned);
        }
        None
    }

    /// The name of the element keyed `key`.
    pub fn name_of(&self, key: &str) -> Option<String> {
        self.key(key).and_then(|n| self.name(n))
    }

    /// The nodes of a role, in reading order.
    pub fn with_role(&self, role: Role) -> Vec<&Node> {
        self.walk()
            .into_iter()
            .filter(|n| n.role() == role)
            .collect()
    }

    /// The key of the focused element, if it has one.
    pub fn focused_key(&self) -> Option<String> {
        self.node(self.0.focus)
            .and_then(|n| n.author_id())
            .map(str::to_owned)
    }

    /// Every word the tree holds: names, descriptions and texts.
    pub fn words(&self) -> Vec<String> {
        self.words_of(self.walk())
    }

    /// The words of the element keyed `key` and everything inside it.
    pub fn words_under(&self, key: &str) -> Vec<String> {
        let mut nodes = Vec::new();
        let at = self
            .0
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(key));
        if let Some((id, _)) = at {
            self.visit(*id, &mut nodes);
        }
        self.words_of(nodes)
    }

    fn words_of(&self, nodes: Vec<&Node>) -> Vec<String> {
        let mut out = Vec::new();
        for n in nodes {
            out.extend(self.name(n));
            out.extend(n.description().map(str::to_owned));
            out.extend(n.value().map(str::to_owned));
        }
        out
    }
}
