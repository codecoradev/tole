//! Save, check and remove, joined to the supervisor of the serve.
//!
//! A check is: start the serve again with the key in its environment, then make
//! one read of it (`GET /models`, which costs nothing and asks no service) and
//! see whether its `default` is the model the desktop set. For a serve this
//! supervisor has just started with that environment (a serve without one
//! reports no default) that is evidence the serve took it; it is nothing more
//! than that for any other serve that answers, and it cannot tell one key from
//! another (a serve holding another key for the same service and model reads
//! the same). It does not prove the AI service accepts the
//! key: the serve has no read that does, short of a request that spends money,
//! so the state stays `Unknown` (and says so) until the serve reports a
//! structured fact about a call to the service. The one place that will turn
//! such a fact into a [`ProviderFact`] is [`provider_fact`], which reports
//! none today; no text the serve or the service sends is ever read for it.

use std::sync::Arc;
use std::time::Duration;

use tole_client::Models;
use tole_desktop_model::{AiEvent, AiService, AiSetup, ProviderFact, Secret};

use super::{AiKey, AiKeyError};
use crate::supervisor::{ProviderEnv, StopError, Supervisor};

/// How long the one read of a check may take.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// What a check needs of the serve and its supervisor.
pub trait ServeHost {
    /// Start the serve again with `provider` in its environment (none: without
    /// one). Blocks until it is settled.
    fn set_provider(&self, provider: Option<Arc<ProviderEnv>>) -> Result<(), StopError>;
    /// One read of `GET /models`; `None` when the serve cannot be read now.
    fn models(&self) -> Option<Models>;
}

impl ServeHost for Supervisor {
    fn set_provider(&self, provider: Option<Arc<ProviderEnv>>) -> Result<(), StopError> {
        Supervisor::set_provider(self, provider)
    }

    fn models(&self) -> Option<Models> {
        let client = self.client()?.with_request_timeout(READ_TIMEOUT).ok()?;
        client.models().ok()
    }
}

/// What the serve says about a call to the AI service, as a value.
///
/// None today: `GET /models` lists the models the owner allows and the default
/// the serve was configured with, and says nothing of any call to the service.
/// A later change of the serve adds a typed failure kind (an HTTP status or a
/// failed connection); mapping it to [`ProviderFact::HttpStatus`] or
/// [`ProviderFact::NoAnswer`] happens here and nowhere else. A status the
/// SERVE answered the desktop with (a 401 for the desktop's own credential,
/// say) is never a fact about the service, and no text is ever one.
pub fn provider_fact(_read: &Models) -> Option<ProviderFact> {
    None
}

/// How a disconnect ended, once the key is out of the keychain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disconnected {
    /// The key is out of the keychain and the serve was started again without
    /// it.
    Done,
    /// The key is out of the keychain, but the serve could not be stopped, so
    /// the one still running may hold the key in its environment. The
    /// supervisor will not take it for the serve in use again and will stop
    /// it first; until then the owner can quit Tole completely.
    ServeNotRestarted(StopError),
}

impl Disconnected {
    /// The state of the key: not saved, either way (the keychain is empty).
    pub fn setup(&self) -> AiSetup {
        AiSetup::NotSet
    }

    /// What the owner is told when the serve may still hold the key.
    pub fn words(&self) -> Option<&'static str> {
        match self {
            Disconnected::Done => None,
            Disconnected::ServeNotRestarted(_) => {
                Some(tole_desktop_model::strings::ai::KEY_STILL_IN_USE)
            }
        }
    }
}

/// Save the key and the service, then check them. One operation: nothing
/// else touches the key until it ends.
pub fn connect(
    ai: &AiKey,
    host: &dyn ServeHost,
    service: AiService,
    key: Secret,
) -> Result<AiSetup, AiKeyError> {
    let _op = ai.exclusive();
    ai.save_locked(service, key)?;
    Ok(check_locked(ai, host).unwrap_or(AiSetup::Saved))
}

/// Start the serve with the saved key and read it once. Without a saved key it
/// does nothing and returns what the window already knows: `None` when the
/// keychain was never read (a failed read), which is not "no key".
pub fn check(ai: &AiKey, host: &dyn ServeHost) -> Option<AiSetup> {
    let _op = ai.exclusive();
    check_locked(ai, host)
}

fn check_locked(ai: &AiKey, host: &dyn ServeHost) -> Option<AiSetup> {
    let Some(provider) = ai.provider() else {
        return ai.setup();
    };
    ai.apply(AiEvent::CheckStarted);
    if host.set_provider(Some(Arc::clone(&provider))).is_err() {
        ai.set_not_restarted(true);
        return Some(ai.apply(AiEvent::CheckFailed));
    }
    ai.set_not_restarted(false);
    // A read that failed (the serve did not answer, or answered the desktop
    // with a status of its own such as a 401 for the desktop's credential) is
    // `None` here and is a failed check: never a fact about the AI service.
    Some(match host.models() {
        Some(read) if read.default.as_deref() == Some(provider.model()) => {
            let state = ai.apply(AiEvent::ServeUsesKey);
            provider_fact(&read).map_or(state, |fact| ai.apply(AiEvent::Provider(fact)))
        }
        _ => ai.apply(AiEvent::CheckFailed),
    })
}

/// Take the key out of the keychain and start the serve again without it. When
/// the key cannot be removed nothing changes (the keychain, what is held and
/// the serve stay as they were). When the serve cannot be restarted the key
/// is out of the keychain and no later start passes it on, but the serve
/// still running may hold it: the result says so.
pub fn disconnect(ai: &AiKey, host: &dyn ServeHost) -> Result<Disconnected, AiKeyError> {
    let _op = ai.exclusive();
    ai.remove_locked()?;
    Ok(match host.set_provider(None) {
        Ok(()) => Disconnected::Done,
        Err(e) => Disconnected::ServeNotRestarted(e),
    })
}
