//! Hostile text on the Skills and Connected tools page. A skill's or tool's
//! name, a draft's words, a state sentence and a server's notes come from
//! outside the window. The model cleans and cuts them (`plain::printable`);
//! the page draws what the model let through and adds no text of its own around
//! it that could pass for the owner's. The corpus is the `skills-tab-hostile`
//! and `tools-tab-hostile` scenes: bidirectional overrides, zero-width
//! characters, control characters and escapes inside names, descriptions,
//! warnings, hashes, states and notes, a long tail on each, and words that
//! pretend to be the page's own.

mod common;

use common::{runtime, Tree};
use rune::accesskit::Role;
use tole_desktop_model::strings::skills as words;
use tole_desktop_model::{ReviewItem, Tab};
use tole_rune_ui::skills::keys::{self, Group};
use tole_rune_ui::{scenes, ShellModel};

fn scene(name: &str) -> ShellModel {
    scenes::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .model
}

/// A character an owner must never be handed from outside text, exactly what
/// the model's `printable` removes or turns into a space: a control
/// character, the line and paragraph separators, a bidirectional mark,
/// override or isolate (U+061C, U+200E, U+200F, U+202A..U+202E,
/// U+2066..U+2069), a zero-width character (U+200B..U+200D), the word joiner
/// (U+2060) and the byte order mark. U+2061..U+2064 (invisible operators) are
/// not in the model's set, so they are not in this one.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'
            | '\u{2066}'..='\u{2069}' | '\u{61c}' | '\u{feff}' | '\u{2028}' | '\u{2029}')
}

/// Every word the tree holds for the scene, with no hidden character in it.
fn assert_clean(name: &str) -> Tree {
    let rt = runtime(scene(name));
    let tree = Tree::of(&rt);
    let all = tree.words();
    assert!(all.len() > 10, "{name}: the page drew its words");
    for w in &all {
        assert!(
            !w.chars().any(is_hidden),
            "{name}: a hidden character in {w:?}"
        );
    }
    tree
}

#[test]
fn the_corpus_really_holds_what_the_model_must_clean() {
    // The scenes are data: the raw corpus is in their source, the page state
    // holds the model's cleaned form of it, so the guard below is not vacuous.
    let page = scene("skills-tab-hostile").skills.pane.page;
    assert!(!page.skills.review.is_empty() && page.skills.review[0].tainted);
    assert!(!page.tools.is_empty() && !page.tools_notes.is_empty());
    // The model cut the name the corpus made too long, and marked the cut.
    let name = &page.skills.approved[0].name;
    assert_eq!(name.chars().count(), 80);
    assert!(name.ends_with('\u{2026}'));
    assert!(is_hidden('\u{202e}') && is_hidden('\u{200b}') && is_hidden('\u{0}'));
    assert!(!is_hidden('a'));
    let long = page.skills.review[0]
        .description
        .as_deref()
        .map_or(0, |d| d.chars().count());
    assert!(long > 100, "the draft's words are long: {long}");
}

#[test]
fn the_skills_tab_draws_no_hidden_character_and_cuts_every_name() {
    let tree = assert_clean("skills-tab-hostile");
    let m = scene("skills-tab-hostile");
    let skills = &m.skills.pane.page.skills;
    for (group, count) in [
        (Group::Review, skills.review.len()),
        (Group::Approved, skills.approved.len()),
        (Group::Blocked, skills.blocked.len()),
        (Group::Archived, skills.archived.len()),
    ] {
        assert!(count > 0, "{group:?}");
        for at in 0..count {
            let name = tree
                .name(tree.key(&keys::card(group, at)).expect("a card"))
                .expect("a name");
            assert!(name.chars().count() <= 80, "{group:?} {at}: {}", name.len());
        }
    }
    // Every word the tree holds is cut to what the model keeps: the longest
    // field is 300 characters, plus a quote or a short template around it.
    for w in tree.words() {
        assert!(w.chars().count() <= 400, "{} characters: {w:.60}", w.len());
    }
}

#[test]
fn a_drafts_words_are_quoted_and_cut_and_the_cards_own_line_stays_the_pages() {
    let tree = assert_clean("skills-tab-hostile");
    let m = scene("skills-tab-hostile");
    let draft: &ReviewItem = &m.skills.pane.page.skills.review[0];
    let own = draft.description.as_deref().unwrap();
    let all = tree.words();
    assert!(all.contains(&words::quoted(own)));
    assert!(
        !all.iter().any(|w| w == own),
        "never drawn bare, where it could pass for the page's sentence"
    );
    assert!(all.iter().any(|w| w == words::DRAFT_SUGGESTED));
    assert!(all.iter().any(|w| w == words::TAINTED_WARNING));
    assert!(draft.needs_care());
    // A card named like the page's own words is still a card with a name.
    let node = tree.key(&keys::card(Group::Review, 0)).unwrap();
    assert_eq!(node.role(), Role::ListItem);
    assert_eq!(
        node.description(),
        Some(words::review_tag(draft.reason)),
        "the state is the page's word, not the draft's"
    );
}

#[test]
fn the_tools_tab_draws_no_hidden_character_and_keeps_the_trust_words_the_pages_own() {
    let tree = assert_clean("tools-tab-hostile");
    let m = scene("tools-tab-hostile");
    let page = &m.skills.pane.page;
    assert_eq!(page.tab, Tab::ConnectedTools);
    for (at, tool) in page.tools.iter().enumerate() {
        let node = tree.key(&keys::tool_card(at)).expect("a card");
        assert!(tree.name(node).unwrap().chars().count() <= 80);
        // The trust is the model's reading of the word and the sentence
        // together: hostile sentences never make a tool trusted by accident.
        assert_eq!(node.description(), Some(words::trust_label(tool.trust)));
    }
    let trusted = page
        .tools
        .iter()
        .filter(|t| t.trust == tole_desktop_model::ToolTrust::Trusted)
        .count();
    assert_eq!(trusted, 1, "only the tool whose word and sentence agree");
    let notes = tree.key(keys::PARTIAL).expect("the hostile note");
    assert_eq!(tree.name(notes).as_deref(), Some(words::PARTIAL));
}

#[test]
fn a_failure_with_hostile_words_is_cleaned_by_the_model_and_drawn_as_it_comes() {
    let mut m = scene("skills-tab-hostile");
    let raw = format!("no\u{202e}route\u{0}{}", "y".repeat(500));
    m.skills.pane.page.skills_failed(&raw);
    let rt = runtime(m);
    let tree = Tree::of(&rt);
    let node = tree.key(keys::FAILED).expect("the failure");
    let why = node.description().expect("its words");
    assert!(!why.chars().any(is_hidden));
    assert!(why.chars().count() <= 200, "{}", why.chars().count());
    assert!(
        tree.with_role(Role::ListItem).is_empty(),
        "no row under a failure"
    );
}
