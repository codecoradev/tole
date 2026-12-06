//! The scenes of the composer's extras (board S3): the tray of the images
//! chosen for the message, the line that says the message waits for them to be
//! taken out, and the names the tray makes of hostile file names. The care
//! statement is in every scene of the task page (`task-look-only` has the other
//! one).

use tole_desktop_model::ShellState;

use super::fixtures::finished;
use crate::scenes::{model_of, Scene};

/// The task of every scene here (the id the sim is open under).
const TASK: &str = "t-1";

/// An idle task with `images` in the tray of its composer (the box is empty:
/// the words of a scene are the model's, never a literal of this crate).
fn page(name: &'static str, images: &[(&str, u64)]) -> Scene {
    let mut model = model_of(ShellState::placeholder());
    model
        .task
        .preview(vec![(TASK.to_owned(), finished().sim(false))], Some(TASK));
    for (file, bytes) in images {
        let _ = model.task.attach(TASK, file, *bytes);
    }
    Scene {
        name,
        board: "s3-task.png",
        model,
        focus: None,
    }
}

/// The scenes of the tray.
pub fn scenes() -> Vec<Scene> {
    vec![
        page(
            "task-tray",
            &[("error-dialog.png", 348_160), ("settings.webp", 1_572_864)],
        ),
        page(
            "task-tray-hostile",
            &[("evil\u{202e}gnp.exe\u{7}\n.png", 2_048)],
        ),
    ]
}
