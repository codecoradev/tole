//! The scripting of the Settings reads of the fake serve: `GET /info`,
//! `GET /models` and `GET /profiles`. The trait methods are in the parent.

use std::sync::mpsc::{channel, Sender};

use tole_client::{Info, Models, Profiles, Result};

use super::{FakeApi, Queue, Scripted};

/// What the three routes were told to answer, and how often they were asked.
#[derive(Default)]
pub(super) struct Script {
    pub(super) infos: Queue<Info>,
    pub(super) models: Queue<Models>,
    pub(super) profiles: Queue<Profiles>,
    pub(super) info_calls: usize,
    pub(super) models_calls: usize,
    pub(super) profiles_calls: usize,
}

// Part of the scripting surface every driver's tests share.
#[allow(dead_code)]
impl FakeApi {
    pub(crate) fn reply_info(&self, r: Result<Info>) {
        self.script().settings.infos.push_back(Scripted::Now(r));
    }

    /// The next `GET /info` blocks until the returned sender is used.
    pub(crate) fn gate_info(&self) -> Sender<Result<Info>> {
        let (tx, rx) = channel();
        self.script().settings.infos.push_back(Scripted::Gate(rx));
        tx
    }

    /// The next `GET /info` panics.
    pub(crate) fn panic_info(&self) {
        self.script().settings.infos.push_back(Scripted::Panic);
    }

    pub(crate) fn reply_models(&self, r: Result<Models>) {
        self.script().settings.models.push_back(Scripted::Now(r));
    }

    pub(crate) fn reply_profiles(&self, r: Result<Profiles>) {
        self.script().settings.profiles.push_back(Scripted::Now(r));
    }

    /// How many `GET /info`, `GET /models` and `GET /profiles` calls were made.
    pub(crate) fn settings_calls(&self) -> (usize, usize, usize) {
        let s = &self.script().settings;
        (s.info_calls, s.models_calls, s.profiles_calls)
    }

    pub(crate) fn wait_info(&self, n: usize) {
        self.wait("GET /info calls", n, |s| s.settings.info_calls);
    }

    pub(crate) fn wait_profiles(&self, n: usize) {
        self.wait("GET /profiles calls", n, |s| s.settings.profiles_calls);
    }
}
