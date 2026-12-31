//! The `web_fetch` tool of a session's lane (#625). The roster builds two: the
//! one the model calls, and the one inside `verify_quote` (#1046), which has
//! no fetch path of its own: same vetting, same byte caps, but the page's
//! whole text, which it searches and never returns (#1519).

use crate::tool_roster::WebLane;
use tole_core::secrets::SecretSet;
use tole_core::tool::Tool;
use tole_core::web::{NginjenFetchTool, WebBackendFetchTool, WebFetchTool};

/// `None` when the lane has no fetch tool. `whole_text` is for
/// `verify_quote` only.
pub(crate) fn fetch_tool(
    lane: &WebLane,
    secrets: &SecretSet,
    allow_private: bool,
    #[cfg(feature = "web-builtin")] builtin: &std::sync::Arc<crate::web_builtin::TolHttp>,
    whole_text: bool,
) -> anyhow::Result<Option<Box<dyn Tool>>> {
    Ok(match lane {
        WebLane::Generic => WebBackendFetchTool::from_env()
            .map_err(anyhow::Error::msg)?
            .map(|f| {
                Box::new(f.with_secrets(secrets).with_whole_text(whole_text)) as Box<dyn Tool>
            }),
        WebLane::Nginjen(base, key) => Some(Box::new(
            NginjenFetchTool::new(base, key, allow_private)
                .with_secrets(secrets)
                .with_whole_text(whole_text),
        )),
        #[cfg(feature = "web-builtin")]
        WebLane::Builtin => Some(Box::new(
            crate::web_builtin::BuiltinFetchTool::new(std::sync::Arc::clone(builtin))
                .with_whole_text(whole_text),
        )),
        _ => Some(Box::new(
            WebFetchTool::default()
                .with_secrets(secrets)
                .with_whole_text(whole_text),
        )),
    })
}
