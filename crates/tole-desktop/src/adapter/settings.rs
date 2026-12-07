//! The Settings pages' reads (`GET /info`, `GET /models`, `GET /profiles`):
//! the client's answers as the model's raw feed. Pure, like the rest of the
//! adapter: text passes through raw and the model cleans, cuts and hides what
//! looks like a credential (`SettingsState::adopt`).
//!
//! A route that answers `404` is [`Read::NotOffered`] (a serve older than the
//! route has no such list: said apart from a failure); every other failure is
//! [`Read::Failed`], and the server's words for it are dropped, so the page
//! says what happened in its own.

use tole_client::{Error, Info, Models, Profile, Profiles};
use tole_desktop_model::settings::{RawHelper, RawModels, RawServe, Read, MAX_HELPERS, MAX_ITEMS};

/// `GET /info`.
pub fn serve_read(answer: Result<Info, Error>) -> Read<RawServe> {
    match answer {
        Ok(info) => Read::Ready(RawServe {
            version: info.version,
            protocol_version: info.protocol_version,
            scope: info.scope,
            features: info.features,
        }),
        Err(e) => failed(&e),
    }
}

/// `GET /models`.
pub fn models_read(answer: Result<Models, Error>) -> Read<RawModels> {
    match answer {
        Ok(m) => Read::Ready(RawModels {
            models: m.models,
            default: m.default,
        }),
        Err(e) => failed(&e),
    }
}

/// The profile rows kept and how many were left out.
#[derive(Debug, PartialEq, Eq)]
pub struct Helpers {
    pub read: Read<Vec<RawHelper>>,
    /// Rows past [`MAX_HELPERS`], dropped here so that what the driver stores
    /// and clones on every read is bounded; the model counts them as "more".
    pub left_out: usize,
}

/// `GET /profiles`: at most [`MAX_HELPERS`] rows, the rest only counted.
pub fn helpers_read(answer: Result<Profiles, Error>) -> Helpers {
    match answer {
        Ok(p) => {
            let left_out = p.profiles.len().saturating_sub(MAX_HELPERS);
            let rows = p.profiles.into_iter().take(MAX_HELPERS).map(helper);
            Helpers {
                read: Read::Ready(rows.collect()),
                left_out,
            }
        }
        Err(e) => Helpers {
            read: failed(&e),
            left_out: 0,
        },
    }
}

fn failed<T>(e: &Error) -> Read<T> {
    match e {
        Error::Status { status: 404, .. } => Read::NotOffered,
        _ => Read::Failed,
    }
}

/// The most characters of one text the app keeps per row. The page cuts every
/// text far shorter (at most 200); this only bounds what the feed stores for a
/// serve that sends a megabyte in one field.
const MAX_TEXT_CHARS: usize = 1024;

fn bounded(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

/// At most [`MAX_ITEMS`] texts, each bounded, and how many were left out.
fn bounded_list(items: Vec<String>) -> (Vec<String>, usize) {
    let left_out = items.len().saturating_sub(MAX_ITEMS);
    let kept = items.into_iter().take(MAX_ITEMS).map(bounded).collect();
    (kept, left_out)
}

fn helper(p: Profile) -> RawHelper {
    let (session_allow, allow_left_out) = bounded_list(p.session_allow.unwrap_or_default());
    RawHelper {
        name: bounded(p.name),
        persona: p.persona.map(bounded),
        persona_chars: p.persona_chars,
        // Only the entries whose value is text: the tiers' model names and the
        // name of the default tier. Anything else is not a model. At most
        // MAX_ITEMS of them, as the page draws no more.
        models: p
            .models
            .into_iter()
            .flatten()
            .filter_map(|(tier, v)| Some((bounded(tier), bounded(v.as_str()?.to_owned()))))
            .take(MAX_ITEMS)
            .collect(),
        memory_room: p.memory_room.map(bounded),
        may_use: bounded_list(p.may_use.unwrap_or_default()).0,
        session_allow,
        allow_left_out,
        error: p.error.map(bounded),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn profiles() -> Profiles {
        serde_json::from_value(json!({"profiles": [
            {"name": "reviewer", "persona": "You check work", "persona_chars": 90,
             "models": {"standard": "gpt-4o", "advisor": "o3", "default": "standard", "n": 3},
             "memory_room": "profile-reviewer", "may_use": ["read_file"],
             "session_allow": ["read_file", "mcp:x:*"]},
            {"name": "old", "error": "persona file missing"}
        ]}))
        .expect("profiles")
    }

    fn status(code: u16) -> Error {
        Error::Status {
            status: code,
            message: "text from the server".to_owned(),
            body: json!(null),
        }
    }

    #[test]
    fn a_profile_row_maps_field_for_field_and_keeps_only_text_models() {
        let Read::Ready(rows) = helpers_read(Ok(profiles())).read else {
            panic!("ready")
        };
        assert_eq!(rows.len(), 2);
        let r = &rows[0];
        assert_eq!(r.name, "reviewer");
        assert_eq!(r.persona.as_deref(), Some("You check work"));
        assert_eq!(r.persona_chars, Some(90));
        assert!(r
            .models
            .contains(&("standard".to_owned(), "gpt-4o".to_owned())));
        assert!(r
            .models
            .contains(&("default".to_owned(), "standard".to_owned())));
        assert!(
            !r.models.iter().any(|(k, _)| k == "n"),
            "a number is no model"
        );
        assert_eq!(r.memory_room.as_deref(), Some("profile-reviewer"));
        assert_eq!(r.may_use, ["read_file"]);
        assert_eq!(r.session_allow, ["read_file", "mcp:x:*"]);
        assert_eq!(rows[1].error.as_deref(), Some("persona file missing"));
        assert!(rows[1].models.is_empty() && rows[1].session_allow.is_empty());
    }

    #[test]
    fn info_and_models_map_and_a_missing_scope_stays_missing() {
        let info: Info = serde_json::from_value(
            json!({"version": "0.12.0", "protocolVersion": 3, "features": ["entries"]}),
        )
        .expect("info");
        let Read::Ready(serve) = serve_read(Ok(info)) else {
            panic!("ready")
        };
        assert_eq!(
            (serve.version.as_str(), serve.protocol_version),
            ("0.12.0", 3)
        );
        assert_eq!(serve.scope, None);
        assert_eq!(serve.features, ["entries"]);
        let models: Models =
            serde_json::from_value(json!({"models": ["a", "b"], "default": null})).expect("models");
        let Read::Ready(m) = models_read(Ok(models)) else {
            panic!("ready")
        };
        assert_eq!((m.models.len(), m.default), (2, None));
    }

    #[test]
    fn the_rows_are_bounded_and_the_rest_is_counted() {
        let rows: Vec<_> = (0..MAX_HELPERS + 40)
            .map(|n| json!({"name": format!("h{n}")}))
            .collect();
        let many: Profiles = serde_json::from_value(json!({ "profiles": rows })).expect("rows");
        let got = helpers_read(Ok(many));
        let Read::Ready(kept) = got.read else {
            panic!("ready")
        };
        assert_eq!(kept.len(), MAX_HELPERS, "no row past the cap is kept");
        assert_eq!(got.left_out, 40);
        assert_eq!(kept.last().map(|r| r.name.as_str()), Some("h99"));
        let exact: Profiles = serde_json::from_value(
            json!({"profiles": (0..MAX_HELPERS).map(|n| json!({"name": format!("h{n}")})).collect::<Vec<_>>()}),
        )
        .expect("rows");
        assert_eq!(helpers_read(Ok(exact)).left_out, 0);
    }

    #[test]
    fn one_row_cannot_hold_an_unbounded_text_or_list() {
        let big = "x".repeat(MAX_TEXT_CHARS * 5);
        let many: Vec<_> = (0..MAX_ITEMS + 7).map(|n| format!("tool{n}")).collect();
        let models: serde_json::Map<_, _> = (0..MAX_ITEMS + 9)
            .map(|n| (format!("t{n}"), json!(big)))
            .collect();
        let p: Profiles = serde_json::from_value(json!({"profiles": [{
            "name": big, "persona": big, "memory_room": big, "error": big,
            "models": models, "may_use": many, "session_allow": many,
        }]}))
        .expect("profiles");
        let Read::Ready(rows) = helpers_read(Ok(p)).read else {
            panic!("ready")
        };
        let r = &rows[0];
        let long = |s: &str| s.chars().count();
        assert_eq!(long(&r.name), MAX_TEXT_CHARS);
        assert_eq!(long(r.persona.as_deref().unwrap_or("")), MAX_TEXT_CHARS);
        assert_eq!(long(r.memory_room.as_deref().unwrap_or("")), MAX_TEXT_CHARS);
        assert_eq!(long(r.error.as_deref().unwrap_or("")), MAX_TEXT_CHARS);
        assert_eq!(r.models.len(), MAX_ITEMS);
        assert!(r.models.iter().all(|(_, v)| long(v) == MAX_TEXT_CHARS));
        assert_eq!(
            (r.may_use.len(), r.session_allow.len()),
            (MAX_ITEMS, MAX_ITEMS)
        );
        assert_eq!(r.allow_left_out, 7, "an exact count of what was dropped");
        // A text under the bound, with multibyte characters, is kept whole.
        assert_eq!(bounded("héllo wörld".to_owned()), "héllo wörld");
        let edge = "é".repeat(MAX_TEXT_CHARS + 1);
        assert_eq!(bounded(edge).chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn a_404_is_not_offered_and_every_other_failure_is_failed() {
        assert_eq!(helpers_read(Err(status(404))).read, Read::NotOffered);
        assert_eq!(serve_read(Err(status(404))), Read::NotOffered);
        for e in [status(500), status(403), Error::Protocol("x".to_owned())] {
            assert_eq!(models_read(Err(e)), Read::Failed);
        }
    }
}
