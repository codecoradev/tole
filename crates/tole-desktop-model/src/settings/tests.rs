use super::*;
use crate::ShellState;

pub(super) fn helper(name: &str) -> RawHelper {
    RawHelper {
        name: name.to_owned(),
        persona: Some("You check finished work".to_owned()),
        persona_chars: Some(120),
        models: vec![
            ("standard".to_owned(), "gpt-4o".to_owned()),
            ("advisor".to_owned(), "o3-mini".to_owned()),
            ("default".to_owned(), "standard".to_owned()),
        ],
        memory_room: Some(format!("profile-{name}")),
        may_use: vec!["read_file".to_owned()],
        session_allow: vec!["read_file".to_owned(), "mcp:nginjen:*".to_owned()],
        allow_left_out: 0,
        error: None,
    }
}

pub(super) fn serve() -> RawServe {
    RawServe {
        version: "0.12.0".to_owned(),
        protocol_version: 3,
        scope: Some("full".to_owned()),
        features: vec!["entries".to_owned(), "profiles".to_owned()],
    }
}

pub(super) fn read_all(helpers: Vec<RawHelper>) -> SettingsFeed {
    SettingsFeed {
        serve: Read::Ready(serve()),
        models: Read::Ready(RawModels {
            models: vec!["gpt-4o".to_owned(), "o3-mini".to_owned()],
            default: Some("gpt-4o".to_owned()),
        }),
        helpers: Read::Ready(helpers),
        helpers_left_out: 0,
        reading: false,
    }
}

pub(super) fn state(helpers: Vec<RawHelper>) -> SettingsState {
    let mut s = SettingsState::new();
    s.adopt(&read_all(helpers));
    s
}

pub(super) fn around(shell: &ShellState) -> Around<'_> {
    Around { shell, usage: None }
}

pub(super) fn card_words(cards: &[Card]) -> Vec<String> {
    let mut out = Vec::new();
    for c in cards {
        out.extend(c.title.clone());
        out.extend(c.lead.clone());
        out.extend(c.note.clone());
        out.extend(c.bullets.clone());
        for r in &c.rows {
            out.push(r.label.clone());
            out.extend(r.cell.words().map(str::to_owned));
            out.extend(r.note.clone());
            out.extend(r.tag.clone());
        }
    }
    out
}

pub(super) fn all_words(s: &SettingsState, shell: &ShellState) -> Vec<String> {
    let mut out = Vec::new();
    for g in Group::ALL {
        out.extend(card_words(&s.cards(g, around(shell))));
    }
    out.extend(
        s.helper_entries()
            .into_iter()
            .flat_map(|e| [e.name, e.line]),
    );
    if let Some(d) = s.helper_detail() {
        out.push(d.name);
        out.extend(card_words(&d.cards));
    }
    out
}

#[test]
fn the_pages_open_on_the_last_group_and_close_without_forgetting_it() {
    let mut s = SettingsState::new();
    assert!(!s.is_open());
    assert_eq!(s.group(), Group::General);
    s.open(Some(Group::Safety));
    assert!(s.is_open());
    assert_eq!(s.group(), Group::Safety);
    s.select_group(Group::Usage);
    s.close();
    assert!(!s.is_open());
    s.open(None);
    assert_eq!(s.group(), Group::Usage, "the gear opens where it was left");
}

#[test]
fn tab_visits_the_groups_then_read_again_then_the_helpers_of_the_helpers_group() {
    let mut s = state(vec![helper("planner"), helper("skeptic")]);
    assert!(s.stops().is_empty(), "a closed page has no stop");
    s.open(Some(Group::General));
    let mut want: Vec<SettingsStop> = Group::ALL.map(SettingsStop::Group).to_vec();
    want.push(SettingsStop::Refresh);
    assert_eq!(s.stops(), want);
    s.select_group(Group::Helpers);
    want.extend([SettingsStop::Helper(0), SettingsStop::Helper(1)]);
    assert_eq!(s.stops(), want);
}

#[test]
fn the_pick_is_kept_by_name_across_reads_and_a_missing_place_is_ignored() {
    let mut s = state(vec![helper("planner"), helper("skeptic")]);
    assert_eq!(s.picked_helper(), Some(0), "the first until one is picked");
    assert!(s.pick_helper(1));
    assert!(!s.pick_helper(9));
    assert_eq!(s.picked_helper(), Some(1));
    // A read that reorders the list keeps the pick on the same helper.
    s.adopt(&read_all(vec![helper("skeptic"), helper("planner")]));
    assert_eq!(s.picked_helper(), Some(0));
    assert_eq!(s.helper_detail().unwrap().name, "skeptic");
    // A read without it falls back to the first.
    s.adopt(&read_all(vec![helper("planner")]));
    assert_eq!(s.picked_helper(), Some(0));
    assert_eq!(s.helper_detail().unwrap().name, "planner");
}

#[test]
fn helpers_whose_names_are_the_same_once_cleaned_are_picked_apart() {
    // Two names that are both credentials (hidden), two that differ only past
    // the cut, and two that are the same name: each press picks its own row.
    let long = |tail: &str| format!("{}{tail}", "n".repeat(MAX_NAME_CHARS + 5));
    for names in [
        [
            "`sk-aaaaaaaaaaaaaaaaaaaa`".to_owned(),
            "`sk-bbbbbbbbbbbbbbbbbbbb`".to_owned(),
        ],
        [long("1"), long("2")],
        ["twin".to_owned(), "twin".to_owned()],
    ] {
        let mut s = state(names.iter().map(|n| helper(n)).collect());
        assert_eq!(
            s.helper_list()[0].name,
            s.helper_list()[1].name,
            "{names:?}"
        );
        assert!(s.pick_helper(1));
        assert_eq!(s.picked_helper(), Some(1), "{names:?}");
        assert!(s.helper_entries()[1].picked && !s.helper_entries()[0].picked);
        // The same read again keeps the second one.
        s.adopt(&read_all(names.iter().map(|n| helper(n)).collect()));
        assert_eq!(s.picked_helper(), Some(1), "{names:?}");
        assert!(s.pick_helper(0));
        assert_eq!(s.picked_helper(), Some(0), "{names:?}");
    }
}

#[test]
fn a_route_that_was_not_read_says_so_and_never_shows_a_value() {
    let shell = ShellState::new();
    let s = SettingsState::new();
    let general = s.cards(Group::General, around(&shell));
    let service = &general[0];
    assert_eq!(
        service.rows[1].cell,
        Cell::Unknown("Not read yet".to_owned())
    );
    assert_eq!(
        service.rows[2].cell,
        Cell::Unknown("Not read yet".to_owned())
    );
    let advanced = s.cards(Group::Advanced, around(&shell));
    assert!(advanced[0]
        .rows
        .iter()
        .all(|r| r.cell == Cell::Unknown("Not read yet".to_owned())));
    assert_eq!(
        s.helpers_body(),
        HelpersBody::Standing(Cell::Unknown("Not read yet".to_owned()))
    );
}

#[test]
fn a_read_that_is_out_says_reading_and_a_failure_says_so_in_the_models_words() {
    let shell = ShellState::new();
    let mut s = SettingsState::new();
    s.adopt(&SettingsFeed {
        helpers_left_out: 0,
        reading: true,
        ..SettingsFeed::default()
    });
    assert_eq!(
        s.helpers_body(),
        HelpersBody::Standing(Cell::Unknown("Reading...".to_owned()))
    );
    s.adopt(&SettingsFeed {
        serve: Read::Failed,
        models: Read::NotOffered,
        helpers: Read::Failed,
        helpers_left_out: 0,
        reading: false,
    });
    let general = s.cards(Group::General, around(&shell));
    assert_eq!(
        general[0].rows[1].cell,
        Cell::Unavailable("This Tole service does not offer it.".to_owned())
    );
    let advanced = s.cards(Group::Advanced, around(&shell));
    assert_eq!(
        advanced[0].rows[0].cell,
        Cell::Unknown("Tole could not read this. Try Read again.".to_owned())
    );
    // A failed read that is read again shows the new read, not the old failure.
    s.adopt(&SettingsFeed {
        serve: Read::Failed,
        helpers_left_out: 0,
        reading: true,
        ..SettingsFeed::default()
    });
    let advanced = s.cards(Group::Advanced, around(&shell));
    assert_eq!(
        advanced[0].rows[0].cell,
        Cell::Unknown("Reading...".to_owned())
    );
}

#[test]
fn an_empty_list_of_helpers_is_empty_and_not_unknown() {
    let s = state(vec![]);
    assert_eq!(s.helpers_body(), HelpersBody::Empty);
    assert!(s.helper_detail().is_none());
    assert_eq!(s.picked_helper(), None);
    assert_eq!(state(vec![helper("a")]).helpers_body(), HelpersBody::Rows);
}

#[test]
fn a_helper_shows_the_model_of_its_default_tier_or_the_services_own() {
    let s = state(vec![helper("planner")]);
    let detail = s.helper_detail().unwrap();
    let models = &detail.cards[1];
    assert_eq!(models.rows[0].label, "AI model");
    assert_eq!(models.rows[0].cell, Cell::Text("gpt-4o".to_owned()));
    assert_eq!(models.rows[1].cell, Cell::Text("o3-mini".to_owned()));
    let mut bare = helper("bare");
    bare.models = vec![("default".to_owned(), "standard".to_owned())];
    let s = state(vec![bare]);
    let models = &s.helper_detail().unwrap().cards[1];
    assert_eq!(models.rows[0].cell, Cell::Text("Same as Tole".to_owned()));
    assert_eq!(models.rows[1].cell, Cell::Text("None".to_owned()));
}

#[test]
fn what_a_helper_may_use_is_a_read_only_list_with_the_secrets_hidden() {
    let mut h = helper("planner");
    h.session_allow = vec!["read_file".to_owned(), "sk-abcdefghijklmnop".to_owned()];
    let s = state(vec![h]);
    let may = s.helper_detail().unwrap().cards.pop().unwrap();
    assert_eq!(may.title.as_deref(), Some("What this helper may use"));
    assert_eq!(may.bullets, ["read_file", "Set (hidden)"]);
    let none = {
        let mut h = helper("quiet");
        h.session_allow.clear();
        state(vec![h]).helper_detail().unwrap().cards.pop().unwrap()
    };
    assert!(none.bullets.is_empty());
    assert_eq!(
        none.lead.as_deref(),
        Some("Nothing is allowed ahead of time. Tole asks each time.")
    );
}

#[test]
fn a_helper_that_could_not_be_loaded_is_a_row_with_its_reason() {
    let broken = RawHelper {
        name: "old".to_owned(),
        error: Some("persona file missing".to_owned()),
        ..RawHelper::default()
    };
    let s = state(vec![broken, helper("fine")]);
    let entries = s.helper_entries();
    assert!(entries[0].broken);
    assert_eq!(entries[0].line, "This helper could not be loaded");
    let card = &s.helper_detail().unwrap().cards[0];
    assert_eq!(card.lead.as_deref(), Some("persona file missing"));
}

#[test]
fn safety_offers_no_control_and_shows_one_care_level_in_force() {
    let shell = ShellState::new();
    let cards = SettingsState::new().cards(Group::Safety, around(&shell));
    let care = &cards[0];
    let on: Vec<_> = care.rows.iter().filter(|r| r.mark == Mark::On).collect();
    assert_eq!(on.len(), 1);
    assert_eq!(on[0].label, "Ask me first");
    let free = care
        .rows
        .iter()
        .find(|r| r.label == "Work freely in this folder")
        .unwrap();
    assert_eq!(free.mark, Mark::Off);
    assert_eq!(free.tag.as_deref(), Some("Not offered here"));
    assert_eq!(cards[1].bullets.len(), 4, "what Tole always asks is fixed");
    assert_eq!(cards[2].rows[0].cell, Cell::Text("15 minutes".to_owned()));
    // Safety needs no read: it never depends on the serve.
    assert!(cards.iter().all(|c| c
        .rows
        .iter()
        .all(|r| r.cell.is_known() || r.cell == Cell::None)));
}

#[test]
fn what_cannot_be_changed_here_says_where_it_is_changed() {
    let shell = ShellState::new();
    let s = state(vec![]);
    let general = s.cards(Group::General, around(&shell));
    assert!(general[0]
        .note
        .as_deref()
        .unwrap()
        .contains("tole config check"));
    let display = &general[2];
    assert_eq!(
        display.rows[0].cell,
        Cell::Unavailable("Not available yet".to_owned()),
        "no notification exists, so none is promised"
    );
    assert_eq!(display.rows[2].cell, Cell::Text("Normal".to_owned()));
    assert_eq!(display.rows[3].cell, Cell::Text("English".to_owned()));
}

#[test]
fn the_folders_are_the_windows_own_and_the_service_row_follows_the_connection() {
    let shell = ShellState::placeholder();
    let general = state(vec![]).cards(Group::General, around(&shell));
    let folders = &general[1];
    assert_eq!(folders.rows.len(), shell.folders.len());
    assert_eq!(folders.rows[0].label, shell.folders[0].name);
    assert!(general[0].rows[0].cell.is_known());
    let empty = state(vec![]).cards(Group::General, around(&ShellState::new()));
    if empty[1].rows.is_empty() {
        assert_eq!(empty[1].lead.as_deref(), Some("No folder yet"));
    }
}

#[test]
fn usage_is_known_only_where_the_host_gave_it() {
    let shell = ShellState::new();
    let s = SettingsState::new();
    let none = s.cards(
        Group::Usage,
        Around {
            shell: &shell,
            usage: None,
        },
    );
    assert!(none[0]
        .rows
        .iter()
        .all(|r| r.cell == Cell::Unknown("Not known".to_owned())));
    let some = s.cards(
        Group::Usage,
        Around {
            shell: &shell,
            usage: Some(crate::task::PanelUsage {
                prompt_tokens: Some(1200),
                completion_tokens: None,
                cost_micros: None,
                context_permille: Some(480),
            }),
        },
    );
    assert_eq!(some[0].rows[0].cell, Cell::Text("48%".to_owned()));
    assert_eq!(some[0].rows[1].cell, Cell::Text("1200".to_owned()));
    assert_eq!(some[0].rows[2].cell, Cell::Unknown("Not known".to_owned()));
}

#[test]
fn the_access_of_the_window_comes_from_the_scope_and_an_unknown_word_is_read_only() {
    let shell = ShellState::new();
    let access = |scope: Option<&str>| {
        let mut feed = read_all(vec![]);
        feed.serve = Read::Ready(RawServe {
            scope: scope.map(str::to_owned),
            ..serve()
        });
        let mut s = SettingsState::new();
        s.adopt(&feed);
        s.cards(Group::Advanced, around(&shell))[0].rows[2]
            .cell
            .clone()
    };
    assert_eq!(
        access(Some("full")),
        Cell::Text("Change things, after your OK".to_owned())
    );
    assert_eq!(
        access(None),
        Cell::Text("Change things, after your OK".to_owned())
    );
    for scope in ["read-only", "admin", ""] {
        assert_eq!(
            access(Some(scope)),
            Cell::Text("Only look (read-only access)".to_owned()),
            "{scope:?}"
        );
    }
}
