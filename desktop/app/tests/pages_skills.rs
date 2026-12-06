//! The Skills and tools page connected to the app, through the real hook and the
//! real pump against a double: the driver's page in (only for the page that is
//! shown), Refresh out once per press, a source with no page, hostile text, and
//! one whole round.

mod common;

use common::{assert_all_clean, assert_clean, paged};
use tole_desktop_model::{Action, Badge, Load, RawDraft, RawTool, Section, SkillsPane, Tab};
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
    let hostile = |s: &str| format!("\u{202e}{s}\u{0}\u{7}");
    let mut bad_tool = tool(&hostile("cora"), "not_trusted");
    bad_tool.source = Some(hostile("https://evil"));
    bad_tool.version = Some(hostile("1.2"));
    bad_tool.secrets = vec![hostile("API_KEY")];
    bad_tool.sandbox = hostile("strict");
    bad_tool.state = hostile("unapproved");
    bad_tool.tier = hostile("user");
    bad_tool.approved_at = Some(hostile("2026-11-20"));
    let mut bad_draft = draft("d1", &hostile("tidy up"));
    bad_draft.description = hostile("does a thing");
    bad_draft.warnings = vec![hostile("reads the network")];
    bad_draft.nearest = Some(hostile("tidy"));
    bad_draft.created_at = hostile("2026-11-20T10:00:00Z");
    bad_draft.hash = hostile("abc");
    {
        let mut a = app.borrow_mut();
        a.skills_pane = Some(read(vec![bad_draft], vec![bad_tool]));
        a.changed = true;
    }
    open_page(&mut host);
    host.pump();
    let page = &host.shell().skills.pane.page;
    assert_eq!((page.tools.len(), page.skills.review.len()), (1, 1));
    let t = &page.tools[0];
    assert_clean("tool name", &t.name);
    assert_clean("tool source", t.source.as_deref().expect("a source"));
    assert_clean("tool version", t.version.as_deref().expect("a version"));
    assert_clean(
        "tool approved_at",
        t.approved_at.as_deref().expect("a date"),
    );
    assert_all_clean("tool secrets", t.secrets.iter().map(String::as_str));
    assert_all_clean(
        "tool text",
        [t.state.as_str(), t.tier.as_str(), t.sandbox.as_str()],
    );
    let d = &page.skills.review[0];
    assert_clean("draft name", &d.name);
    assert_clean("draft description", d.description.as_deref().expect("one"));
    assert_all_clean("draft warnings", d.warnings.iter().map(String::as_str));
    assert_clean("draft created_at", d.created_at.as_deref().expect("a date"));
    assert_clean("draft hash", d.hash.as_deref().expect("a hash"));
    assert_clean("draft nearest", d.nearest.as_deref().expect("one"));
    assert_all_clean("draft ids", d.draft_id.iter().map(String::as_str));
    assert!(
        t.name.contains("cora") && d.name.contains("tidy"),
        "cleaned, not dropped"
    );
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
