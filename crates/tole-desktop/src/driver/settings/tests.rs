//! The settings driver over a scripted serve: nothing is read until asked, one
//! read per request, a failure replaces what was shown, and a stopped driver is
//! an unread feed.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tole_client::{Error, Info, Models, Profiles};
use tole_desktop_model::settings::{Read, SettingsFeed};

use super::{Busy, Config, Handle, SettingsDriver};
use crate::driver::fake::FakeApi;

const PATIENCE: Duration = Duration::from_secs(10);

fn info() -> Info {
    serde_json::from_value(json!({
        "version": "0.12.0", "protocolVersion": 3, "features": ["profiles"], "scope": "full"
    }))
    .expect("info")
}

fn models() -> Models {
    serde_json::from_value(json!({"models": ["a", "b"], "default": "a"})).expect("models")
}

fn profiles() -> Profiles {
    serde_json::from_value(json!({"profiles": [{"name": "reviewer", "persona": "Checks"}]}))
        .expect("profiles")
}

fn status(code: u16) -> Error {
    Error::Status {
        status: code,
        message: "words of the server".to_owned(),
        body: json!(null),
    }
}

fn script_ok(api: &FakeApi) {
    api.reply_info(Ok(info()));
    api.reply_models(Ok(models()));
    api.reply_profiles(Ok(profiles()));
}

struct Rig {
    driver: Option<SettingsDriver>,
    handle: Handle,
    changes: Arc<(Mutex<u64>, Condvar)>,
}

impl Rig {
    fn start(api: Arc<FakeApi>) -> Rig {
        let changes = Arc::new((Mutex::new(0u64), Condvar::new()));
        let seen = Arc::clone(&changes);
        let driver = SettingsDriver::start(
            api,
            Config {
                on_change: Some(Arc::new(move || {
                    *seen.0.lock().unwrap() += 1;
                    seen.1.notify_all();
                })),
            },
        )
        .expect("start");
        Rig {
            handle: driver.handle(),
            driver: Some(driver),
            changes,
        }
    }

    fn until(&self, why: &str, pred: impl Fn(&SettingsFeed) -> bool) -> SettingsFeed {
        let (count, wake) = &*self.changes;
        let end = Instant::now() + PATIENCE;
        loop {
            let seen = *count.lock().unwrap();
            let feed = self.handle.snapshot();
            if pred(&feed) {
                return feed;
            }
            let guard = count.lock().unwrap();
            let (_guard, out) = wake
                .wait_timeout_while(guard, PATIENCE, |c| *c == seen)
                .unwrap();
            assert!(
                !out.timed_out() && Instant::now() < end,
                "timed out waiting for: {why}; feed: {feed:?}"
            );
        }
    }

    fn read_done(&self) -> SettingsFeed {
        self.until("a read finished", |f| !f.reading && f.serve != Read::Unread)
    }
}

#[test]
fn nothing_is_read_until_the_owner_asks() {
    let api = FakeApi::new();
    script_ok(&api);
    let rig = Rig::start(api.clone());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.handle.snapshot(), SettingsFeed::default());
    assert_eq!(api.settings_calls(), (0, 0, 0));
    assert!(rig.handle.is_running());
}

#[test]
fn a_request_reads_the_three_routes_once_and_maps_them() {
    let api = FakeApi::new();
    script_ok(&api);
    let rig = Rig::start(api.clone());
    rig.handle.refresh().unwrap();
    let feed = rig.read_done();
    assert_eq!(api.settings_calls(), (1, 1, 1));
    let Read::Ready(serve) = feed.serve else {
        panic!("ready")
    };
    assert_eq!(serve.version, "0.12.0");
    assert_eq!(feed.models.ready().map(|m| m.models.len()), Some(2));
    assert_eq!(
        feed.helpers.ready().map(|h| h[0].name.clone()),
        Some("reviewer".to_owned())
    );
    assert!(!feed.reading);
}

#[test]
fn requests_before_a_read_starts_are_one_and_a_request_during_one_makes_one_more() {
    let api = FakeApi::new();
    let gate = api.gate_info();
    api.reply_models(Ok(models()));
    api.reply_profiles(Ok(profiles()));
    let rig = Rig::start(api.clone());
    rig.handle.refresh().unwrap();
    api.wait_info(1);
    assert!(
        rig.handle.snapshot().reading,
        "the read that is out says so"
    );
    // Three presses while it is out are one more read.
    for _ in 0..3 {
        rig.handle.refresh().unwrap();
    }
    script_ok(&api);
    gate.send(Ok(info())).unwrap();
    api.wait_info(2);
    api.wait_profiles(2);
    rig.until("both reads finished", |f| {
        !f.reading && f.serve.ready().is_some()
    });
    assert_eq!(api.settings_calls(), (2, 1 + 1, 2), "two reads, not four");
    // And the driver is idle again: one more press is exactly one more read.
    script_ok(&api);
    rig.handle.refresh().unwrap();
    api.wait_info(3);
    rig.until("third read finished", |f| !f.reading);
    assert_eq!(api.settings_calls().0, 3);
}

#[test]
fn a_route_that_is_not_there_is_not_offered_and_a_failure_is_failed() {
    let api = FakeApi::new();
    api.reply_info(Err(status(404)));
    api.reply_models(Err(status(500)));
    api.reply_profiles(Ok(profiles()));
    let rig = Rig::start(api);
    rig.handle.refresh().unwrap();
    let feed = rig.until("answered", |f| !f.reading && f.helpers.ready().is_some());
    assert_eq!(feed.serve, Read::NotOffered);
    assert_eq!(feed.models, Read::Failed);
}

#[test]
fn a_failed_read_replaces_what_the_last_one_showed() {
    let api = FakeApi::new();
    script_ok(&api);
    let rig = Rig::start(api.clone());
    rig.handle.refresh().unwrap();
    rig.read_done();
    // Nothing scripted: the second read fails as a refused connection.
    rig.handle.refresh().unwrap();
    let feed = rig.until("the failure shows", |f| {
        !f.reading && f.serve == Read::Failed
    });
    assert_eq!(feed.helpers, Read::Failed, "no stale list is kept");
}

#[test]
fn a_panic_in_a_call_is_that_routes_failure_and_the_driver_goes_on() {
    let api = FakeApi::new();
    api.panic_info();
    api.reply_models(Ok(models()));
    api.reply_profiles(Ok(profiles()));
    let rig = Rig::start(api.clone());
    rig.handle.refresh().unwrap();
    let feed = rig.until("answered", |f| !f.reading && f.models.ready().is_some());
    assert_eq!(feed.serve, Read::Failed);
    assert!(feed.helpers.ready().is_some());
    assert!(rig.handle.is_running());
    script_ok(&api);
    rig.handle.refresh().unwrap();
    rig.until("recovered", |f| !f.reading && f.serve.ready().is_some());
}

#[test]
fn a_stopped_driver_refuses_and_reads_unread() {
    let api = FakeApi::new();
    script_ok(&api);
    let mut rig = Rig::start(api);
    rig.handle.refresh().unwrap();
    rig.read_done();
    let report = rig.driver.take().expect("driver").shutdown(PATIENCE);
    assert_eq!(report.panicked, 0);
    assert_eq!(report.detached, 0);
    assert_eq!(rig.handle.refresh(), Err(Busy));
    assert!(!rig.handle.is_running());
    assert_eq!(rig.handle.snapshot(), SettingsFeed::default());
}

#[test]
fn the_change_callback_runs_when_a_read_starts_and_when_it_ends() {
    let api = FakeApi::new();
    script_ok(&api);
    let rig = Rig::start(api);
    let before = *rig.changes.0.lock().unwrap();
    rig.handle.refresh().unwrap();
    rig.read_done();
    let after = *rig.changes.0.lock().unwrap();
    assert_eq!(after - before, 2, "reading, then done");
}

#[test]
fn a_long_profile_list_is_stored_bounded_and_the_rest_is_counted() {
    use tole_desktop_model::settings::MAX_HELPERS;
    let api = FakeApi::new();
    api.reply_info(Ok(info()));
    api.reply_models(Ok(models()));
    let rows: Vec<_> = (0..MAX_HELPERS + 25)
        .map(|n| json!({"name": format!("h{n}")}))
        .collect();
    api.reply_profiles(Ok(
        serde_json::from_value(json!({ "profiles": rows })).expect("profiles")
    ));
    let rig = Rig::start(api);
    rig.handle.refresh().unwrap();
    let feed = rig.read_done();
    assert_eq!(feed.helpers.ready().map(Vec::len), Some(MAX_HELPERS));
    assert_eq!(feed.helpers_left_out, 25);
}
