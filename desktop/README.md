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
# `ui/tests/automations*.rs`. The history is live: a press on a row selects the
# job in the driver, which reads `GET /cron/runs` for it once, again on the
# refresh timer and on request, at most 100 rows newest first ("at least N older
# runs are not shown" when cut, "Tole could not read what happened" when the
# read failed, the last rows kept and marked), and the "Open in Approvals" link
# of a run that stopped to ask is made only from a request still pending for
# that run's session. Not drawn: the board's "Run now", "Edit", "New
# automation", the Notifications card and the per-run notification tag (the
# issue is list, toggle and history; the model has no data or call for them).

# The Skills and Connected tools page (F3.7, boards S7 and S8): `ui/src/skills/`.
# Read-only, as the model is: Tab, Refresh and "Copy the command" are the only
# presses (Refresh is recorded for the host, `ShellModel::take_skills_refresh`);
# approving a skill and trusting a tool stay terminal commands
# (`tole skills approve`, `tole plugin approve`) and the page says so. Owner
# decision, not an agent's: there is no in-app approve or trust. A card that
# needs the owner (a draft, a skill on disk or changed, an approved skill whose
# approval is not recorded, a tool that changed or is not trusted yet) has a
# "Copy the command" button that puts the command that STARTS the review on the
# clipboard (`tole skills drafts show <id>`, `tole skills approve <name>`,
# `tole plugin diff <name>`, `tole plugin approve <name>`; the two approve
# commands show every file or tool and ask before they record anything). The
# window runs nothing and records nothing for the host; the button then says
# "Copied". The commands are the model's (`SkillsPane::copy_offers`): a name is
# put into one only when the RAW name, as the serve gave it and before any
# cleaning, is one plain word `[A-Za-z0-9._-]{1,64}` (`good<U+200B>` or ` good`
# clean to `good` but are not it; a cut,
# spaced, quoted or `;`/`$(`-carrying name gets no button, never quoting), a
# tab that is not read, being read or failed has none, and the buttons are Tab
# stops after Refresh (`Stop::SkillsCopy`). Scenes `skills-copied` and
# `tools-copied` draw the pressed state. Tests: `ui/tests/skills_copy.rs`. The host hands a fresh read to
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
# The Discussions page and the "Get opinions" report (boards S15 and S14, #1036;
# `ui/src/discussions/`): the list (needs you, running, open, finished), the new
# discussion form (question, criteria, helpers, rounds, budget, the cost check)
# and the report of one discussion (state, rounds, criteria, the digest). Every
# rule is `tole_desktop_model::discussions`; the page draws it and records the
# owner's presses (`ShellModel::discussions_*`), which the host takes one at a time
# with `ShellModel::take_discussions_call`. Scenes (`--scene NAME`): the form
# `discussions-new`, `-new-unchecked`, `-new-empty`, `-new-not-sent`,
# `-new-helpers-failed`; the list `discussions-list`, `-unknown`, `-empty`,
# `-failed`, `-stale`; the report `discussions-report`, `-report-running`,
# `-report-done`, `-report-reading`, `-report-failed`; and `discussions-hostile`
# (every word from outside). Tests: `ui/tests/discussions*.rs`.
# The Settings pages (F3, issue #1035; boards S9 Safety, S10 General and S16
# Helpers; `ui/src/settings/`): five groups (General, Safety, Helpers, Usage,
# Advanced) opened by the rail's Settings tile (#1442), the last tile of the
# rail in the Tab order, which is checked while the pages are open. They are
# an overlay on the shell (`ShellModel::settings`), not a section: a section or
# "New task" gives the area back, and an open task stays open. The page is
# READ-ONLY: no route of the serve writes its configuration, so nothing here is
# a field, a switch or a Save, and no setting that weakens safety is offered at
# all (the care levels are a picture of what is in force, the "always asks"
# list is fixed words, an expired question is "Don't allow"). The only presses
# are a group, a helper and "Read again" (recorded once for the host,
# `ShellModel::take_settings_refresh`). Where each row comes from:
#
#   Tole service, folders ... the window's own connection and folders (no route)
#   Version, protocol, access, features ... `GET /info` (read-only token says so)
#   Default model, models ... `GET /models` (the AI service and its key are in
#     the config file; the window never shows or changes a key)
#   Care level ... every task is made without `plan_mode`; fixed
#   Question expiry ... the approvals model's fixed wait (900 s); the serve's
#   Helpers ... `GET /profiles` (the `[profiles.<name>]` tables of the user
#     config): name, persona line, tiers, memory room, allow patterns; "New
#     helper" and editing are not offered (config file; `tole config check`)
#   Usage ... the usage the host gave the rail (unknown stays "Not known")
#   Notifications, adding or removing a folder, text size, language ... not
#     available yet / fixed in this version, said so in words
#
# A route that failed, was never asked or is a 404 on an older serve says so,
# each in its own words (never a zero, never an empty list). Every value from
# the serve is cleaned and cut by the model, none is an element key, and a
# value that looks like a credential (or sits under a secret-looking name) is
# drawn only as "Set (hidden)". That is a heuristic (`settings/redact.rs`), not
# a guarantee: names are matched by whole words and by an ending (`client_secret`,
# `x-api-key`, `db_password` yes; `Keywords`, `Author`, `auth=oauth` no), `\"`
# counts as a quote, and path- and URL-shaped text is shown (no `.` in the base64
# alphabet). A bare hex run is hidden only when it is the whole value or sits in
# URL userinfo: a commit SHA inside a sentence, path or URL is shown, one alone
# is hidden. Accepted limits, pinned by a test: free text such as "the password is
# hunter2" and a bare `Basic <base64>` are not recognised; `mcp:token:*` and
# `mcp:credentials:*` are hidden on purpose. The adapter also bounds each helper
# row (texts at 1,024 characters, lists at 64, the rest counted). Scenes (`--scene NAME`): `settings-general`
# (S10), `settings-safety` (S9), `settings-helpers` and `-helpers-second` (S16),
# `settings-usage`, `settings-advanced`, `settings-helpers-empty`, `-failed`,
# `-not-offered`, `-broken`, `-many`, `-hostile`, `settings-general-unread`,
# `-reading`, `-failed`, `-not-offered`, `-hostile`, `settings-safety-read-only`
# and `settings-advanced-unread`. Tests: `ui/tests/settings_{page,focus,hostile}.rs`.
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
# The approval card inside a task (board S4, `ui/src/task/approval.rs`): a task
# that waits for an OK shows the card of its request between the transcript and
# the composer, from the SAME queue as the Approvals page (`ShellModel::approvals`,
# `waiting_of`; the soonest request first, "N more" under it), and an answer is
# `ShellModel::answer_approval`, the one path that sends once, with the page's
# in-flight rule: answered here, the page cannot send it again, and the other
# way round. Links both ways: "Open in Approvals" picks the request there, and
# "Open the task" on the page opens its task. A task that waits with no request
# listed says so (`CARD_NOT_LOADED`), an expired request cannot be answered, and
# the card's text is cleaned by the model like the page's. The card sits in its
# own scroll area with a height cap. Scenes, all on `s4-allow.png`:
#
#   task-approval-create, -replace, -delete, -command, -two-waiting,
#   -other-task, -not-loaded, -sending, -not-sent, -time-is-up, -details, -hostile
#
# and on `s3-task.png`: task-tray (two chips, the held-back line) and
# task-tray-hostile (a hostile file name). Care shows in every task scene.
#
# The composer's extras (board S3; `ui/src/task/attach.rs`, model in
# `task/care.rs` and `task/tray.rs`):
#
# - Care ("Care: as configured" / "Care: ask me first" / "Care: look only" /
#   "Care: not known") is drawn as a STATEMENT with its reason, not yet as a
#   menu. The word comes from the serve's own report (`care` of
#   `GET /sessions/{id}/status`, read with every status), never from what the
#   window last asked for; a serve that says nothing, or a word the window does
#   not know, reads "not known", never "as configured". A task made in plan
#   mode starts as "look only". The serve's care route only makes a task
#   stricter, never looser, and plan mode is chosen when a session is made.
#   It is not a Tab stop. `TaskCare::choices` lists what a menu could offer
#   (never a looser level); the control is not drawn yet.
# - The image button is drawn DISABLED with its reason ("its connection to Tole
#   carries words only"). The serve takes images (`POST /sessions/{id}/images`,
#   then `images` on the prompt, and `tole-client` has `upload_image`), but the
#   desktop's `TaskCall::Send(String)` and the driver's send (`images: Vec::new()`)
#   carry text only, and no file dialog is wired (`Tx::open_files` and
#   `El::on_drop_files` exist in Rune). So the tray (chips with a cleaned name
#   and a size, a remove button each and the model's limits: png, jpeg, gif or
#   webp, at most 10 MB each, at most eight) is modelled and drawn, `TaskPage::attach`
#   is the call a file dialog will make, and Send stays text-only: while the tray
#   holds an image the message is NOT sent (the words stay in the box and a line
#   says so) rather than going without it. Nothing reads a file, and a chip's
#   key holds the task and a counter, never a name or a path.
# - Of the four S12 "moments" inside a task (question, problem, done, welcome
#   back) only "All done" is drawn; the other three need serve and tool work
#   that does not exist. The connection part of S12 is drawn, see "First
#   moments".
#
# R3 for this page, not for a stand-in view (a debug build's numbers are not
# gate numbers; the gate is the owner's, on the real Mac):
#   cargo run --profile perf -p tole-rune-harness --bin task_r3
#
# The side panel (board S3, #1031; `ui/src/task/panel/`, model
# `tole_desktop_model::task::TaskPanel`): four tabs beside the transcript
# (Files, Changes, History, Usage), a hide/show button, the Files search box and
# sort, and per tab the states loading, empty, "not available", failed (the
# model's words), stale and "partial" (still being read, or cut). Its scenes,
# all `task-panel-NAME`: changes, changes-programs-only, changes-empty, changes-partial,
# changes-reading, changes-stale, files, files-by-path, files-cut,
# files-no-match, files-searched, files-unavailable, files-empty, files-folder,
# files-folder-empty, files-folder-missing, hidden, history,
# history-cut, history-empty, usage, usage-failed, usage-partly-reported,
# usage-unknown, hostile-changes, hostile-files, hostile-history, unnamed-changes,
# unnamed-history.
#
# Not drawn yet: sending images (see above), the question, problem and welcome-back moments of S12 inside a task (the "All done" card is drawn, scenes `task-done-*`), a jump from a History row to its place in the
# transcript (a History row is drawn as a line, not a button: the model has the jump,
# nothing is wired to it), and the file list of a task (no serve route).

# The home page (board S2, #1030; `ui/src/home/`): the title, the folder chips
# (the picker), the composer card (the folder the task will work in, the box,
# "Enter to start", Start) and the three starter cards. The rules are the
# model's (`tole_desktop_model::home_compose`), the words are
# `strings::home`, the Tab stops are `home_stops` (the folders, the box, Start,
# the cards). Start (or Enter in a box with words; Shift+Enter breaks the line)
# takes the words OUT of the box and holds them while the host makes the task, so
# a second press makes no second task (Start reads "Starting" and is not a
# control); `ShellModel::take_start` hands the host a `Start { folder, words }`
# once. The host answers with `start_failed(problem)` (the words come back into
# the box, with what was typed since after them, and the page says why) or
# `start_succeeded(id)` (the words go into the new task's own composer, which
# sends them when its driver is connected: `TaskPage::first_message`, the
# model's `FirstMessage`; until then they sit in that box, and a refused send
# gives them back there with the task page's usual note). A blank box opens an
# empty task. A starter card puts its words in the box for the owner to change;
# it is offered only while the box is blank or holds a card's own words, so it
# never overwrites the owner's. Scenes: `home-composer`, `home-typed`,
# `home-card-picked`, `home-starting`, `home-start-refused`, `home-hostile`.
# Tests: `ui/tests/home_compose.rs`, `task_first.rs`, `app/tests/start_home.rs`.
#
# Left out of the board because nothing behind it exists: the paperclip (the
# first message carries no image; attachments are the task composer's model but
# `POST /sessions` takes no first message, so the words go as the new task's
# first prompt), the "Care: ask me first" level (no model for it), the folder
# chip as a drop-down (the chips above the card are the picker), "Pick up where
# you left off" (the app has no session index driver) and "Coming up" (no
# schedule feed for the home page).

## Running on a live serve

To try a CI-built binary on a Mac without a Rust toolchain, see [docs/desktop-try.md](../docs/desktop-try.md) (workflow `.github/workflows/rune-desktop-build.yml`).

The third crate, `app` (`tole-rune-app`, binary `tole-desktop-rune`, kind bin),
is the Rune window on a real local `tole serve`: the headless app of
`crates/tole-desktop` (supervisor, drivers, backend; default features, so never
the GPUI toolkit) feeds the same shell model the harness fills with fixtures.
It is the only crate of this workspace that depends on `tole-desktop` (by path),
and through it on `tole-client` and `tole-core`; none of the three is named in a
manifest here (`scripts/arch-check.sh desktop` refuses it).

```sh
cargo build --release -p tole-cli                  # from the repository root: target/release/tole
export PATH="$PWD/target/release:$PATH"            # the window starts the `tole` it finds there
cd desktop
cargo run --release -p tole-rune-app --bin tole-desktop-rune
```

macOS and Linux only (the supervisor has no Windows transport yet). The folder
you run it from is the first working folder and the serve's workspace; it must
not be `/` or your home folder (the window then says so and starts nothing). The
app finds the `tole` binary next to the desktop binary, else in an absolute
directory of `PATH` (a relative entry is skipped): put `target/release` of the
main workspace on `PATH` by its absolute path (or copy the binary next to
`tole-desktop-rune`) so the window starts the build you just made. A serve that
is already running for your user is attached to, not replaced, and closing the
window leaves it running.

Environment (what the app reads; no `TOLE_*` variable is read by the host or by
`Boot`): the current directory (the workspace), `XDG_RUNTIME_DIR` (the serve's
private directory is `$XDG_RUNTIME_DIR/tole-desktop`, else
`<temp dir>/tole-desktop-<uid>`), `HOME` (to refuse the home folder), `TMPDIR`
and `PATH` (to find `tole`). Rune reads no flag of this process: the command line
is `--help` and `--version`, nothing else.

What works with a live serve:

- the window opens at once and the first frame says "starting"; the connection
  dot, the notice and its button (Try again, or Restart Tole, whichever the
  failure calls for) follow the serve, and a press of the button reaches the
  supervisor once;
- the sidebar counts (approvals, skills and tools, automations) follow the
  drivers, and read "?" until a driver has read them, never zero;
- "Start" on the home page makes a session in the selected folder and opens it
  as a task that takes the main area; with words in the box they are that
  task's first prompt (sent once, when its driver is connected), without any it
  opens an empty task. A refusal (too many open, not connected, still starting
  the last, the serve could not make it, no app) is said under the composer in
  the model's words and the words are back in the box, never lost and never
  sent twice (`app/src/start.rs`; the host knows the task this start made as
  the one that was not open before, so a row the owner opens meanwhile is not
  taken for it);
- the sidebar lists the serve's sessions, past and live (the index driver reads
  `GET /sessions/index`, up to 500 rows, newest first, again every 30 s), grouped
  by folder with the quick chats last, with the tasks open in this window laid
  over them (at most three: their title, whether they run or wait for an OK, and
  the index's time); a list nobody has read, or that could not be read, is
  "not known" and never "no tasks" (with tasks open here, only those are
  listed), and a list the serve could only give in part shows its rows; pressing
  a row, open or past, opens it through the app's open path (the fourth open
  task is refused with the "too many open" line under the composer; a past row is
  made live first, see "Opening a past task" below);
- the clock of the rows moves once a minute, and nothing polls while the window
  is idle: the app's change signal wakes the Rune loop;
- closing the window ends the app in order (backend, link, serve let go of and
  left running) and prints one line on stderr with what did not finish in time.

The six pages are connected (`app/src/pages/`, one module each, installed by
`run_shell`; `PageHooks` in `app/src/hooks.rs` is the seam and `NoPages` stays
for a test that wants none). Each hook takes the owner's presses out on every
pump and reads the app in only when the app said something changed and its page
is shown (a change that came while another page was shown is read when the page
is opened, before it is drawn):

- Approvals: the driver's queue is copied into the page (`Source::approvals_state`,
  added for this) and replaced on every change; the owner's tab and picked card
  survive the replacement and are told to the driver; an answer is handed to
  `Source::approvals_call` once, and one the app cannot take (no serve, inbox
  full) is `approval_not_sent` (the card says nothing was sent). A failed or
  conflicting answer is the driver's to apply and shows in its next queue, so
  `approval_answer_failed` is not called. The clock the page judges time by is
  the host's, moved on every pump while the page is shown.
- Automations: the driver's view in (the model's `AutomationsView` is a field
  for field mirror), each press out once and oldest first
  (`Source::automations_call`); a switch the app cannot take puts the model's
  "not reached" notice on the page until it is dismissed; "Open in Approvals"
  picks the request in the Approvals queue.
- The approval card of a task: the Approvals hook reads the driver's queue while
  the page OR a task is shown (`watching`), so the card of the shown task is
  current; an answer pressed in a task goes through the same hook as the page's
  (`take_approval_decision`, once). The tasks hook runs after it in a pump, so a
  task shown for the first time gets its card one pump later (the hook order is
  pinned by `app/tests/hooks.rs`).
- Skills and tools: `Source::skills_page` in (`adopt_skills`), one
  `Source::refresh_skills` per Refresh press; a source with no page is the page
  that was not read.
- Settings: the three reads of the serve (`GET /info`, `/models`, `/profiles`)
  are made by their own driver thread (`driver/settings`, `Source::settings_read`)
  only when asked: once when the pages open, once per "Read again" press
  (`Source::refresh_settings`); there is no timer. A 404 is "not offered", any
  other failure "failed"; no serve is "not read". No write route exists, so the
  page sends nothing.
- Task page: the open tasks (`set_open_tasks`) and a view of each (the driver's
  `TaskView` turned into the model's, without `deciding`, `undecidable` and
  `approvals_stale`) in; the page's calls (`Source::task_call`) and closed tabs
  (`Source::close_task`) out, a refused prompt or note giving its words back to
  the box (`call_refused`); a task row pressed on the sidebar is opened by the
  host. A task whose driver is being made again keeps its last view.
- Discussions (`pages/discussions.rs`): `Source::discussions` in (the driver's
  view, mirrored into the model's `DiscussionsView`) and the page's presses out
  through `Source::discussions_call`, once each and oldest first; a press the app
  cannot take (no serve, inbox full) goes back as `call_refused`, which words it
  on the page, and nothing is retried. The host tells the driver which report is
  open (`Select(Some(id))`) and `Select(None)` when the owner leaves the page, so
  an open discussion is read only while its report is on screen. See "The
  Discussions page" below.
- Sidebar list (`pages/groups.rs`, the `groups` hook): `Source::session_index`
  (the index driver's list, `tole_desktop_model::SessionIndex`: unknown, ready,
  partial or unreachable) and the open tasks go to `SessionIndex::groups`, the
  model's one rule for what is kept (ids the serve can have given, once each,
  names cleaned and cut), the overlay of a listed task that is open, the
  grouping, order and counts; the host adds only "serve not ready is not
  known". The model gives the groups together with a note (`IndexGroups`), which
  the shell draws under the list: "Some sessions are not listed" for a partial
  list, "Only the tasks open here are shown" when the index was not read (the
  open tasks alone, with no empty header for the other folders). Presses are
  the host's (`LiveHost::pump` forwards a row to `Source::open_task`).

Boards drawn in Rune so far: the home page (S2), the task page (S3) with its
approval card (S4), Approvals (S5), Automations (S6), Skills and Connected tools
(S7, S8), the Settings pages (S9, S10, S16; read-only, opened by the rail's
Settings tile, see the Settings paragraph above) and Discussions with its report
(S14, S15), and the connection part of the first setup (S1) and of the recovery
moments (S11, S12), see "First moments" below. Not drawn: the key form of S1 and
three of the four moments inside a task of S12 (All done is drawn).

What is still a placeholder: a task row has no preview and no reply
counter (`GET /sessions/index` carries neither; a task open here and not yet
listed has no time either). Images cannot be sent from the composer yet (the tray
is drawn, Send stays text-only) and Care is a statement, not a choice (the
serve's route can only make a task stricter, and the control that would ask for
it is not drawn yet). Nothing
here has been run in a window in the container that wrote it (no display): see
"Hand-check on a Mac" below.

Without a display, `cargo test -p tole-rune-app` runs the host against a double
of the app and the real view and `poll` in a headless Rune runtime.

### Opening a past task

The serve streams events and takes prompts for a live session only, so a row of
the index that is not live is made live before it is followed: the owner's press
asks the serve once (`POST /sessions {"resume": id}`, through the `Api` seam's
`resume_session`, off every UI thread, by `Backend::open_past_task`), and the
task's driver starts when the serve has answered, whatever the answer was. The
rules, in `crates/tole-desktop/src/backend/resume.rs`:

- Only a press asks. A row that is merely listed asks nothing; a press on a tab
  that is open asks nothing (a task is asked about once for as long as it is
  open); a restart of the serve, which makes the drivers again, asks nothing (the
  task then reads as not connected until the tab is closed and the row pressed
  again, which is a new press).
- Only a row the index lists as not live asks (the model's
  `SessionIndex::wants_resume`), and only an id of `[A-Za-z0-9_-]{1,64}`: any
  other never reaches the client. A live row, or an id the index does not list
  (a task made a moment ago, or an index nobody has read), is opened as before.
  The serve answers a resume of a session that is live already with
  `alreadyLive` and changes nothing (a busy turn is not disturbed), which counts
  as success here, so an index that is a little old costs one call, never a
  second attach.
- The open set, the three-task cap and the stream budget are as for any task:
  the tab and its place are taken at the press, the driver (and its stream, and
  the approvals driver's follow of the session) only after the answer. At most
  three resume calls are out at once; one more reads "busy" without asking.
- Every outcome is a state the page words (`tole_desktop_model::task::Resume`):
  "Opening this task again." while the serve is asked (no history yet: there is
  no driver), nothing to say after a success, and after a refusal "Read only.
  Tole could not open this task again." with the reason under it and the history
  shown (404 not in this folder, 409 open elsewhere or its profile is gone, 503
  the serve is full, a transport failure or a serve that was replaced meanwhile,
  any other status). The serve's own message is never shown, and a failure is not
  told for a task whose stream is up. The words are in `strings::task`; the views
  only draw them (`status_line`, `view_tone`, `composer_hint`).
- No retry. A failed resume stays until the tab is closed; the page has no
  button for it (closing the tab and pressing the row again is the retry).

Not done: the `interrupted` flag of the answer (the serve settled a turn a crash
cut off; the history shows it) is not worded; a resume always names no folder,
so the serve uses its workspace (a session recorded under another folder of a
shared `--sessions-dir` answers 404 and reads "no longer in this folder's
list"); and no scene of the harness draws the two new states (the window test
reads their words from the accessibility tree).

### The Discussions page

Routes of the local serve that the page uses (all through `tole-client`, in
`crates/tole-desktop/src/adapter/discussions/` and `driver/discussions/`):

| Use | Route |
|-----|-------|
| the list, read at open and again every 15 s | `GET /discussions` |
| one discussion (state `running`, `closed` or `interrupted`), every 5 s while open and 30 s once closed, only while its report is shown | `GET /discussions/{id}` |
| the cost check, a dry run, never starts anything | `POST /discussions/estimate` |
| Start, the one costly and outward call | `POST /discussions` (202) |
| Stop, Resume | `POST /discussions/{id}/stop`, `POST /discussions/{id}/resume` |
| the helpers the owner can pick, every 120 s | `GET /profiles` |

Rules:

- The owner chooses the helpers, or Tole proposes them and the owner confirms
  before anything runs (docs/design/desktop/README.md, "Intended differences").
  The serve has no proposal route, so "Let Tole choose" is a quiet card that says
  it is not available yet; the owner's own pick is the only way to start. A
  discussion that a model started is an approval (the Approvals page's job; this page starts none on its own).
- Start is a real button only when the cost was checked for exactly this form
  (`StartGate::Ready`); an edit makes the estimate stale and the button a label
  with a hint until the check is run again. One press sends once: the page holds
  `sending` until an answer for that attempt or 90 s (`SEND_TIMEOUT_MS`), a second
  Start, Stop or Resume of the same discussion meanwhile is dropped (the answer of
  an earlier attempt that still stands in the view does not unlock a retry), and
  the driver sends no twin either, an id-less Start included. The notes under
  Start (a failed cost check, a failed start, "pressing Start again is safe") are
  said only while the form is the one they were made for, and the reassurance
  only while the same id would be sent. A start names its own id (`d-<base36 ms>-<base36
  counter>`), so a reply that was lost is repaired by the serve's 409 "already has
  a contract" for that id, which counts as started. Plan mode also answers 409 and
  is worded as such. There is no retry; a failure is worded on the page.
- Limits are the serve's, checked by the model before anything is sent: a question
  of at most 12,000 characters, 1 to 12 criteria of at most 400 characters, 1 to
  16 helpers, 1 to 10 rounds, ids of `[a-z0-9-]` up to 48 bytes. The form asks for
  criteria because the serve requires them.
- The rail's "needs you" count is the open discussions that are interrupted. It is
  "?" until the list was read, is current and complete (the serve cuts its list at
  200 discussions without saying so, so a list of 200 rows is never counted) and the liveness of every
  open row is known (the driver probes every open row, one at a time, one a second, and starts
  a new round 60 s after the last began, so a reading is about a minute old; a round of more
  than 60 open rows takes longer than that, so with more than 60 open rows the count is "?"
  too; a probe that fails, names another discussion or gives a state the
  page does not know leaves the row unread, so the count is "?" again); it is
  never zero by default. A probe that was out when a stop or a resume was
  answered is dropped, and the stopped discussion is read first.
- A start answered with success but with another discussion than the one it named (the
  serve echoes the id it was given, so an honest serve never does) is "unclear", not a failure
  and not a start: the page says the answer named a different discussion, asks for the list,
  and keeps Start locked until the list has been read again or the form has changed, so a
  blind second start cannot happen. A start answered after the form changed is said once ("a
  discussion you started earlier is running") and the list is asked for; the same id answering
  again later (the form put back, or a 409 "already has a contract") still closes the form.
- The pump clock: the shell's `now_ms` moves once a minute, so the host sets
  `ShellModel::discussions_clock` on every pump and presses and `adopt` use it.
- Every word from the serve or a model (question, criteria, helper names, the
  digest, ids in messages) goes through the model's `printable` and a length cut
  and is never an element key (keys are positions).

Not available, and not drawn rather than faked: a helper's own words (the report
carries the digest and the rounds only), a Tole proposal of helpers, "use option
B" and "save to memory", money and time (the report counts tokens and rounds),
the `tools` and `tool_approvals` fields of a discussion (#1039), and the event
stream `GET /discussions/{id}/events`, which the driver does not use (it polls,
so a discussion on screen is up to 5 s old, and says "may be out of date" after a
missed read).

### The task side panel and the rail's gauge

Data comes only from what the serve gives, and no route is added for it:

- **History** is the owner's prompts, **Changes** the files the session wrote,
  edited or deleted (the tools `write_file`, `edit_file`, `delete_file`, by the
  `path` of the call; any other call that changed something is counted as "and N
  other changes", not listed), both read from the transcript the driver already
  holds (`PanelFeed::of_transcript`). Both say "partial" while the history is
  still being read (its own words when the read gave up at its page bound: "stopped", and with no rows "could not read this"), and when they were cut (the latest 200 rows are kept, a
  file edited twice is one row).
- **Usage** is `GET /sessions/{id}/status`: `usage_report` (steps, tokens, the
  cost of the turns) and `contextWindow` / `contextUsed`. The driver reads it
  once the history is in (a task used before) and after every turn that ends,
  asks again a few times with a growing wait when the serve answers no report
  (it does while a turn holds the session), and keeps the report of any status
  answer. Unknown stays unknown: no report, no step that reported tokens, a
  window or a used count of 0, or no turn with a cost is "Not reported", never a
  zero; a usage never read is "not read yet".
- **Files** has no serve route (the serve cannot list a task's files), so the tab
  lists the files the history says Tole saved or edited (never a folder, none
  that were deleted), each with what was done to it, and says that is what it
  lists; a task that wrote nothing says so. "Open the folder" at the top asks the
  desktop host (not the serve) to show the task's folder in the file manager; it
  is drawn only for a task whose folder is known, and a failed open is told in the
  model's words under it. A serve that could list the files would give the same
  rows (scene `task-panel-files`); the state "Tole cannot list the files of a task
  yet." is kept for a host that says a tab has nothing (scene
  `task-panel-files-unavailable`).
- **The rail's gauge** (`PageHooks::usage`, `pages/usage.rs`) is the context
  fullness of the task in the main area, from the same status read; nothing is
  drawn when no task is shown, the task has no view yet, or the serve gave no
  window or used count. It never shows another task's number.
- Text from outside (prompts, paths, the serve's failure words) goes through the
  model's `printable` when the panel takes it, is cut to a line (80 characters a
  prompt, 160 a path) and never becomes part of an element key; the feed is also
  bounded by the panel (200 prompts, 200 changes, 2,000 files, 200 files drawn)
  whatever a driver gives it.

### Hand-check on a Mac

```sh
cd desktop && cargo run --release -p tole-rune-app --bin tole-desktop-rune
```

from a project folder, with `tole` on `PATH`: the window opens in "starting" and
settles to connected with the counts; Start with a sentence in the box adds a row
to the sidebar, opens the task and sends the sentence once; a starter card puts
its words in the box and starts nothing; quitting from the menu or the close
button prints `tole-desktop-rune: closed:` and leaves `ps` showing the `tole serve`; with `tole` off `PATH` the notice reads
that no binary was found and offers no button that does nothing; run from `/`
or from your home folder, the window opens and says it cannot use the folder.
Check that the window does not redraw while idle (Activity Monitor, CPU near 0).

Then, with the serve ready: Approvals lists a request a task is waiting on, and
"Allow once" sends it once and moves it to Decided (with the serve stopped, the
card says nothing was sent and the buttons stay); Automations shows the jobs and
a switch pauses or resumes one only when the serve answers, and a press on a
row opens "what happened" under the table (the run lines read from `GET
/cron/runs`; stop the serve and the line reads "Tole could not read what
happened" (the last rows stay, marked); a run that stopped to ask has "Open in Approvals", which
picks that request on the Approvals page); Skills and tools
reads both tabs, Refresh reads them again, and "Copy the command" on a card puts
the command on the clipboard (paste it in a terminal: it must be exactly the
line on the card, and it must not run anything by itself); the sidebar lists the sessions
this folder's serve knows (compare with `tole sessions list`), and pressing a
past one opens it in a tab, which reads "Opening this task again." and then
shows its history and takes a prompt (a past task another Tole holds open says
so and stays read only); a task opened in a tab takes a prompt, shows Stop while
it runs, and closing its tab leaves it running. A task that waits for an OK shows its card above the
composer with the same two buttons as Approvals (answer once there and Approvals
shows it Decided and not answerable again; "Open in Approvals" and "Open the
task" move between the two), Tab goes through the card's buttons, Details and
the link before the box, the card scrolls inside itself when it is tall, and the
composer's "Care" is a quiet label with its reason as the tooltip and the image
button is greyed out with its reason (no menu opens, nothing happens on a
press). Hover the two for the tooltips (Rune's `help`) and check them with
VoiceOver.

Discussions: the rail shows "?" and then the number of interrupted discussions
(compare with `tole audit --discussions`); the list groups needs you, running,
open and finished, and the open report follows a running one within a few
seconds; the new form needs its cost check before Start is a button, an edit puts
the check back, and one press of Start (try a double click) makes exactly one
discussion (`tole audit --discussions`); Stop and Resume send once; with the
serve stopped the page says nothing was sent; "Let Tole choose" is a quiet card
with no Tab stop; Tab walks the form in reading order, a helper is a checkbox,
rounds and budget are a radio group (VoiceOver reads them as such), and the text
boxes take IME input.

Settings (the rail's last tile): it opens on General with the
serve's version and the models it lists, "Read again" reads again (the button
says "Reading..." meanwhile); Safety shows the fixed "Tole always asks you
before it" list and no switch; Helpers lists the profiles of your config (try
a `[profiles.reviewer]` table in your tole config) and picking one shows
its persona line, tiers and allow patterns; with the serve stopped every row
says it could not read, never a number. Tab visits the Settings tile as the last
rail tile, then the list, then the groups, Read again and the helpers; the
window should not redraw while idle. Check the board match (S9, S10, S16), the
focus ring on a group and a helper, a very long helper name (cut with a mark),
and that nothing on the pages can be typed into or toggled.

The task page's side panel: with a task open, the panel sits at the right of
the transcript (Tab reaches the toggle, the four tabs, then Files' search and
sort); a prompt sent
shows in History at once, a file the task wrote shows in Changes after its step
finished; Usage reads "Not reported" in a new task and the figures after the
first turn ends; Files says it is not
available; with a VoiceOver or a screen reader the tabs read as a tab list with
the chosen one checked; a path with a right-to-left mark or a very long name is
drawn as one cut line. The rail's gauge follows the task shown and goes away on
the home page or a section.

Accessibility (the checklist is [docs/design/desktop/accessibility.md](../docs/design/desktop/accessibility.md)):
`ui/tests/a11y_scenes.rs` walks EVERY scene of the shell (one settled headless
runtime each) and fails on a focusable control with no name or with a hidden
character in it, on two nodes with one key, on a press with no keyboard stop, on
a difference between the model's Tab order and the controls the tree lets take
focus (two groups are listed with their reason: the status chips, one focus
group with arrow keys, and "New task" on a folder header, which Tab skips), on a
focusable node whose role names nothing and on a tab or switch whose state is
only a fill; the same file checks that the document names tests and icon-only
controls that exist, and
`tole_desktop_model::tokens_contrast_tests` pins the contrast of every text and
status colour at 4.5 to 1. New scenes join the rules through `scenes::all()`.
By hand on the Mac: Tab through each page against section 2 of the document,
read the rows of section 7 with VoiceOver, look at the focus ring on every
surface, and check Increase Contrast and Reduce Motion.

The first-setup and recovery moments (boards S1, S11, S12, #1037): the model,
`tole_desktop_model::moment`, turns the shell's connection, the supervisor's
`ServeState` and how each list was last read (`Reads`) into a title, lines, the
board's setup steps (each with its state in words), a glyph and one next step
(the owner action the notice already offers, words for a step only the owner can
take, or nothing); where the window cannot know (an AI key, how a list looked
before the connection went) it says "Unknown". Where a moment is drawn is the
model's rule too, `Moment::placement`: the whole page for Starting, Connecting,
Stopping, Stopped, NotSignedIn, Failed, Unreachable and NothingConfigured; a card
above the page that is open for Reconnecting and Stale; nothing new for a preview
and for a ready window. `desktop/ui/src/moment` draws them: the page follows
board S1 (a centred title, a mark that is never the only sign, the model's lines,
the checklist with each step's state as a word, and the one next step). A
`Next::Press` is one button that sends the same owner action as the notice's
button (`ShellModel::press_owner_action`), and while it is drawn the notice does
not draw a second one, so there is one button, one Tab stop and one send. The
same goes for the words: a moment's title and first line are the serve's own
sentence, which the notice also says, so while a moment says the notice's
sentence and the notice has no button left, the notice is not drawn
(`Notice::unless_said_by`): a reader hears it once. A page moment is drawn
instead of every page, so it says nothing about "the other pages" (only the
Reconnecting card, above a page that stays, says they may not be current). A
`Next::Words` is plain text and `Next::Nothing` shows nothing. The key step follows
`MomentInput::ai` and says "Unknown" while the host reports none; there is no key
form, no "Check my key" button and no AI-service chooser drawn yet (the host side
of the key is described below). The host (`desktop/app`, `LiveHost::run_hooks`) builds the
`Reads` from the pages' own state (`pages::reads`: approvals, automations, skills
and tools, the sessions index), only while the serve is ready and only when
something changed in the pump, and it leaves a source it cannot report out of
`Reads` instead of guessing; a quiet pump asks no driver and rebuilds no view.
Only a read that failed raises the stale card (it names those lists and says
that those pages may show old information, or nothing, because a failed Tasks
read with no task open draws nothing in the sidebar); a list read in part, such as an index
cut after many sessions, stays a fact the model knows (`Read::Partial`) and the
page that shows it says so (`ListNote::Partial`), but it raises no card. Scenes: `moment-page-*` and
`moment-card-*` (twelve, hostile text included). The words a serve gives in its
state lines (a start failure's last words, a folder path, a version) are cleaned
and cut by the model before any window draws them.
The AI service key (board S1 step 1, "Connect your AI", #1037) has its model and
its host side, and no form yet. Owner decision of 2026-12-07: the desktop keeps the
owner's key in the OS keychain and starts the serve it supervises with the key in
the CHILD's environment (`TOLE_API_KEY`, `TOLE_BASE_URL`, `TOLE_MODEL`); the key
never goes over HTTP (the serve has no route for it), into a file, a log, an error
or a screen. `tole_desktop_model::ai` holds `AiService` (OpenAI, OpenRouter, or
another service by an `https://` address, `http://` only for this computer; the
README's URLs and model), `clean_key` (a pasted key as a `Secret`) and `AiSetup`
(not set, saved, checking, works, refused, unreachable, not known yet) with a
reducer (a host passes on only what `AiSetup::apply` gave it; a test fails when
host code names `Works`) in which only a provider fact (an HTTP 401 or 403 from the service, a
failed connection, a success) says more than "not known yet". In
`tole-desktop`, `ai_key::AiKey` reads and writes the keychain (macOS login
keychain through `security-framework`; every other system has no store yet and
saves nothing), `ai_key::flow` saves, checks and removes, and
`Supervisor::set_provider` restarts the serve with or without the key. A check
restarts the serve and reads `GET /models` once: for a serve this supervisor just
started with the key that is evidence the serve took it (a read that says nothing
of the key itself), not that the service accepts it, so the step stays "Not known yet" until the
serve reports a structured fact about a call to the service (one small function,
`ai_key::flow::provider_fact`, is where that will be read). The setup moment's key
step follows `MomentInput::ai` (`App::ai_setup()`), and says "Unknown" while the
host reports none. Not built: the S1 form itself, the App commands that call
`ai_key::flow` (the next change), a Secret Service store for Linux and the
Credential Manager for Windows, and a model-name field for "Another service" (the
board has none; without one that service is asked for `gpt-4o-mini`). The saved
choice of service is kept in the SAME keychain entry as the key (`bind_key`; the
repository has no preferences file for the desktop), so a failed write or a crash
cannot leave a new key beside an old address. What the serve says on its standard
error is cleaned of the key as each line arrives, before it is cut or kept (an
exact copy only: a masked or encoded form a provider echoes is shown as said).
The key stays in the window process for as long as it runs, in the same address
space as Rune, and that process is not non-dumpable (threat-model.md, the row
"The per-launch credential in a Rune process"). Removing the key when the serve
cannot be stopped says so (the key may still be in use); the supervisor then
stops that serve first and does not attach to it as the serve in use, FOR THE LIFE
OF THAT DESKTOP PROCESS: the mark is memory only, so after the desktop is started
again, or when the keychain entry is removed outside the desktop, it attaches to a
serve that answers as it would to any other, and that serve keeps the environment it
was started with (possibly the removed key) until it is stopped ("Quit completely"
or a restart; the words say so). Nor is the keychain read again after launch: a
second desktop process keeps the pair it read at its own launch and, if it has to
start a serve (the serve is gone, for a crash or a restart by the first window), gives
it that pair even when the first window removed it meanwhile. Reading it before each
start was left out because on macOS it can put a prompt in front of the owner from a
background restart, with the launch lock held. The keychain
code adds no `unsafe` (the desktop's one opt-in module is `supervisor/sys.rs`).
What these moments are not: board S11 (three kinds of request) is the approval
card, already drawn, and board S12's four moments inside a task are separate
work: its own build-status lines say the question needs a question tool in Tole
(not built), the problem needs a shared kind for a failed turn (#1023), the end
of a task needs a list of files read back from the history, and "Welcome back"
needs words for a task resumed after a crash. None of the four is claimed here.
