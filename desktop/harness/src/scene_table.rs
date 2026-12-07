//! The scenes Rune lists (`--list-scenes`) and runs (`--scene NAME`).
//!
//! Rune's scene hook is a plain `fn(&mut State)`, so a scene cannot carry its
//! data. Each shell scene is the same function instantiated for its index in
//! `tole_rune_ui::scenes::all()` (one per capture of the model, then the extra
//! states), and the names come from that list at start-up. Three scenes are the
//! harness's own: `shell` (the shell around the model's page), `transcript` and
//! `hostile` (the transcript drawing the hostile corpus, R6).

use tole_rune_ui::scenes;

use crate::{Scene, State};

/// The most shell scenes the table holds; a test fails before a scene is lost.
const MAX: usize = 256;

fn shell_scene<const N: usize>(s: &mut State) {
    if let Some(scene) = scenes::all().into_iter().nth(N) {
        s.scene = Scene::Shell;
        s.shell = scene.model;
        s.focus = scene.focus;
    }
}

macro_rules! table {
    ($($n:literal),*) => { [$(shell_scene::<$n>),*] };
}

const SHELL_SCENES: [fn(&mut State); MAX] = table!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73,
    74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97,
    98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116,
    117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135,
    136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154,
    155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173,
    174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192,
    193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211,
    212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230,
    231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249,
    250, 251, 252, 253, 254, 255
);

fn shell(s: &mut State) {
    s.scene = Scene::Shell;
}

fn transcript(s: &mut State) {
    s.scene = Scene::Transcript;
}

fn hostile(s: &mut State) {
    s.scene = Scene::Transcript;
    s.hostile = true;
}

/// A scene entry: its name and the state change it applies.
pub type Entry = (&'static str, fn(&mut State));

/// Every scene, the harness's own first.
pub fn entries() -> Vec<Entry> {
    let mut entries: Vec<Entry> = vec![
        ("shell", shell),
        ("transcript", transcript),
        ("hostile", hostile),
    ];
    let shells = scenes::all();
    assert!(
        shells.len() <= MAX,
        "{} shell scenes, the table holds {MAX}: extend `table!`",
        shells.len()
    );
    entries.extend(shells.iter().zip(SHELL_SCENES).map(|(s, f)| (s.name, f)));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use tole_desktop_model::shell_captures;

    #[test]
    fn every_capture_of_the_model_is_a_scene_and_hostile_is_registered() {
        let names: Vec<_> = entries().iter().map(|(n, _)| *n).collect();
        for c in shell_captures() {
            assert!(names.contains(&c.name), "{} is not a scene", c.name);
        }
        assert!(names.contains(&"hostile"));
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len(), "a scene name is used twice");
    }

    #[test]
    fn a_scene_sets_the_state_of_its_capture() {
        let all = scenes::all();
        for (name, apply) in entries() {
            let Some(want) = all.iter().find(|s| s.name == name) else {
                continue;
            };
            let mut state = State::default();
            apply(&mut state);
            assert_eq!(state.scene, Scene::Shell, "{name}");
            assert_eq!(state.shell.state, want.model.state, "{name}");
            assert_eq!(state.focus, want.focus, "{name}");
        }
    }

    #[test]
    fn the_hostile_scene_turns_the_corpus_on() {
        let mut state = State::default();
        assert!(!state.hostile);
        (entries().iter().find(|(n, _)| *n == "hostile").unwrap().1)(&mut state);
        assert!(state.hostile);
        assert_eq!(state.scene, Scene::Transcript);
    }
}
