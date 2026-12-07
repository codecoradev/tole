# Accessibility checklist for the Rune desktop

Checkable, not aspirational: every row says which test fails when it stops
holding, or says plainly that it is a by-hand check on a Mac. The tests that
carry the rules are `desktop/ui/tests/a11y_scenes.rs` (over every scene of the
shell, `scenes::all()`, one settled headless Rune runtime each) and
`crates/tole-desktop-model/src/tokens_contrast_tests.rs`. The document is
checked too (rule A8): a rule row that names a test that does not exist, a page
with no focus-order section, or an icon-only control that no scene draws fails
`a11y_scenes`.

Run the checks (from the repository root):

```
(cd desktop && cargo test --locked -p tole-rune-ui --test a11y_scenes)
cargo test --locked -p tole-desktop-model tokens_contrast
```

Status, 2026-12-07. Nothing here was run in a real window, with VoiceOver or on
a Mac: the tree the tests read is Rune's own accessibility tree
(`Runtime::accessibility_tree`, the one handed to the operating system), and
what a screen reader makes of it is the by-hand part (section 7).

## 1. The rules that are tests

| Rule | What it says | Test | File |
|---|---|---|---|
| A1 | Every control the keyboard can reach has a name a reader can say: not empty, no hidden or bidirectional character; a text input needs its own label (a placeholder or a value is not a name) | `a1_every_control_the_keyboard_reaches_has_a_name_a_reader_can_say` | `desktop/ui/tests/a11y_scenes.rs` |
| A2 | No two nodes of a scene share a key | `a2_no_two_nodes_of_a_scene_share_a_key` | `desktop/ui/tests/a11y_scenes.rs` |
| A3 | Every control that takes a press can also be reached by the keyboard | `a3_every_press_has_a_keyboard_stop` | `desktop/ui/tests/a11y_scenes.rs` |
| A4 | The keys of the model's Tab order are all drawn and take focus, and every keyed control that takes focus is in that order, except the two listed groups (section 6) | `a4_the_models_tab_order_and_the_tree_name_the_same_controls` | `desktop/ui/tests/a11y_scenes.rs` |
| A5 | A focusable node has a role that names what it is (never a plain container or a label) | `a5_a_focusable_node_has_a_role_that_says_what_it_is` | `desktop/ui/tests/a11y_scenes.rs` |
| A6 | A tab or a switch says its state in the tree (selected or toggled), not only in a fill | `a6_a_tab_or_a_switch_says_its_state_in_the_tree` | `desktop/ui/tests/a11y_scenes.rs` |
| A7 | The rules above can fail: each is run on a fixture with one fault put in and must report it | `a7_every_rule_is_quiet_on_a_clean_fixture_and_loud_on_its_fault` | `desktop/ui/tests/a11y_scenes.rs` |
| A8 | This document names tests that exist (live `#[test]` functions, not comments), a focus-order section for every page and icon-only controls that are drawn | `a8_the_checklist_names_what_exists` | `desktop/ui/tests/a11y_scenes.rs` |
| C1 | Each of the four text tokens (primary, secondary, muted, faint) reads on every surface at 4.5 to 1 (WCAG 2.x) | `every_text_token_reads_on_every_surface_at_4_5_to_1` | `crates/tole-desktop-model/src/tokens_contrast_tests.rs` |
| C2 | The status and accent colours (accent, ok, amber, danger) and every tone colour (done, waiting, failure, nothing claimed) read as text on every surface at 4.5 to 1 | `every_status_and_accent_colour_reads_as_text_on_every_surface` | `crates/tole-desktop-model/src/tokens_contrast_tests.rs` |

How the tests were proved able to fail: A1 and A2 were run with the label of the
Copy-the-command button emptied and the key of "New task in a folder" made the
same for every folder, and both reported it with the scene names; C1 and C2 with
`text_faint` darkened. A7 keeps that proof in the repository for A1 to A6.

## 2. Focus order per page

The order Tab visits is the model's, and the views add no stop and drop none
(A4). The shell's own order comes first on every page: the sidebar toggle, the
seven rail tiles (`Section::RAIL`: the six of `Section::ALL`, then Settings), the sidebar list (search, status filter, the
two tabs, then each group header and its rows), the notice's button while there
is one (the only stop the model has no entry for), then the page's own stops.
Where a hidden sidebar drops the list, the rail stays. Real Tab presses through
a runtime check this in `focus_order.rs`, `approvals_keys.rs`,
`automations_focus.rs`, `skills_focus.rs`, `task_keys.rs` and `home_compose.rs`.

### New task

Folder chips (`HomeStop::Folder`), the box (`Composer`), Start (only while it is
a control), then the starter cards in the order of `starters()`
(`crates/tole-desktop-model/src/home_compose.rs`).

### Search

Not built: the page draws the model's "This page is not built yet" and has no
stop of its own.

### Approvals

The two tabs (Waiting, Decided), the rows of the shown tab, then the card's
controls: Don't allow, Allow once (only while the card can be answered, so the
last stop is never an answer), Show technical details, then the link to the
task (`approvals::page_stops`).

### Automations

For each job its row and then its switch, the notice's Dismiss button while
there is a notice, then the "Open in Approvals" links of the runs whose request
is known (`automations::page_stops`). A run with no known link has no stop.

### Discussions

Not built in this tree: the page draws the model's "This page is not built yet".
The Discussions branch adds its own section here with its change.

### Settings

The rail's last tile opens it; it replaces the page of the section and the task
page. The model's `SettingsState::stops`: the five groups of the navigation
(General, Safety, Helpers, Usage, Advanced), "Read again", then, on the Helpers
group once the helpers were read, one stop per helper. A closed page has no
stop. A1 to A6 run over its scenes (`settings::scenes`), which `scenes::all()`
includes; nothing failed on them.

### Skills and tools

The two tabs and Refresh (`FocusTarget::SkillsTab`, `SkillsRefresh`), then each
"Copy the command" button in the order of `SkillsPane::copy_offers`.

### Task view

It replaces the section's page. The model's `task_stops`: for each open task its
tab and its close button, the button that starts another task, the link to the
Approvals page while the task waits for an OK, Stop while it can be stopped,
for each "Working" group in the transcript its fold and, when open, its
"Show technical details", Jump to latest while the list is away from the end,
then the card of the request the task waits on (Don't allow, Allow once, Show
technical details, Open in Approvals), the remove button of each image in the
tray, the box, Send, and the side panel (its toggle, its four tabs, the Files
search and sort when they are shown).

### First moments (boards S1, S11, S12)

The moment of `tole_desktop_model::moment` is drawn by `desktop/ui/src/moment`,
either as the whole page (`Placement::Page`: Starting, Connecting, Stopping,
Stopped, NotSignedIn, Failed, Unreachable, NothingConfigured) or as a card above
the page (`Placement::Card`: Reconnecting, and Stale, which only a failed read
raises, never a list read in part); a preview and a ready window
draw nothing. It adds at most one stop: the button of its `Next::Press` (the
same owner action as the notice's button, drawn only while an app can press it),
and none for `Next::Words` or `Next::Nothing`. While a moment draws that button
the notice does not draw its own for the same action, so one action is one
button, one stop and one press. The stop sits after the sidebar's list and the
notice, before the page's own stops; a page moment leaves none of the page's
stops in the order, because that page is not drawn. The region is labelled
`MomentView::label` (the title, then the first line, so those two texts are
hidden from the tree and not read twice), the checklist is a list whose rows are
`Step::label` ("<step>: <state word>. <note>"), and every mark is hidden. The AI
key step reads "Unknown"; no field, check button or service chooser exists for
it. Tests: `a_button_that_a_moment_draws_is_the_only_one_for_its_action_and_the_only_stop`,
`real_tab_presses_walk_the_order_of_every_moment_scene_and_end_on_the_button`
(`desktop/ui/tests/moment_focus.rs`), `the_checklist_names_each_step_with_its_state_in_words`,
`every_mark_is_hidden_so_no_unnamed_image_is_in_the_tree`
(`desktop/ui/tests/moment_page.rs`); the model pins the rule
(`a_press_is_offered_only_where_the_serve_has_an_owner_action_and_only_once_per_view`).
The moment scenes (`moment-page-*`, `moment-card-*`) are in `scenes::all()`, so
A1 to A6 walk them.

## 3. Labels for icon-only controls

A control with no visible text takes its label from the model's strings and
hides its icon from the tree (`a11y_hidden`), so a reader hears one name and
not a glyph. A1 proves the name is not empty; this table lists the controls
that have no visible words, which are the ones a label can be forgotten on.
Rule A8 fails when a listed key (a trailing `*` means any key with that
prefix) is not drawn by any scene.

| Key | What it is | Name a reader hears |
|---|---|---|
| `sidebar-toggle` | Hide or show the sidebar | "Hide the sidebar" or "Show the sidebar" |
| `rail-section-*` | A tile of the rail (seven, Settings last) | The page's name; the count is its description |
| `sidebar-group-new-task-*` | The plus on a folder header | "New task, <folder name>" |
| `task-close-tab-*` | The close mark of a task tab | "Close <task title>" |
| `task-attach` | The plus beside the box (disabled: the window cannot send images yet) | "Add an image", with the reason it is off as its description |

## 4. Contrast tokens

From `tokens::DARK`, the only theme. Ratios are computed by the test
(`tokens_contrast_tests.rs`), against the three surfaces (`background`, `panel`,
`raised`) and the three tinted surfaces of the approval card. Lowest of the
six:

| Token | Lowest ratio | Rule |
|---|---|---|
| `text_primary` | 12.3 | C1 |
| `text_secondary` | 9.4 | C1 |
| `text_muted` | 6.7 | C1 |
| `text_faint` | 4.8 (hints, captions, disabled text, the `Neutral` tone) | C1, C2 |
| `accent`, `ok`, `amber`, `danger` | 7.2 | C2 |

Not covered, and said so: the `line` token (hairline borders and dividers) is
1.04 to 1.33 on every surface, far under the 3:1 WCAG 1.4.11 asks of a boundary
that identifies a control. No control relies on its hairline alone (each has a
label or a named icon), so it is a decoration, and it is a known gap of the
design, not a pass. Also not covered: the focus ring (Rune draws it; its colour
and contrast were not read, see section 8), text over the accent fill of a
primary button, and any light theme (there is none).

## 5. No state by colour alone

Every state has a word or a mark besides its colour. Where the model owns the
state, a test pins it.

| State | Besides colour | Where it is pinned |
|---|---|---|
| Connection (preview, connecting, connected, not reachable) | The words of `strings::status_label` and the notice's text | `shell.rs` and `notice/data.rs` tests |
| First moments and recovery | A title, a line, a `Glyph` (info, waiting, retry, locked, warning) and step states in words ("Done", "Waiting", "Needs attention", "Not set", "Unknown") | `every_moment_has_a_title_a_label_and_a_mark_apart_from_colour` |
| Kind of an approval request | An icon, a sentence and a label on every card ("so the kind never depends on colour alone", board S11) | `approvals_card.rs` |
| A selected tab or a switch | The tree's selected or toggled state | A6 |
| The rail's current page | The tile is a button that is checked, and the header's breadcrumb names the page | `rail.rs`: `the_selected_section_is_pressed_and_a_press_selects_through_the_models_reducer` (`desktop/ui/tests/rail.rs`); A6 does not cover it (a rail tile is a button, not a tab) |
| A count that is not known | "?" and never a zero | `shell_badge_tests.rs`, `waiting_badge` |
| A list not read, partial or stale | The model's words under it ("Not read yet", "Read in part", the stale line) | `strings/panel.rs`, `list_note` tests |

Known gap: the current page's tile in the rail is a fill (`raised`, 1.1:1 on
the window) and a brighter mark. The tree says it is checked and the header
names the page, but a sighted person has only a faint fill and a colour change
on the tile itself.

## 6. A keyboard path for every press

Rule A3 proves every control that takes a press takes focus. Two groups take
focus but are not Tab stops of the model's order, and A4 lists them with their
reason:

- `sidebar-filter-*`: the status chips are one focus group. One Tab stop (the
  chip that is on, else the first), arrow keys inside it.
- `sidebar-group-new-task-*`: "New task" on a folder header has tab index -1: a
  pointer and a reader's press reach it, Tab skips it. The keyboard path to the
  same act is the New task page: the folder chip, then the box and Start. This
  is a gap in the order of the sidebar (the model has no stop for the action),
  recorded here and not a pass.

The Quick chat group header is a Tab stop (the model lists it) that does
nothing, and is announced as a heading and not as a button (`sidebar/group.rs`).

Keys that do what a press does are tested where they exist: Enter starts a
task from the box and Shift+Enter breaks the line (`home_compose.rs`), Space
presses a focused tab, Refresh, switch or Stop, Enter opens a row of the
automations table (`skills_focus.rs`, `automations_focus.rs`, `task_keys.rs`).

## 7. What VoiceOver should read (by hand, on a Mac)

The expected phrase is the node's name, then its role, then its state. These are
what the tree holds today; whether VoiceOver says them so is the check.

| Control | Expected |
|---|---|
| A rail tile | "Approvals, button", checked for the current page; the count after it as the description |
| A sidebar tab | "All, tab, selected" with the count |
| A task row | The task's name, button (its preview and time are hidden from the tree) |
| The box | "What would you like Tole to do?", a text field |
| An approval card | The title ("Tole wants to create a file") and the target, then two buttons: "Don't allow" before "Allow once" |
| A switch of an automation | The job's name, switch, on or off |
| A moment | `MomentView::label`: the title, then the first line; steps read as "<step>: <state word>. <note>" |
| A copy button | "Copy the command, <skill or tool>: <the command>"; "Copied, ..." after a press |

By-hand list for the Mac check: Tab through each page and compare with section
2; read each row of the table above with VoiceOver on; check the focus ring is
visible on every control on `raised` and `panel` surfaces; press every control
with Space and Enter; make the window narrow and check no control is cut off or
unreachable; turn Reduce Motion and Increase Contrast on and look at the rail
and the cards.

## 8. Known gaps and what was not verified

1. The `line` token and the rail's current-page fill are under 3:1 (sections 4
   and 5).
2. "New task" on a folder header has no Tab stop (section 6).
3. The focus ring, the font scaling and Increase Contrast were not looked at:
   no window ran here.
4. The connection part of the first-setup and recovery moments is drawn and its
   scenes are under A1 to A6. Not drawn, and so not checked: the key form of
   board S1 (on purpose, the serve has no route for keys and the window cannot
   read whether one is saved) and the four moments inside a task of board S12
   (they wait for a question tool, a files list and a resume wording). The
   moment's marks are decoration, so section 3 has no new icon-only control.
5. A new page adds a section 2 heading with its stops, its icon-only controls to
   section 3 and its states to section 5 in the same change; A8 fails for a page
   with no heading.
