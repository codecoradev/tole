# The Rune desktop workspace (`desktop/`), F2 of the Rune track (epic #1378;
# the owner decision of 2026-12-03, docs/desktop-design.md section 0.3: the
# Rune crates live in a second, separate workspace, so this one's
# `cargo test --workspace` never builds the Rune stack).

# Two crates:
#
# - `ui` (`tole-rune-ui`, F3 step 1): the shell drawn in Rune, a pure function
#   of `tole-desktop-model` values: the rail, the sidebar, the header, the
#   notice and the status line, and one scene per capture of the model. It
#   depends on the model, Rune and the kit only; its tests run a headless Rune
#   runtime and read the accessibility tree and the real Tab order.
# - `harness` (`tole-rune-harness`, the F1.2 gate harness of #1380): a
#   minimal Rune app that puts that shell around a 2,000-row streaming
#   transcript and a composer (fixtures, no serve), with the gate scripts and
#   the headless mode.
#
# Run it:
#   cd desktop
#   cargo run -p tole-rune-harness                     # the transcript scene
#   cargo run -p tole-rune-harness -- --scene shell    # the shell scene
#   cargo run -p tole-rune-harness -- --scene hostile  # the hostile corpus (R6)
#   cargo run -p tole-rune-harness -- --list-scenes    # every scene
#   cargo run -p tole-rune-harness -- --scene shell-counts --snap out.png   # headless
#
# The scenes are `shell`, `transcript`, `hostile`, one per capture of
# `tole_desktop_model::shell_captures` (same names, `shell-...`), then a few
# more states of the sidebar, the notice and the usage gauge. A capture that
# presses Tab first is a scene that holds focus on the control the model's
# order reaches.
#
# Two headless runs with the same arguments are byte-identical (the app has
# no clock and no network). The accessibility tree (`--tree`) names the rail,
# the sidebar groups, the transcript and the composer — the R5 evidence — and
# a debug build carries Rune's full headless CLI (`--snap`, `--tree`,
# `--script`, `--list-scenes`). `--snap` and `--tree` need a GPU adapter (a
# Mac in CI); the shell crate's tests do not.
#
# The Rune revision is pinned on every line that names the Rune URL in
# `Cargo.toml` (the patches included) and `harness/Cargo.toml`, and in
# `harness/src/pin.rs` and `deny.toml`; the pin test
# (`cargo test -p tole-rune-harness`) fails when they disagree. A bump is its
# own pull request and re-runs R1.
#
# Licence and source policy: `deny.toml` here (run `cargo deny check licenses
# bans sources` from this directory). The main workspace's `deny.toml` has the
# same source policy (`unknown-git = "deny"`, one `allow-git` entry for the
# Rune URL, `required-git-spec = "rev"`) and a shorter licence allow list —
# the main workspace never sees the Rune graph.

# The Skills and Connected tools page (F3.7, boards S7 and S8): `ui/src/skills/`.
# Read-only, as the model is: Tab and Refresh are the only presses (Refresh is
# recorded for the host, `ShellModel::take_skills_refresh`); approving a skill
# and trusting a tool stay terminal commands (`tole skills approve`,
# `tole plugin approve`) and the page says so. The host hands a fresh read to
# `ShellModel::adopt_skills`, which keeps the owner's tab and writes the sidebar
# count by the model's rule (`SkillsPageState::new_count`: both tabs added,
# unknown while either is). Scenes (`--scene NAME`): the model's own
# (`skills-tab-review`, `-empty`, `-partial`, `-failed`, `-reading`,
# `-refreshing`, `-failed-with-rows`; `tools-tab-table`, `-empty`, `-partial`,
# `-failed`, `-failed-with-rows`; `skills-focus-first-tab`,
# `skills-focus-refresh`), then `skills-tab-not-read`, `tools-tab-not-read`,
# `tools-tab-reading`, `tools-tab-refreshing`, `skills-count-shown`,
# `skills-count-zero` and the hostile corpus `skills-tab-hostile`,
# `tools-tab-hostile`.
