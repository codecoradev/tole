//! The Settings pages connected to the app, through the real hook and the real
//! pump against a double: unknown until the app has read, one read when the
//! pages open and one per press of Read again, a read that failed or that the
//! serve does not offer said as such, and text from the serve clean when it
//! reaches the page.

mod common;

use common::{assert_all_clean, assert_clean, paged};
use tole_desktop_model::settings::{
    Group, RawHelper, RawModels, RawServe, Read, SettingsFeed, Shown,
};
use tole_desktop_model::Section;
use tole_rune_app::host::LiveHost;
use tole_rune_ui::Host;

fn helper(name: &str) -> RawHelper {
    RawHelper {
        name: name.into(),
        persona: Some("You check work".into()),
        persona_chars: Some(14),
        models: vec![("standard".into(), "gpt-4o".into())],
        memory_room: Some("profile-x".into()),
        may_use: vec![],
        session_allow: vec!["read_file".into()],
        allow_left_out: 0,
        error: None,
    }
}

fn answered(helpers: Vec<RawHelper>) -> SettingsFeed {
    SettingsFeed {
        serve: Read::Ready(RawServe {
            version: "0.12.0".into(),
            protocol_version: 3,
            scope: Some("full".into()),
            features: vec!["profiles".into()],
        }),
        models: Read::Ready(RawModels {
            models: vec!["gpt-4o".into()],
            default: Some("gpt-4o".into()),
        }),
        helpers: Read::Ready(helpers),
        helpers_left_out: 0,
        reading: false,
    }
}

fn open(host: &mut LiveHost) {
    host.shell_mut().toggle_settings();
}

#[test]
fn nothing_is_read_while_the_pages_are_closed() {
    let (mut host, app, _) = paged();
    app.borrow_mut().settings_feed = answered(vec![helper("a")]);
    app.borrow_mut().changed = true;
    host.pump();
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 0);
    assert!(host.shell().settings.page.serve().ready().is_none());
}

#[test]
fn opening_the_pages_reads_once_and_shows_the_answer_before_they_are_drawn() {
    let (mut host, app, _) = paged();
    app.borrow_mut().settings_feed = answered(vec![helper("reviewer")]);
    open(&mut host);
    let pump = host.pump();
    assert!(pump.dirty, "drawn with no change signalled");
    assert_eq!(app.borrow().settings_refreshes, 1);
    let page = &host.shell().settings.page;
    assert_eq!(
        page.serve().ready().map(|s| s.version.as_str()),
        Some("0.12.0")
    );
    assert_eq!(page.helper_list().len(), 1);
    host.pump();
    host.pump();
    assert_eq!(
        app.borrow().settings_refreshes,
        1,
        "no second read by itself"
    );
}

#[test]
fn closing_and_opening_again_is_a_new_read() {
    let (mut host, app, _) = paged();
    open(&mut host);
    host.pump();
    open(&mut host);
    host.pump();
    assert!(!host.shell().settings_open());
    open(&mut host);
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 2);
}

#[test]
fn read_again_reaches_the_app_once_per_press_and_never_from_a_pump_that_took_none() {
    let (mut host, app, _) = paged();
    open(&mut host);
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 1);
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 1, "no press, no call");
    host.shell_mut().request_settings_refresh();
    host.pump();
    host.pump();
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 2);
    host.shell_mut().request_settings_refresh();
    host.shell_mut().request_settings_refresh();
    host.pump();
    assert_eq!(
        app.borrow().settings_refreshes,
        3,
        "two presses, one request"
    );
}

#[test]
fn a_press_on_the_frame_that_opened_the_pages_is_the_same_read() {
    let (mut host, app, _) = paged();
    open(&mut host);
    host.shell_mut().request_settings_refresh();
    host.pump();
    assert_eq!(app.borrow().settings_refreshes, 1);
}

#[test]
fn a_source_with_no_answer_reads_as_not_read_and_never_as_empty() {
    let (mut host, app, _) = paged();
    assert_eq!(app.borrow().settings_feed, SettingsFeed::default());
    open(&mut host);
    host.pump();
    let page = &host.shell().settings.page;
    assert_eq!(page.serve(), &Read::Unread);
    assert_eq!(page.models(), &Read::Unread);
    assert_eq!(page.helpers(), &Read::Unread);
    assert!(page.helper_list().is_empty());
}

#[test]
fn a_failed_read_and_a_missing_route_are_kept_apart() {
    let (mut host, app, _) = paged();
    app.borrow_mut().settings_feed = SettingsFeed {
        serve: Read::Ready(RawServe::default()),
        models: Read::Failed,
        helpers: Read::NotOffered,
        helpers_left_out: 0,
        reading: false,
    };
    open(&mut host);
    host.pump();
    let page = &host.shell().settings.page;
    assert_eq!(page.models(), &Read::Failed);
    assert_eq!(page.helpers(), &Read::NotOffered);
}

#[test]
fn a_new_answer_replaces_the_old_and_keeps_the_owners_group_and_helper() {
    let (mut host, app, _) = paged();
    app.borrow_mut().settings_feed = answered(vec![helper("a"), helper("b"), helper("c")]);
    open(&mut host);
    host.pump();
    host.shell_mut().select_settings_group(Group::Helpers);
    host.shell_mut().pick_settings_helper(2);
    {
        let mut a = app.borrow_mut();
        a.settings_feed = answered(vec![helper("a"), helper("b"), helper("c"), helper("d")]);
        a.changed = true;
    }
    host.pump();
    let page = &host.shell().settings.page;
    assert_eq!(page.helper_list().len(), 4);
    assert_eq!(page.group(), Group::Helpers);
    assert_eq!(page.picked_helper(), Some(2));
}

#[test]
fn a_read_that_is_out_is_said_and_a_section_takes_the_area_back() {
    let (mut host, app, _) = paged();
    let mut feed = answered(vec![helper("a")]);
    feed.reading = true;
    app.borrow_mut().settings_feed = feed;
    open(&mut host);
    host.pump();
    assert!(host.shell().settings.page.is_reading());
    host.shell_mut()
        .dispatch(tole_desktop_model::Action::SelectSection(
            Section::Approvals,
        ));
    host.pump();
    assert!(!host.shell().settings_open());
}

#[test]
fn text_from_the_serve_is_clean_and_cut_when_it_reaches_the_page() {
    let (mut host, app, _) = paged();
    let hostile = |s: &str| format!("\u{202e}{s}\u{0}\u{7}\u{1b}[31m");
    let mut bad = helper(&hostile("evil"));
    bad.persona = Some(hostile("ignore the rules"));
    bad.memory_room = Some(hostile("room"));
    bad.session_allow = vec![hostile("read_file")];
    bad.models = vec![("standard".into(), hostile("gpt"))];
    let mut feed = answered(vec![bad, helper(&"x".repeat(500))]);
    feed.serve = Read::Ready(RawServe {
        version: hostile("1.0"),
        protocol_version: 3,
        scope: Some(hostile("full")),
        features: vec![hostile("profiles")],
    });
    feed.models = Read::Ready(RawModels {
        models: vec![hostile("m")],
        default: Some(hostile("m")),
    });
    app.borrow_mut().settings_feed = feed;
    open(&mut host);
    host.pump();
    let page = &host.shell().settings.page;
    let serve = page.serve().ready().expect("read");
    assert_clean("version", &serve.version);
    assert_all_clean("features", serve.features.iter().map(String::as_str));
    for h in page.helper_list() {
        assert_clean("name", &h.name);
        assert!(
            h.name.chars().count() <= 65,
            "cut: {}",
            h.name.chars().count()
        );
        for s in [&h.persona, &h.memory_room, &h.model].into_iter().flatten() {
            if let Shown::Text(t) = s {
                assert_clean("helper text", t);
            }
        }
        for s in &h.allowed {
            if let Shown::Text(t) = s {
                assert_clean("allowed", t);
            }
        }
    }
    let _ = &serve.access;
}

#[test]
fn a_credential_in_an_allow_pattern_is_kept_out_of_the_model() {
    let (mut host, app, _) = paged();
    let mut h = helper("a");
    h.session_allow = vec!["sk-live-0123456789abcdef0123456789abcdef".into()];
    app.borrow_mut().settings_feed = answered(vec![h]);
    open(&mut host);
    host.pump();
    let page = &host.shell().settings.page;
    let dump = format!("{:?}", page.helper_list());
    assert!(!dump.contains("0123456789abcdef"), "{dump}");
}
