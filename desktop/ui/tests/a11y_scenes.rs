//! The accessibility rules that can be a test, over EVERY scene of the shell
//! (`scenes::all()`, one settled runtime each). The checklist is
//! docs/design/desktop/accessibility.md; each rule here carries its number.
//!
//! - A1 every control a keyboard can reach (`Action::Focus`) has a name a
//!   reader can say: a label or its own words, not empty, no hidden character.
//! - A2 no two nodes share a key.
//! - A3 every control a press reaches (`Action::Click`) can also be reached by
//!   the keyboard: no press without a stop.
//! - A4 the keys the model's Tab order names (`focus::order`, from the settled
//!   model) are all in the tree and take focus, and every keyed control of the
//!   tree is in that order, except the two listed groups: the view adds no
//!   stop of its own and drops none, in every scene and not only in the ones
//!   `focus_order.rs` walks with real Tab presses.
//! - A5 a focusable node has a role that names what it is.
//! - A6 no state by colour alone: a tab or a switch says its state in the tree.
//! - A7 a rule can fail: each rule is run against a tree with one fault put in
//!   (an unnamed control, a repeated key, a press with no stop), and must
//!   report it.
//!
//! The scenes are laid out once and shared by the tests (a runtime per scene
//! is the cost; the rules read plain summaries).

mod common;

use std::collections::HashSet;
use std::sync::OnceLock;

use common::{runtime, Tree};
use rune::accesskit::{Action, Node, Role};
use tole_desktop_model::is_hidden_char;
use tole_rune_ui::focus;
use tole_rune_ui::scenes;

/// What the rules read of one node.
#[derive(Debug, Clone)]
struct Info {
    key: Option<String>,
    role: Role,
    name: String,
    /// The node's own label: what a text input must have (a placeholder or a
    /// value is not a name).
    label: String,
    focusable: bool,
    clickable: bool,
    states: bool,
}

/// One scene as the rules see it.
struct Snap {
    scene: &'static str,
    nodes: Vec<Info>,
    /// The keys the model's Tab order names, from the settled model.
    order: Vec<String>,
}

/// The keys that take focus but are not Tab stops of the model's order, and
/// why. A new one must be added here with its reason or the view is wrong.
const NOT_TAB_STOPS: [(&str, &str); 2] = [
    (
        "sidebar-filter-",
        "the status chips are one focus group: one Tab stop, arrow keys inside it",
    ),
    (
        "sidebar-group-new-task-",
        "\"New task\" in a folder header: Tab skips it (tab index -1); a pointer and a reader's \
         press reach it; the keyboard path is the New task page's folder chips",
    ),
];

fn name(tree: &Tree, n: &Node) -> String {
    tree.name(n)
        .or_else(|| n.value().map(str::to_owned))
        .or_else(|| n.placeholder().map(str::to_owned))
        .unwrap_or_default()
}

fn info(tree: &Tree, n: &Node) -> Info {
    Info {
        key: n.author_id().map(str::to_owned),
        role: n.role(),
        name: name(tree, n),
        label: n.label().unwrap_or_default().to_owned(),
        focusable: n.supports_action(Action::Focus),
        clickable: n.supports_action(Action::Click),
        states: n.toggled().is_some() || n.is_selected().is_some(),
    }
}

fn snaps() -> &'static [Snap] {
    static SNAPS: OnceLock<Vec<Snap>> = OnceLock::new();
    SNAPS.get_or_init(|| {
        let all = scenes::all();
        assert!(all.len() > 100, "the scenes were not found: {}", all.len());
        all.into_iter()
            .map(|scene| {
                let rt = runtime(scene.model.clone());
                let tree = Tree::of(&rt);
                // The order of the model as the window holds it after layout:
                // a task page only has its rows once it has been measured.
                let model = &rt.state.shell;
                Snap {
                    scene: scene.name,
                    nodes: tree.walk().into_iter().map(|n| info(&tree, n)).collect(),
                    order: focus::order(model)
                        .iter()
                        .filter_map(|s| focus::key(s, model))
                        .collect(),
                }
            })
            .collect()
    })
}

fn describe(n: &Info) -> String {
    format!("{:?} key={:?}", n.role, n.key)
}

// ---- the rules, each over one snapshot, returning what is wrong ----

fn is_input(role: Role) -> bool {
    matches!(role, Role::TextInput | Role::MultilineTextInput)
}

fn a1(s: &Snap) -> Vec<String> {
    let mut bad = Vec::new();
    for n in s.nodes.iter().filter(|n| n.focusable) {
        if n.name.trim().is_empty() {
            bad.push(format!("a focusable {} has no name", describe(n)));
        }
        if is_input(n.role) && n.label.trim().is_empty() {
            bad.push(format!(
                "a text input {} has no label (its placeholder or value is not a name)",
                describe(n)
            ));
        }
        if n.name.chars().any(is_hidden_char) {
            bad.push(format!(
                "{} is named {:?}, with a hidden character",
                describe(n),
                n.name
            ));
        }
    }
    bad
}

fn a2(s: &Snap) -> Vec<String> {
    let mut seen = HashSet::new();
    s.nodes
        .iter()
        .filter_map(|n| n.key.as_deref())
        .filter(|k| !seen.insert(*k))
        .map(|k| format!("the key {k:?} is on two nodes"))
        .collect()
}

fn a3(s: &Snap) -> Vec<String> {
    (s.nodes.iter())
        .filter(|n| n.clickable && !n.focusable)
        .map(|n| {
            format!(
                "{} takes a press but the keyboard cannot reach it",
                describe(n)
            )
        })
        .collect()
}

fn listed(key: &str) -> bool {
    NOT_TAB_STOPS
        .iter()
        .any(|(prefix, _)| key.starts_with(prefix))
}

fn a4(s: &Snap) -> Vec<String> {
    let mut bad = Vec::new();
    let unique: HashSet<&String> = s.order.iter().collect();
    if unique.len() != s.order.len() {
        bad.push("the order names a key twice".to_owned());
    }
    for key in &s.order {
        match s.nodes.iter().find(|n| n.key.as_deref() == Some(key)) {
            None => bad.push(format!("the order names {key}, which is not drawn")),
            Some(n) if !n.focusable => {
                bad.push(format!("{key} is in the order but cannot take focus"))
            }
            Some(_) => {}
        }
    }
    for n in s.nodes.iter().filter(|n| n.focusable) {
        if let Some(key) = &n.key {
            if !unique.contains(key) && !listed(key) {
                bad.push(format!("{key} takes focus but is not in the model's order"));
            }
        }
    }
    bad
}

fn a5(s: &Snap) -> Vec<String> {
    (s.nodes.iter())
        .filter(|n| n.focusable)
        .filter(|n| {
            matches!(
                n.role,
                Role::GenericContainer | Role::Unknown | Role::Label | Role::Group
            )
        })
        .map(|n| format!("{} takes focus with a role that names nothing", describe(n)))
        .collect()
}

fn a6(s: &Snap) -> Vec<String> {
    (s.nodes.iter())
        .filter(|n| matches!(n.role, Role::Tab | Role::Switch) && !n.states)
        .map(|n| format!("{} does not say its state in the tree", describe(n)))
        .collect()
}

/// A rule: what is wrong in one scene.
type Rule = fn(&Snap) -> Vec<String>;

fn run(rule: Rule) {
    let mut bad = Vec::new();
    for s in snaps() {
        bad.extend(
            rule(s)
                .into_iter()
                .map(|b| format!("scene {}: {b}", s.scene)),
        );
    }
    assert!(
        bad.is_empty(),
        "{} faults, first ones:\n{}",
        bad.len(),
        bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn a1_every_control_the_keyboard_reaches_has_a_name_a_reader_can_say() {
    let seen: usize = snaps()
        .iter()
        .map(|s| s.nodes.iter().filter(|n| n.focusable).count())
        .sum();
    assert!(seen > 1_000, "the rule saw too few controls: {seen}");
    run(a1);
}

#[test]
fn a2_no_two_nodes_of_a_scene_share_a_key() {
    run(a2);
}

#[test]
fn a3_every_press_has_a_keyboard_stop() {
    let seen: usize = snaps()
        .iter()
        .map(|s| s.nodes.iter().filter(|n| n.clickable).count())
        .sum();
    assert!(seen > 1_000, "the rule saw too few presses: {seen}");
    run(a3);
}

#[test]
fn a4_the_models_tab_order_and_the_tree_name_the_same_controls() {
    run(a4);
    // The listed groups are real: each appears in some scene, so the list
    // does not outlive what it excuses.
    for (prefix, why) in NOT_TAB_STOPS {
        let found = snaps().iter().any(|s| {
            (s.nodes.iter())
                .any(|n| n.focusable && n.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        });
        assert!(
            found,
            "no scene draws {prefix}*: remove it from the list ({why})"
        );
    }
}

#[test]
fn a5_a_focusable_node_has_a_role_that_says_what_it_is() {
    run(a5);
}

#[test]
fn a6_a_tab_or_a_switch_says_its_state_in_the_tree() {
    let seen: usize = snaps()
        .iter()
        .map(|s| {
            s.nodes
                .iter()
                .filter(|n| matches!(n.role, Role::Tab | Role::Switch))
                .count()
        })
        .sum();
    assert!(seen > 100, "the rule saw too few tabs and switches: {seen}");
    run(a6);
}

// ---- A7: each rule reports the fault it is for ----

fn clean_snap() -> Snap {
    let node = |key: &str, role: Role, name: &str| Info {
        key: Some(key.to_owned()),
        role,
        name: name.to_owned(),
        label: name.to_owned(),
        focusable: true,
        clickable: true,
        states: true,
    };
    Snap {
        scene: "fixture",
        nodes: vec![
            node("a", Role::Button, "Allow"),
            node("b", Role::Tab, "Waiting"),
        ],
        order: vec!["a".to_owned(), "b".to_owned()],
    }
}

#[test]
fn a7_every_rule_is_quiet_on_a_clean_fixture_and_loud_on_its_fault() {
    let rules: [(&str, Rule); 6] = [
        ("a1", a1),
        ("a2", a2),
        ("a3", a3),
        ("a4", a4),
        ("a5", a5),
        ("a6", a6),
    ];
    for (name, rule) in rules {
        assert!(
            rule(&clean_snap()).is_empty(),
            "{name} is not quiet on a clean fixture"
        );
    }
    let mut unnamed = clean_snap();
    unnamed.nodes[0].name = "  ".into();
    assert_eq!(a1(&unnamed).len(), 1);
    let mut hidden = clean_snap();
    hidden.nodes[0].name = "Al\u{202e}low".into();
    assert_eq!(a1(&hidden).len(), 1);
    // A text input with only a placeholder or a value is not named.
    let mut input = clean_snap();
    input.nodes[0].role = Role::TextInput;
    assert!(a1(&input).is_empty(), "a labelled input is fine");
    input.nodes[0].label = String::new();
    input.nodes[0].name = "Describe the task".into();
    assert_eq!(a1(&input).len(), 1);
    input.nodes[0].role = Role::MultilineTextInput;
    assert_eq!(a1(&input).len(), 1);
    let mut twice = clean_snap();
    twice.nodes[1].key = Some("a".into());
    assert_eq!(a2(&twice).len(), 1);
    let mut no_stop = clean_snap();
    no_stop.nodes[0].focusable = false;
    assert_eq!(a3(&no_stop).len(), 1);
    let mut extra = clean_snap();
    extra.order.pop();
    assert_eq!(a4(&extra).len(), 1);
    let mut missing = clean_snap();
    missing.order.push("gone".into());
    assert_eq!(a4(&missing).len(), 1);
    let mut plain = clean_snap();
    plain.nodes[0].role = Role::GenericContainer;
    assert_eq!(a5(&plain).len(), 1);
    let mut colour = clean_snap();
    colour.nodes[1].states = false;
    assert_eq!(a6(&colour).len(), 1);
}

// ---- A8: the checklist names what exists ----

fn repo(path: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

/// Whether `text` has a live `fn <name>(` with `#[test]` among the attribute
/// lines right above it: a commented-out function, or one that is not a test,
/// does not count.
fn names_a_test(text: &str, name: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let head = format!("fn {name}(");
    lines.iter().enumerate().any(|(i, l)| {
        l.starts_with(&head)
            && lines[..i]
                .iter()
                .rev()
                .take_while(|a| a.starts_with("#["))
                .any(|a| *a == "#[test]")
    })
}

/// A row of the rules table: "| A1 |" or "| C2 |".
fn is_rule_row(line: &str) -> bool {
    let mut c = line.strip_prefix("| ").unwrap_or("").chars();
    matches!(c.next(), Some('A' | 'C')) && c.next().is_some_and(|d| d.is_ascii_digit())
}

/// The words between backticks on a line, in order.
fn ticks(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

/// The text under the heading that starts with `## <heading>`, up to the next.
fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = format!("## {heading}");
    let from = doc
        .find(&start)
        .unwrap_or_else(|| panic!("no section {heading}"));
    let rest = &doc[from + start.len()..];
    rest.split("\n## ").next().unwrap_or(rest)
}

#[test]
fn a8_the_checklist_names_what_exists() {
    let doc = std::fs::read_to_string(repo("docs/design/desktop/accessibility.md"))
        .expect("the checklist");
    // Every rule row names a test that is in the file it names.
    let rules: Vec<&str> = (doc.lines()).filter(|l| is_rule_row(l)).collect();
    assert!(rules.len() >= 10, "{} rule rows", rules.len());
    for row in rules {
        let t = ticks(row);
        // The test and the file are the last two ticked items of the row; the
        // rule text before them may tick words of its own.
        let n = t.len();
        let (test, file) = (
            n.checked_sub(2).map_or("", |i| t[i]),
            n.checked_sub(1).map_or("", |i| t[i]),
        );
        let text =
            std::fs::read_to_string(repo(file)).unwrap_or_else(|_| panic!("{row}: no file {file}"));
        assert!(
            names_a_test(&text, test),
            "{row}: no #[test] fn {test} in {file}"
        );
    }
    // Every page has a focus-order section, by the words of the string table.
    let order = section(&doc, "2. Focus order per page");
    for s in tole_desktop_model::Section::RAIL {
        let heading = format!("### {}", tole_desktop_model::strings::section_label(s));
        assert!(
            order.contains(&heading),
            "no focus-order section {heading:?}"
        );
    }
    assert!(
        order.contains("### Task view"),
        "no focus-order section for the task view"
    );
    // Every icon-only control listed is drawn, with a name, by some scene.
    let rows: Vec<&str> = (section(&doc, "3. Labels for icon-only controls").lines())
        .filter(|l| l.starts_with("| `"))
        .collect();
    assert!(rows.len() >= 5, "{} icon-only rows", rows.len());
    for row in rows {
        let key = ticks(row)[0];
        let drawn = |k: &str| match key.strip_suffix('*') {
            Some(prefix) => k.starts_with(prefix),
            None => k == key,
        };
        let found = snaps().iter().any(|s| {
            (s.nodes.iter())
                .any(|n| n.key.as_deref().is_some_and(drawn) && !n.name.trim().is_empty())
        });
        assert!(found, "no scene draws a named {key}");
    }
}

#[test]
fn a8_a_named_test_must_be_a_live_test_function() {
    let live = "#[test]\nfn a_rule() {}\n";
    assert!(names_a_test(live, "a_rule"));
    // Other attributes between the test attribute and the function are fine.
    assert!(names_a_test("#[test]\n#[ignore]\nfn a_rule() {}", "a_rule"));
    // Not a test, commented out, only named in a comment, or another function.
    assert!(!names_a_test("fn a_rule() {}\n", "a_rule"));
    assert!(!names_a_test("// #[test]\n// fn a_rule() {}\n", "a_rule"));
    assert!(!names_a_test("#[test]\n// fn a_rule() {}\n", "a_rule"));
    assert!(!names_a_test("#[test]\nfn a_rule_two() {}\n", "a_rule"));
    assert!(!names_a_test(
        "#[test]\nfn other() {}\nfn a_rule() {}\n",
        "a_rule"
    ));
}
