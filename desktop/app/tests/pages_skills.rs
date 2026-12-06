//! The Skills and tools page connected to the app, through the real hook and the
//! real pump against a double: the driver's page in (only for the page that is
//! shown), Refresh out once per press, a source with no page, hostile text, and
//! one whole round.

mod common;

use common::paged;
use tole_desktop_model::{
    is_hidden_char, Action, Badge, Load, RawDraft, RawTool, Section, SkillsPane, Tab,
};
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

fn tool(name: &str, trust: &str) -> RawTool {
    RawTool {
        trust: trust.into(),
        name: name.into(),
        state: "unapproved".into(),
        tier: "user".into(),
        source: None,
        version: None,
        approved_at: None,
        secrets: vec![],
        sandbox: "none".into(),
    }
}

fn draft(id: &str, name: &str) -> RawDraft {
    RawDraft {
        id: id.into(),
        name: name.into(),
        description: "does a thing".into(),
        created_at: "2026-11-20T10:00:00Z".into(),
        hash: "abc".into(),
        tainted: false,
        warnings: vec![],
        nearest: None,
    }
}

/// A page the driver read completely: `drafts` wait for review, `tools` listed.
fn read(drafts: Vec<RawDraft>, tools: Vec<RawTool>) -> SkillsPane {
    let mut pane = SkillsPane::default();
    pane.page.skills_loaded(vec![], drafts, vec![], vec![]);
    pane.page.tools_loaded(tools, vec![], false);
    pane
}

fn open_page(host: &mut LiveHost) {
    host.shell_mut()
        .dispatch(Action::SelectSection(Section::SkillsAndTools));
}

#[test]
fn the_page_is_read_when_it_is_opened_and_not_while_another_page_is_shown() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(
            vec![draft("d1", "tidy"), draft("d2", "sort")],
            vec![tool("cora", "not_trusted")],
        ));
        a.changed = true;
    }
    host.pump();
    assert_eq!(
        host.shell().skills.pane.page.skills_load,
        Load::Idle,
        "the home page is shown: nothing of it was read"
    );

    open_page(&mut host);
    let pump = host.pump();
    assert!(pump.dirty, "read before it is drawn, with no change");
    let pane = &host.shell().skills.pane;
    assert_eq!(pane.page.skills_load, Load::Ready);
    assert_eq!(pane.page.tools.len(), 1);
    assert_eq!(
        host.shell().state.skills_new,
        Badge::Count(3),
        "the count is the model's rule over both tabs"
    );
}

#[test]
fn a_new_read_replaces_the_page_and_keeps_the_tab_the_owner_chose() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(vec![draft("d1", "tidy")], vec![]));
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    host.shell_mut().select_skills_tab(Tab::ConnectedTools);
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(vec![], vec![tool("cora", "not_trusted")]));
        a.changed = true;
    }
    host.pump();
    let pane = &host.shell().skills.pane;
    assert_eq!(pane.page.tab, Tab::ConnectedTools);
    assert_eq!(pane.page.tools.len(), 1);
    assert_eq!(host.shell().state.skills_new, Badge::Count(1));
}

#[test]
fn a_source_with_no_page_reads_as_not_read_and_never_as_empty() {
    let (mut host, app, _) = paged();
    assert!(app.borrow().skills_pane.is_none());
    open_page(&mut host);
    host.pump();
    let m = host.shell();
    assert_eq!(m.skills.pane.page.skills_load, Load::Idle);
    assert_eq!(m.skills.pane.page.tools_load, Load::Idle);
    assert_eq!(m.state.skills_new, Badge::Unknown, "never a zero");
}

#[test]
fn a_page_still_being_read_is_what_the_driver_says() {
    let (mut host, app, _) = paged();
    {
        let mut a = app.borrow_mut();
        let mut pane = read(vec![], vec![]);
        pane.skills_loading = true;
        a.skills_pane = Some(pane);
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    assert!(host.shell().skills.pane.refreshing());
}

#[test]
fn refresh_reaches_the_app_once_per_press_and_never_from_a_pump_that_took_none() {
    let (mut host, app, _) = paged();
    open_page(&mut host);
    host.pump();
    host.pump();
    assert_eq!(app.borrow().skills_refreshes, 0, "no press, no call");
    host.shell_mut().request_skills_refresh();
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(app.borrow().skills_refreshes, 1);
    // Two presses before the next pump are one request, as the page records it.
    host.shell_mut().request_skills_refresh();
    host.shell_mut().request_skills_refresh();
    host.pump();
    assert_eq!(app.borrow().skills_refreshes, 2);
}

#[test]
fn text_from_the_serve_is_clean_when_it_reaches_the_page() {
    let (mut host, app, _) = paged();
    let mut bad_tool = tool("\u{202e}cora\u{0}\nevil\u{7}", "not_trusted");
    bad_tool.source = Some("\u{0}https://evil\u{202e}".into());
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(
            vec![draft("d1", "\u{202e}tidy\u{0}\nup")],
            vec![bad_tool],
        ));
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    let page = &host.shell().skills.pane.page;
    let tool_text = format!("{:?}", page.tools);
    let skill_text = format!("{:?}", page.skills);
    for text in [&tool_text, &skill_text] {
        assert!(
            !text.contains('\u{202e}') && !text.contains('\u{0}') && !text.contains('\u{7}'),
            "{text}"
        );
    }
    assert!(!page.tools[0].name.chars().any(is_hidden_char));
}

#[test]
fn a_whole_round_the_page_is_read_refresh_is_pressed_and_the_new_read_shows() {
    let (mut host, app, _) = paged();
    open_page(&mut host);
    host.pump();
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(vec![draft("d1", "tidy")], vec![]));
        a.skills = Badge::Count(1);
        a.changed = true;
    }
    host.pump();
    assert_eq!(host.shell().state.skills_new, Badge::Count(1));

    host.shell_mut().request_skills_refresh();
    host.pump();
    assert_eq!(app.borrow().skills_refreshes, 1);
    // The driver is reading again, then has two drafts.
    {
        let mut a = app.borrow_mut();
        let mut pane = read(vec![draft("d1", "tidy"), draft("d2", "sort")], vec![]);
        pane.skills_loading = true;
        a.skills_pane = Some(pane);
        a.changed = true;
    }
    host.pump();
    assert!(host.shell().skills.pane.refreshing(), "Refresh says so");
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(vec![draft("d1", "tidy"), draft("d2", "sort")], vec![]));
        a.changed = true;
    }
    host.pump();
    assert!(!host.shell().skills.pane.refreshing());
    assert_eq!(host.shell().state.skills_new, Badge::Count(2));
    assert_eq!(app.borrow().skills_refreshes, 1, "still one call");
}
