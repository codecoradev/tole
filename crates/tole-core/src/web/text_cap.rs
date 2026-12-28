//! How much of a page's text a `web_fetch` lane returns (#1519). The model
//! gets 20,000 characters; `verify_quote` searches the text itself and
//! returns one passage, so its own instance of the lane keeps the whole text.
//! The byte caps on what is read from the network hold in both cases, and no
//! tool input reaches this choice.

use super::{NginjenFetchTool, WebBackendFetchTool, WebFetchTool};

/// Characters of fetched text returned to the model.
pub(super) const TEXT_CAP_CHARS: usize = 20_000;

pub(super) fn cap_chars(s: &str, cap: usize) -> String {
    let mut out: String = s.chars().take(cap).collect();
    if s.chars().count() > cap {
        out.push('…');
    }
    out
}

/// The text a lane returns, and whether it was cut here.
pub(super) fn page_text(text: &str, whole: bool) -> (String, bool) {
    if whole {
        return (text.to_string(), false);
    }
    let cut = text.chars().count() > TEXT_CAP_CHARS;
    (cap_chars(text, TEXT_CAP_CHARS), cut)
}

macro_rules! whole_text {
    ($($tool:ty),+) => {$(
        impl $tool {
            /// `true`: return the page's whole text (up to the byte caps; an
            /// HTML page's blocks apart, see [`super::blocks`]), not
            /// its first 20,000 characters. For a host-side reader such as
            /// `verify_quote`; the output is not meant for a model.
            pub fn with_whole_text(mut self, whole: bool) -> Self {
                self.whole_text = whole;
                self
            }
        }
    )+};
}
whole_text!(WebFetchTool, WebBackendFetchTool, NginjenFetchTool);
