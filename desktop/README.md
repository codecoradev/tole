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
#
# Approvals scenes (WP-S5, `ui/src/approvals/`, boards S5 and S4). A scene is
# the shell on the Approvals section with a queue the model built from sample
# requests; the lists, the card, the counts and the countdown are the model's.
#   approvals-page-...: one-waiting, three-waiting, decided, none-picked, empty,
#     unknown, unreachable, partial, refused, parked, expired, expired-listed,
#     sending, not-sent, hostile, long-target
#   approvals-card-...: create, replace, delete, details, command, outside,
#     unknown, long-target, hostile-target, long-details, helper, expired,
#     time-is-up, answering, allowed
# An answer is taken once by the host with `ShellModel::take_approval_decision`;
# the host feeds the queue with `approvals_apply` and moves the clock with
# `approvals_tick` (an action that carries a time moves it too, never back). The
# "nothing was sent" line of a card goes when another card or tab is shown, the
# section is left or the card can no longer be answered. Tests:
# `ui/tests/approvals_{page,card,keys,answers,host}.rs`.
# The Automations page (board S6, #1033; `ui/src/automations/`, F3.6): the
# table of jobs with a switch for each, the count beside the title only for a
# list that was read, the notices and the scheduler note, the history of the
# selected job and the link to Approvals. It is drawn from
# `ShellModel::automations` (the model's `AutomationsView`, set with
# `ShellModel::set_automations`, which also moves the rail's count). A press on
# a row, a switch, "Dismiss" or "Open in Approvals" is recorded BY ID and the
# host takes the calls, one per press and oldest first (a queue of at most 32),
# with `ShellModel::take_automations_call`. Its scenes, all the
# shell on the Automations section and compared with S6: `automations-table`
# (four jobs: a pass, a failure that is paused, a run that stopped to ask with
# missed runs, a job Tole made that waits for the owner), `automations-unknown`
# (not read yet), `automations-empty` (read, nothing in it),
# `automations-failed`, `automations-stale`, `automations-left-out`,
# `automations-notice` (a refused switch), `automations-busy`,
# `automations-no-scheduler`, `automations-history`,
# `automations-history-partial`, `automations-history-failed` and
# `automations-hostile` (every word from outside). Tests:
# `ui/tests/automations*.rs`.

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
# The task page (board S3, WP-S3; `ui/src/task/`): the tabs of up to three
# open tasks, the status row (sentence, "Look only" chip, Stop), the window of
# transcript rows, the "Working" groups, the composer and "Jump to latest".
# Every rule is in `tole_desktop_model::task`; the page draws it and records
# what the owner pressed as plain data (`TaskPage::take_calls`, `take_closed`).
# Its scenes (`--scene NAME`), all on the board `s3-task.png`:
#
#   task-working, task-writing, task-done, task-waiting-approval,
#   task-note-while-working, task-look-only, task-empty, task-opening,
#   task-long (2,000 rows), task-hostile, task-failed-step-open, task-three-tabs
#
# R3 for this page, not for a stand-in view (a debug build's numbers are not
# gate numbers; the gate is the owner's, on the real Mac):
#   cargo run --profile perf -p tole-rune-harness --bin task_r3
#
# Not drawn yet: the side panel (Files, Changes, History, Usage; its model is
# `tole_desktop_model::task::TaskPanel`) and attachments.
