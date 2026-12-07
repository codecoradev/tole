//! The scenes of the Settings pages: one per group on a serve that answered,
//! then the states a window can be in that the boards do not draw: nothing
//! read yet, a read out, a failed read, a serve without the routes, a
//! read-only token, helpers (none, a broken one, a cut list) and hostile and
//! secret-looking text from the serve.
//!
//! The data is raw serve text, as the adapter hands it over; what the page
//! says of it is the model's (`SettingsState::adopt` and the cards).

use tole_desktop_model::settings::sample::{
    broken_helper, helper, helpers, hostile_broken_helper, hostile_helper, hostile_serve, models,
    serve,
};
use tole_desktop_model::settings::{Group, RawHelper, RawModels, Read, SettingsFeed, MAX_HELPERS};
use tole_desktop_model::task::PanelUsage;
use tole_desktop_model::ShellState;

use crate::model::ShellModel;
use crate::scenes::{model_of, Scene};

const S9: &str = "s9-settings.png";
const S10: &str = "s10-general.png";
const S16: &str = "s16-helpers.png";

fn feed(helpers: Read<Vec<RawHelper>>) -> SettingsFeed {
    SettingsFeed {
        serve: Read::Ready(serve(Some("full"))),
        models: Read::Ready(models()),
        helpers,
        helpers_left_out: 0,
        reading: false,
    }
}

/// A window with the Settings open on `group`, `feed` adopted.
fn window(group: Group, feed: &SettingsFeed) -> ShellModel {
    let mut model = model_of(ShellState::placeholder());
    model.settings.page.open(Some(group));
    model.settings.page.adopt(feed);
    model
}

fn scene(name: &'static str, board: &'static str, model: ShellModel) -> Scene {
    Scene {
        name,
        board,
        model,
        focus: None,
    }
}

/// The scenes of the pages.
pub fn scenes() -> Vec<Scene> {
    let read = feed(Read::Ready(helpers()));
    let mut out = vec![
        scene("settings-general", S10, window(Group::General, &read)),
        scene("settings-safety", S9, window(Group::Safety, &read)),
        scene("settings-helpers", S16, window(Group::Helpers, &read)),
        scene("settings-usage", "", usage()),
        scene("settings-advanced", "", window(Group::Advanced, &read)),
    ];
    out.extend(helper_states(&read));
    out.extend(read_states());
    out.extend(hostile());
    out
}

fn usage() -> ShellModel {
    let mut model = window(Group::Usage, &feed(Read::Ready(helpers())));
    model.usage = Some(PanelUsage {
        prompt_tokens: Some(12_400),
        completion_tokens: Some(3_100),
        cost_micros: None,
        context_permille: Some(480),
    });
    model
}

fn helper_states(read: &SettingsFeed) -> Vec<Scene> {
    let mut second = window(Group::Helpers, read);
    second.settings.page.pick_helper(1);
    let with_broken = feed(Read::Ready(vec![helper("reviewer", "A"), broken_helper()]));
    let many: Vec<RawHelper> = (0..MAX_HELPERS + 7)
        .map(|i| helper(&format!("helper-{i}"), "A"))
        .collect();
    vec![
        scene("settings-helpers-second", S16, second),
        scene(
            "settings-helpers-empty",
            "",
            window(Group::Helpers, &feed(Read::Ready(vec![]))),
        ),
        scene(
            "settings-helpers-failed",
            "",
            window(Group::Helpers, &feed(Read::Failed)),
        ),
        scene(
            "settings-helpers-not-offered",
            "",
            window(Group::Helpers, &feed(Read::NotOffered)),
        ),
        scene(
            "settings-helpers-broken",
            "",
            window(Group::Helpers, &with_broken),
        ),
        scene(
            "settings-helpers-many",
            "",
            window(Group::Helpers, &feed(Read::Ready(many))),
        ),
    ]
}

fn read_states() -> Vec<Scene> {
    let unread = SettingsFeed::default();
    let mut reading = feed(Read::Ready(helpers()));
    reading.reading = true;
    let failed = SettingsFeed {
        serve: Read::Failed,
        models: Read::Failed,
        helpers: Read::Failed,
        helpers_left_out: 0,
        reading: false,
    };
    let old = SettingsFeed {
        serve: Read::NotOffered,
        models: Read::NotOffered,
        helpers: Read::NotOffered,
        helpers_left_out: 0,
        reading: false,
    };
    let read_only = SettingsFeed {
        serve: Read::Ready(serve(Some("read-only"))),
        ..feed(Read::Ready(helpers()))
    };
    vec![
        scene(
            "settings-general-unread",
            "",
            window(Group::General, &unread),
        ),
        scene(
            "settings-general-reading",
            "",
            window(Group::General, &reading),
        ),
        scene(
            "settings-general-failed",
            "",
            window(Group::General, &failed),
        ),
        scene(
            "settings-general-not-offered",
            "",
            window(Group::General, &old),
        ),
        scene(
            "settings-safety-read-only",
            "",
            window(Group::Safety, &read_only),
        ),
        scene(
            "settings-advanced-unread",
            "",
            window(Group::Advanced, &unread),
        ),
    ]
}

/// Text from the serve that is hostile or looks like a credential: cleaned,
/// cut, never drawn as typed, and never a key.
fn hostile() -> Vec<Scene> {
    let mut feed = feed(Read::Ready(vec![
        hostile_helper(),
        hostile_broken_helper(),
        helper("fine", "A"),
    ]));
    feed.serve = Read::Ready(hostile_serve());
    feed.models = Read::Ready(RawModels {
        models: vec!["m".to_owned()],
        default: Some("`sk-default0123456789abcdef`".to_owned()),
    });
    let mut broken = window(Group::Helpers, &feed);
    broken.settings.page.pick_helper(1);
    vec![
        scene("settings-helpers-hostile-broken", "", broken),
        scene(
            "settings-advanced-hostile",
            "",
            window(Group::Advanced, &feed),
        ),
        scene(
            "settings-helpers-hostile",
            "",
            window(Group::Helpers, &feed),
        ),
        scene(
            "settings-general-hostile",
            "",
            window(Group::General, &feed),
        ),
    ]
}
