//! The usage row of one answered provider call: the provider's own object
//! plus tole's `tole_*` keys, among them which model answered (#1521).

use super::transcript::{DEGRADED_KEY, MODEL_KEY, ROUTE_KEY, WIRE_KEY};
use crate::provider::Provider;
use crate::secrets::SecretSet;
use serde_json::{json, Map, Value};

/// Longest model or provider name recorded, in characters (the cap of a
/// session's own `fact/model` label).
const MAX_NAME_CHARS: usize = 120;

/// What the last call of `p` leaves in the ledger, or `None` when it reported
/// nothing. The provider's own keys stay untouched: the request-size split
/// (#211), the route (#209), a dropped parameter (#457) and the model that
/// answered (#1521) ride along under their namespaced keys, and a call that
/// reported no usage leaves a row holding only those.
pub(crate) fn call_usage(p: &dyn Provider, secrets: &SecretSet) -> Option<Value> {
    let mut usage = p.last_usage();
    for (key, value) in [
        (WIRE_KEY, p.last_wire_stats()),
        (ROUTE_KEY, p.last_route()),
        (DEGRADED_KEY, p.last_degraded()),
        (MODEL_KEY, answered_by(p, secrets)),
    ] {
        let Some(value) = value else { continue };
        if let Some(obj) = usage.get_or_insert_with(|| json!({})).as_object_mut() {
            obj.insert(key.to_string(), value);
        }
    }
    usage
}

/// The [`MODEL_KEY`] value for the last call of `p`: its `model` and
/// `provider` names as [`Provider::last_model`] gives them, and nothing else
/// of what it returns. A name that is missing, blank or not a string is left
/// out, never guessed; `None` when neither is known. A usage row is not
/// redacted by the storage (only entry payloads are), so each name is
/// redacted here, then made one visible line and capped.
pub fn answered_by(p: &dyn Provider, secrets: &SecretSet) -> Option<Value> {
    let told = p.last_model()?;
    let named: Map<String, Value> = ["model", "provider"]
        .into_iter()
        .filter_map(|k| Some((k.to_string(), json!(name(told.get(k)?.as_str()?, secrets)?))))
        .collect();
    (!named.is_empty()).then_some(Value::Object(named))
}

/// Redacted before it is cut, so the cap never leaves part of a secret.
fn name(raw: &str, secrets: &SecretSet) -> Option<String> {
    let clean = crate::sanitize::sanitize_one_line(secrets.redact(raw.trim()).as_ref());
    if clean.chars().count() <= MAX_NAME_CHARS {
        return (!clean.is_empty()).then_some(clean);
    }
    let mut cut: String = clean.chars().take(MAX_NAME_CHARS - 1).collect();
    cut.push('…');
    Some(cut)
}
