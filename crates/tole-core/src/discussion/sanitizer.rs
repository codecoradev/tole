//! The sanitizer of everything a model, a page or a person wrote before it is
//! put in front of a model, as separate stages in a fixed order (#902). Both
//! discussion engines, the contract and the owner's notes go through the one
//! [`sanitize`].

use crate::secrets::fence::defuse;
use crate::secrets::SecretSet;
use crate::skill_draft::is_hidden;

/// The text a model or a page wrote, made safe to put in front of another
/// model: secrets redacted, control and invisible characters removed, the
/// `<<<` and `>>>` fence markers neutralized so it cannot close a fence,
/// and capped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sanitized {
    pub text: String,
    /// A secret value was replaced.
    pub redacted: bool,
    /// Control or invisible characters removed.
    pub removed: usize,
    pub truncated: bool,
}

/// One stage. Each takes the text the stage before it left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Remove control and invisible characters (newline and tab stay).
    Control,
    /// Replace known secret values and token shapes.
    Secrets,
    /// Neutralize `<<<` and `>>>`, and mask what one of them hid.
    Fence,
    /// Cut to this many characters, the last one an ellipsis.
    Cap(usize),
}

impl Stage {
    /// The stages of [`sanitize`], in the order that matters. Control and
    /// invisible characters go first, so a secret split by a zero-width
    /// character cannot dodge the redaction and re-form afterwards; then
    /// secrets are redacted, then the fence markers are neutralized (a
    /// redaction marker never holds one; [`defuse`] masks a secret that stood
    /// behind one), then the text is capped, so a cut
    /// never leaves half a secret.
    pub fn all(max: usize) -> [Stage; 4] {
        [
            Stage::Control,
            Stage::Secrets,
            Stage::Fence,
            Stage::Cap(max),
        ]
    }

    /// Applies this stage to `s`.
    pub fn apply(self, s: &mut Sanitized, secrets: &SecretSet) {
        match self {
            Stage::Control => {
                let before = s.text.chars().count();
                s.text
                    .retain(|c| matches!(c, '\n' | '\t') || !(c.is_control() || is_hidden(c)));
                s.removed += before - s.text.chars().count();
            }
            Stage::Secrets => {
                let red = secrets.redact(&s.text).into_owned();
                s.redacted |= red != s.text;
                s.text = red;
            }
            Stage::Fence => {
                let (text, found) = defuse(&s.text, secrets);
                s.redacted |= found;
                s.text = text;
            }
            Stage::Cap(max) => {
                if s.text.chars().count() > max {
                    s.text = s.text.chars().take(max.saturating_sub(1)).collect();
                    s.text.push('\u{2026}');
                    s.truncated = true;
                }
            }
        }
    }
}

/// Every stage of [`Stage::all`] over `raw`.
pub fn sanitize(raw: &str, secrets: &SecretSet, max: usize) -> Sanitized {
    let mut s = Sanitized {
        text: raw.to_string(),
        ..Sanitized::default()
    };
    for stage in Stage::all(max) {
        stage.apply(&mut s, secrets);
    }
    s
}
