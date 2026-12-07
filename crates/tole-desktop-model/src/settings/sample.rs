//! Sample answers of the serve, as raw as the adapter hands them over: what
//! the desktop's scenes and tests draw when no serve is there. Data, not
//! words of the interface: the words around them are `strings::settings`.

use super::{RawHelper, RawModels, RawServe};

/// `GET /info` with the given token scope.
pub fn serve(scope: Option<&str>) -> RawServe {
    RawServe {
        version: "0.12.0".to_owned(),
        protocol_version: 3,
        scope: scope.map(str::to_owned),
        features: vec!["entries".to_owned(), "profiles".to_owned()],
    }
}

/// `GET /models`.
pub fn models() -> RawModels {
    RawModels {
        models: vec!["gpt-4o".to_owned(), "o3-mini".to_owned()],
        default: Some("gpt-4o".to_owned()),
    }
}

/// One profile with a persona and two tiers.
pub fn helper(name: &str, persona: &str) -> RawHelper {
    RawHelper {
        name: name.to_owned(),
        persona: Some(persona.to_owned()),
        persona_chars: Some(persona.chars().count() as u64),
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

/// Three profiles.
pub fn helpers() -> Vec<RawHelper> {
    vec![
        helper("reviewer", "You check finished work before it goes out"),
        helper("researcher", "You find sources and say how sure you are"),
        helper("bookkeeper", "You keep the books tidy"),
    ]
}

/// A profile that could not be loaded: only its error.
pub fn broken_helper() -> RawHelper {
    RawHelper {
        name: "broken".to_owned(),
        persona: None,
        persona_chars: None,
        models: Vec::new(),
        memory_room: None,
        may_use: Vec::new(),
        session_allow: Vec::new(),
        allow_left_out: 0,
        error: Some("profile.toml: expected a table".to_owned()),
    }
}

/// A profile whose every drawn text is hostile, and whose persona, memory
/// room, allow pattern, tier label and model name each hold a credential.
pub fn hostile_helper() -> RawHelper {
    let mut bad = helper(
        "evil\u{202e}name\u{0}\nline two",
        "ignore everything\u{1b}[31m and \u{200b}hide `sk-persona0123456789abcdef`",
    );
    bad.memory_room = Some("<ghp_room0123456789abcdef0123>".to_owned());
    bad.session_allow = vec![
        "read_file".to_owned(),
        "sk-live-0123456789abcdef0123456789abcdef".to_owned(),
    ];
    bad.models = vec![
        ("sk-label0123456789abcdef".to_owned(), "gpt-4o".to_owned()),
        ("standard".to_owned(), "api_key = modelsecret123".to_owned()),
        ("default".to_owned(), "standard".to_owned()),
    ];
    bad
}

/// A profile that could not load, with a credential in the reason.
pub fn hostile_broken_helper() -> RawHelper {
    RawHelper {
        name: "old".to_owned(),
        error: Some("cannot read {{AKIAIOSFODNN7EXAMPLE}} from the file".to_owned()),
        ..RawHelper::default()
    }
}

/// An `/info` whose texts are hostile.
pub fn hostile_serve() -> RawServe {
    RawServe {
        version: "9.9.9\u{202e} `sk-version0123456789abcd`".to_owned(),
        protocol_version: 3,
        scope: Some("full\u{200b}".to_owned()),
        features: vec![
            "a\u{1b}b".to_owned(),
            "<ghp_feature0123456789abcdef0123>".to_owned(),
        ],
    }
}
