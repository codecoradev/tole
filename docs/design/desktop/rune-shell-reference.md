# Desktop shell reference: rail, sidebar and top bar (Rune)

Status: design reference, no code. Toolkit-neutral on purpose: the desktop is
native Rune (owner decision, 2026-12-02; React/GPUIX is dropped), and this
page says what the shell is, not which widget draws it.

Scope: the far-left icon rail, the left sidebar, the top tab bar and the
bottom area. The page bodies (task, approvals, automations, skills and tools,
discussions, settings) are the boards S3 to S16 in [README.md](README.md) and
are not redefined here.

## 1. Sources and how to read this page

Every statement below carries one of three tags.

- **[site]** observed on the public openbot.run, on 2026-12-02, in the
  interactive application preview the home page embeds (`/app-preview`, an
  iframe, no sign-in; sample data). Measurements are CSS pixels of a
  1366 x 662 window, read from the page.
- **[shot]** read from the owner's screenshot (an application window with the
  same layout, 898 x 557 px). Where the screenshot and the preview agree the
  statement is tagged **[site, shot]**.
- **[tole]** a proposal for tole, or a fact about tole's own model and boards.
  Nothing tagged [tole] is a claim about openbot.

What could not be seen: the marketing pages were read only for the preview; the
real application behind the sign-in was not opened, nothing was signed in, no
form was sent. In the preview the "Unread" tab did not take a click (a span
over it took the pointer), so the filtered list, the unread badge on a row, a
selected row, the "+" menu, the filter menu, the "Edit tabs" panel, the search
overlay and the account/credit popovers were **not** observed on the site. The
unread badge, the unread section and the selected-row look come from the
screenshot only. Texts, avatars, colours of openbot are not copied; names such
as "Atlas" are not used here.

## 2. Overall frame

Five regions, left to right and top to bottom. [site, shot]

```
+----+---------------------+------------------------------------------+
|rail| sidebar             | tab bar: nav, tabs, "+", model, panel btn |
|    | search  filter  (+) +------------------------------------------+
|    | All | Unread  tune  |                                          |
|    | group header   dir  |   page body (conversation, in openbot)    |
|    |  row row row        |                                          |
|    | group header   dir  |                                          |
|    |  row                |                                          |
|rings|                    |  composer                                |
|help |                    |                                          |
|me   |                    |                                          |
+----+---------------------+------------------------------------------+
```
(rail bottom group: status rings, counters, store, help, settings, avatar)

Facts. [site] The rail is 52 px wide (36 px buttons at an 8 px margin, 6 px
between buttons). The sidebar is 280 px wide, starts at x = 52, and has a
16 px resize handle on its right edge. The sidebar and the page body are
rounded panels on a darker frame; the sidebar background is transparent over
the panel colour. The window title bar holds back and forward arrows and a
"collapse sidebar" button at the top of the sidebar column, then the tab strip
over the body, then the model selector and a side-panel toggle at top right.
[shot] The same, with the traffic-light window controls at top left.

[tole] The window controls follow the platform (traffic lights on macOS, the
native caption buttons elsewhere); the shell never draws its own. The rail is
fixed at 52 px, the sidebar resizable between a minimum of 220 and a maximum of
360 px, default 280 (proposal; the site's limits were not measured).

## 3. The rail

### 3.1 Observed items and order [site, shot]

Top group (page switchers, one selected at a time), 36 px square buttons with
12 px corner radius, an icon only, a tooltip with the name on hover:

1. Agents (selected in both: filled background, a step lighter than the panel)
2. Workflows
3. Threads
4. Usage
5. Library
6. CRM
7. More (an ellipsis; opens the rest)

A flexible gap follows, then the bottom group:

8. A stack of small round ring indicators, one per connected account or
   provider, each a ring around a logo, and a "+N more accounts" overflow
   button [site: label "4 more accounts. Open usage"; shot: "+2"]. The rings
   look like partial gauges [shot]; the overflow button's label says it opens
   usage [site]; what a ring itself does was not observed.
9. A credits counter: an icon with a pill below it carrying the number
   [site, shot]; its label says "Credits", where it leads was not observed.
10. Marketplace (a store icon).
11. Help.
12. Settings.
13. The workspace or server menu: a round avatar button at the very bottom
    [site: "Open server menu for ... team"].

Active state [site]: the selected page button has a filled rounded square;
hover on any button fills it with a slightly lighter tone (about two steps
above the panel colour) and shows a tooltip with the accessible name; every
rail button has an accessible name equal to its tooltip.

### 3.2 Proposal for tole [tole]

The rail replaces the six text rows at the top of today's sidebar (board S2:
New task, Search, Approvals, Automations, Discussions, Skills and tools), which
are the `Section` enum of `tole-desktop-model`. Icon-only rows are a loss for a
non-technical owner (the Simple edition promises plain words), so the rail
keeps a text label on hover **and** the tooltip, and the section name always
heads the page. Order follows `Section::ALL` so keyboard order and model agree:

| Rail position | Section (`Section`) | Page (board) | Badge source |
|---|---|---|---|
| 1 | Tasks (`NewTask`, the home and the folder tree) | S2, S3, S4 | none |
| 2 | Search (`Search`) | not drawn yet | none |
| 3 | Approvals (`Approvals`) | S5 | `ShellState::badge_text(Section::Approvals)` |
| 4 | Automations (`Automations`) | S6 | `badge_text(Section::Automations)` |
| 5 | Discussions (`Discussions`) | S14, S15 | `badge_text(Section::Discussions)` |
| 6 | Skills and tools (`SkillsAndTools`) | S7, S8 | `badge_text(Section::SkillsAndTools)` |

Notes.

- No "More" ellipsis: six sections fit. A seventh would be a decision for the
  owner, not an automatic overflow.
- Badges sit on the icon's top-right corner as a small pill (as the site does
  for its counters). They keep the model's rules: only a count above zero is
  drawn; a list that is not known draws the unknown mark (`BADGE_UNKNOWN`),
  never a zero (`ShellState::badge`, `badge_unknown`, `badge_text`). A row that
  `Section::asks_owner` (Approvals, Discussions) uses the attention tone
  (`Tone::Attention`); the others the neutral tone.
- Bottom group: help and settings keep their place (settings is S9, S10, S16;
  help is the existing "?" of the S2 footer). The site's account rings, credit
  counter and marketplace have no tole equivalent today; the proposal is to
  show **one** connection ring only: where tole is connected and how far, from
  `ShellState::connection_indicator()` (`Indicator { target, status, tone }`,
  fed by `Connection::resolve(&Connections, &ServeState)`). Its colour is
  `ConnectionStatus::tone()`: neutral for a preview, attention while
  connecting, good when connected, bad when unreachable. A remote server never
  shows good (`Target::clamp`). No credit counter or store until tole heads
  that way (it does not, decided 2026-12-03, section 9); the usage gauge
  joins the ring when a model feeds it — never draw a number no model feeds.
- The avatar at the bottom is the connection menu: `Connections` (this
  computer, saved remotes) and `ServeState` actions (`OwnerAction`).

## 4. The sidebar

Content depends on the selected rail page. The reference page is the openbot
"Agents" page; tole's counterpart is the Tasks page (section 4.6 maps the other
sections).

### 4.1 Header block [site, shot]

- A search field (magnifier icon, placeholder "Search"), full width minus the
  buttons, ~32 px high. A funnel button (28 px) at its right end is labelled "Filter chats" [site]; its menu was not observed.
  A round, high-contrast "+" button (32 px) at the far right is labelled
  "New agent, channel or folder" [site]; the menu was not observed.
- Below: a tab strip with **All** and **Unread**, the selected one underlined,
  the Unread tab carrying the number of unread items [shot: "3"]. At the far
  right a small tune (sliders) button, labelled "Edit tabs" [site]; its panel was not
  observed (inferred: it edits which tabs exist).
- The top of the sidebar column also holds, in the title bar: back, forward
  and "collapse sidebar" [site]. Collapsing hides the sidebar entirely and
  leaves the rail; the tab strip then shifts left and the tab shows an avatar
  [site, observed by pressing it].

### 4.2 Unread section [shot]

When the Unread tab has items, a small caption "Unread" with the count sits
above a flat list of those rows, ahead of the groups. Whether a row is
also listed under its group is not shown (the shot has none repeated). The caption is dim, ~11 px, no folder icon. The site preview
showed no unread rows (nothing observed there).

### 4.3 Groups [site, shot]

- A group header is a full-width, 32 px high button: the name (semibold,
  small) at left, a folder icon at right [shot, site]. It is exposed as a
  button, which implies collapse and expand [site]. A click on one header in
  the preview did not visibly remove its row within 0.5 s, so the collapse
  behaviour itself is **not confirmed**; the task asks for collapsible groups,
  so tole specifies it (section 4.6) as a proposal.
- Groups follow one fixed order; the order of rows inside a group was not
  established (the preview's times are not sorted).
- A first group may mix a channel (shown as a cluster of three small avatars)
  with single agents [site, shot].

### 4.4 Row anatomy [site, shot]

Row: 272 px wide, 62 px high, 8 px padding and 8 px gap, 8 px corner radius.
Three zones, left to right:

1. **Avatar**, 40 x 40: a rounded, distinct illustrated shape for an agent; a
   cluster of up to three small avatars for a channel. [shot] An unread badge
   overlays the avatar's bottom-right corner: a small dark pill with a purple
   ring and the number "1".
2. **Text block** (two lines).
   - Line 1: the name (semibold) followed by a **role chip**: a small rounded
     rectangle with a muted background and dim text (role such as "Team lead").
     The time sits at the right end of line 1, dim, tabular numbers ("8:07 AM"
     style, local clock; older items read as a day or a date).
   - Line 2: a one-line preview of the last message, dim, truncated with an
     ellipsis. No difference between unread and read preview text could be
     verified in the screenshot.
3. No trailing control; per-row actions live in a context menu [not observed].

States.

| State | Look | Source |
|---|---|---|
| Idle | transparent background | site |
| Hover | background a step lighter than the panel (about rgb 36 on a 20-ish panel) | site |
| Selected | filled, a little lighter than hover; the whole row, with the avatar the same as idle | shot (selected row "Team lead"); not observed on the site by click |
| Unread | numeric badge on the avatar; listed in the Unread section and counted in the tab | shot |
| Focused (keyboard) | not observed | none |

Row accessible name on the site is "name, role. preview", a single sentence;
the preview and the time are inside the button, so a screen reader reads one
line per row. [site]

### 4.5 Empty, loading and error states

Not observed on the site (the preview is always populated). The following is a
proposal [tole], using the model's existing distinctions so a state that is not
known is never worded as an empty one:

- **Loading**: skeleton rows (avatar block plus two bars), no counts, no
  "nothing here". Model: the page's `Load::Loading` (`plain::Load`).
- **Failed**: the last rows stay with a quiet line "Could not refresh" and a
  retry link; the headers keep their last counts but are marked stale.
  Model: `Load::Failed(String)` with the words from the string table.
- **Empty, All tab**: one line and the "New task" action. Only for a list that
  was read completely (`Load::Ready` and nothing left out), as
  `AutomationsStanding::known()` (load is ready, nothing left out) and the
  approvals `Standing::known()` (a real count) already require.
- **Empty, Unread tab**: "Nothing unread".
- **Preview, not connected**: the folders show as sample data with the
  existing caption (`ShellState::sample_data()`); rows that need a serve are
  disabled and the status ring is neutral.

### 4.6 Mapping onto tole

Tasks page (the home, board S2). The sidebar keeps the grouping S2 already
draws: a group is a working **folder**; a row is a **task**; the quick chats
form a final group. This is the openbot group-and-rows structure with tole's
nouns.

| openbot element | tole element | Model type that feeds it |
|---|---|---|
| Group header with folder icon | Folder header (name, task count, expand state) | `Folder { id: FolderId, name, path, sample }` in `ShellState::folders`; selection `ShellState::selected_folder`; `selected()` |
| "+" menu: new folder | "Add folder" | `Action::AddFolder { name, path }`, `Action::RemoveFolder(FolderId)` |
| "+" menu: new agent | "New task" | `Action::NewTask`; enabled only when `Home::can_start` |
| Row | Task row | none yet for the list (see the gap below); the open task: `task::TaskState`; its name on a tab: `task::title`, `MAX_TITLE_CHARS` |
| Role chip | Status chip (Working, Needs you, Done), Paused only for a standing automation (`Switch`) | `task::Phase` through `task::status_row` -> `StatusRow.phase`; tone via `task::phase_tone` and `tokens::Tone` |
| Time | Last activity, relative ("2m", "1d") | to come with the session index (`GET /sessions/index`, in docs/desktop-design.md) |
| Preview line | Last line of the task | `task::Transcript` / `task::Item` |
| Unread badge on the avatar | "Needs you" count on the row | `Phase::WaitingApproval` plus the approvals queue (`ApprovalsState`) |
| Unread tab count | "Needs you" tab count | `ShellState::badge(Section::Approvals)` plus `discussions_need_you` |
| Search + filter | Search and filter by folder, status | `SidebarFilter` (`SetSearch`, `SetFolder`, `SetStatus`) and `SidebarView::build` (#1375); the Search page itself is not built |
| All / Unread tabs | All / Needs you | `SidebarTab`, counts in `SidebarView` (#1375); unknown list draws `BADGE_UNKNOWN` |
| Collapse sidebar | Hide the sidebar | `Action::ToggleSidebar`; `sidebar_visible()`, `sidebar_toggle_label()` |
| Tab strip (open conversations) | Open tasks, at most three, in the order opened | `task::Tabs` (`shown`, `show`, `leave`, `watch`, `sync`) |

Gap, closed by #1374: `tole-desktop-model` now has `TaskRow`, `TaskGroup` and
`ShellState::task_groups` (module `sidebar`). `GET /sessions/index` carries the
name, folder, `lastActivity`, `live`/`busy` and counts, but no preview line and
no waiting-for-OK flag, so the preview is an `Option` the driver fills from a
transcript line and "Needs you" comes from the approvals queue. Before it, the gap
read: `tole-desktop-model` had no type for "a task row of the
sidebar" (its name, folder, last activity, preview, phase). Folders carry only
a name and path. The row view type is a new model type to add before the
sidebar list can be built; it should be fed from the session index
(docs/desktop-design.md, the `/sessions/index` route) and stay free of any
toolkit, like the rest of the crate.

Other sections. Approvals, Automations, Skills and tools, Discussions and
Settings are **pages**, not lists in the sidebar: the rail opens each in the
body, as boards S5, S6, S7, S8, S14, S15, S9 to S16 draw them. Their sidebar
area (below the header) shows a short list of that page's items when it helps
(for example the waiting approvals, grouped by task folder), fed by
`ApprovalsState` and its `ApprovalCard`, `AutomationsState` and
`AutomationRow`, `SkillsPageState` and `SkillsView` (tabs `skills::Tab`,
`ToolRow`, `ReviewItem`). Whether those pages also fill the sidebar or leave it
on the task list is decided (#1377, 2026-12-03; `docs/desktop-design.md`
section 0.3): a section takes the list when selected, **as a setting** — the
owner chooses swap-or-keep, and the default keeps the list on the task list,
so the folder tree is always one click away, as the tab-and-rail frame of
the site does for its own pages.

## 5. Top bar

[site, shot] A strip over the body: back and forward arrows at left; a tab for
the open conversation (avatar, name, role; a close control was not observed); a
"+" after the last tab; at right a model selector (a provider glyph, the
model name, a dim "High" effort word, a chevron), a pin button, and a toggle
for a right-hand panel. The tab bar and window controls share one row.

[tole] Tabs are the open tasks, at most three (`task::Tabs`, set by the
backend), each with the task name (`task::title`, cut at
`MAX_TITLE_CHARS`) and the phase dot. A model selector at top right is **not**
proposed: tole's board S2 puts the helper and the "Care: ask me first" level
in the composer, and settings own the provider (S9, S10, S16). The breadcrumb
that S2 draws ("Tole / <folder or section>") stays as the header of a page that is not a
task (`ShellState::breadcrumb()`). The connection indicator moves from the
sidebar footer to the rail's bottom ring (section 3.2), so the top right is
free for the sidebar toggle only.

## 6. Bottom area

[site, shot] In the sidebar column there is none; the status area is the
bottom of the rail (section 3.1 items 8 to 13): usage rings, a credits pill,
store, help, settings, avatar.

[tole] S2's sidebar footer ("OpenAI . connected", help, settings) moves to
the bottom of the rail. The text "connected" stays as the ring's tooltip and
accessible name so colour is never the only signal
(`Indicator.status`, from `strings::status_label`). A settings gear opens S9.

## 7. Keyboard and focus order

The site's order was not tested by key. [tole] Proposal, built on the existing
`FocusTarget` order (`ShellState::tab_order`), which today reads: sidebar
toggle, the sections in `Section::ALL` order, the folders in list order, then
the page's own controls.

1. Tab order: the sidebar toggle; the rail sections in `Section::ALL` order;
   the rail's bottom group (connection ring, help, settings); the sidebar
   search field, filter, "+", the All and Needs-you tabs; each folder header
   then its task rows in order; then the page body. A collapsed folder's rows
   and a hidden sidebar (`sidebar_visible() == false`) are not stops, matching
   what `tab_order` does for a hidden sidebar. This extends `FocusTarget`
   with new variants for the rail's bottom group and the sidebar controls and
   task rows; the model change comes with the sidebar list.
2. Arrow keys: up and down move between rows inside the list (roving focus; one
   Tab stop for the list), left and right collapse and expand a folder header,
   Enter opens the row, Space toggles a header.
3. Shortcuts: new task (the S2 board already shows the chord next to "New
   task"), search, toggle the sidebar, previous and next section
   (`Section::prev`, `Section::next`, which wrap). Exact chords belong to the
   shortcut table of the desktop, not to this page.
4. Every control has an accessible name that says what a press does, as
   `sidebar_toggle_label` already does; a row's name is one sentence: name,
   status, preview, time, in that order, as the site's rows read.

## 8. Spacing and tokens (as observed)

[site] 8 px page margin of the rail; 36 px buttons, 12 px radius; 6 px between
buttons; sidebar 280 px, rows 62 px high, group headers 32 px, 8 px padding and
gap, 8 px row radius, 16 px resize handle; the search field and the "+" button
are 32 px high. The type is a single sans family, 16 px base, names semibold,
previews and times dim, role chip text smaller than the name.

[tole] Do not copy these numbers into code. They are a sanity check for the
proportions; the real sizes and colours come from `tole-desktop-model::tokens`
(`Palette`, `Rgb`, `Tone`) and its string table, as the existing guardrails
require (the literals check of `scripts/desktop-check.sh` warns on a number or
word written into the view layer).

## 9. Decisions this page leaves open — decided 2026-12-03 (#1377)

The owner answered the open rows of this section on 2026-12-03; the record
is `docs/desktop-design.md` section 0.3. What each row becomes:

1. Rail labels — icon rail with a label on hover and the tooltip, and the
   section name heading the page, as the row proposed.
2. Sections and the sidebar list — a section takes the list when selected,
   **as a setting**: the owner chooses swap-or-keep, default keep on the
   task list. The setting lives with the view preferences.
3. The task row type and its session index — built since: #1374 and the
   session index feed; this row asked for a model, and it exists.
4. The model selector at the top right — not in the first version; it stays
   with D9 of `docs/desktop-design.md`.
5. A seventh rail item — as fits, when a real section exists; no automatic
   overflow menu.
6. Resizing and remembering the sidebar — built since: #1376.

One new item the answers add: the bottom group of the rail carries the
connection ring **and a usage gauge** (what the serve reports), no credit
counter and no store. Nothing in this section proposes code anymore; the
rows are decisions, and the views read them from the record.

## 10. External reference: the OpenBot demo (mapped 2026-12-02)

On 2026-12-02 the interactive demo at openbot.run was also read through its
accessibility tree, which exposed controls and texts that the visual pass of
sections 2 to 8 could only infer; where the two reads differ, this appendix is
the fuller record. The observations below are recorded findings of that
mapping, reported as given; the paragraphs marked [tole] are proposals, as
everywhere on this page.

Structure. [site] The demo separates two left-hand regions that this page had
treated as one column. The icon rail carries only the page destinations
(Agents, Workflows, Threads, Usage, Library, CRM, More) and, at its bottom,
per-provider usage badges, a credits counter, Marketplace, Help and Settings,
and the server menu. The context sidebar beside it belongs to the active page:
it lists that page's chats and holds the back, forward and collapse controls,
the search field with a filter and a "new" button, the tab strip
"All | Unread (3)" with counts and an "Edit tabs" button, and the chat list
grouped under collapsible group headers that each carry a count and a group
action button. A row reads: avatar, name, role chip, preview, time, unread
badge, and a per-row "1 new reply" line.

Conversation area. [site] The body header names the agent with its role chip, a
model and effort picker ("Claude Opus 5.5 · High") and pinned messages. An "In
this chat" list jumps to each of the user's own prompts, beside a
Scroll-to-latest control. Messages are articles with reactions and replies.
The transcript folds work into cards: a task card with a checklist and a
progress count ("5/5 — 5 of 5 tasks done"), a subagents pill ("Ran 2 subagents
· 2 done · 2s"), and a folded group of messages across agents ("4 messages
with 3 agents"). Structured agent questions render as a form with options and
Skip and Done actions; file chips offer Preview, Download and Open with a
size; code blocks offer Preview and Code tabs.

Composer. [site] The composer is a growing textbox with a context-fullness
indicator ("Context 48% full"), voice buttons and a side-panel toggle.

Right side panel. [site] The panel opens panes named Files, Threads and Agent
settings; it supports adding panes (several at once) and maximising one. The
Files pane shows a summary line ("0 files · chat 0 B"), a workspace tree,
per-pane search, a sort control (Newest) and a file-type filter, and it states
an explicit empty state.

What tole adopts. [tole]

- The rail and page split proposes an answer for row 2 of section 9
  (whether a page replaces the list): the rail carries the page destinations
  and the sidebar lists only the active section's items, so a page never
  replaces the list; row 1 (icon rail versus text rows) the owner answered
  as the row proposed (labels on hover, the section name heading the page).
- The "All | Unread" tabs with counts validate the shipped "All | Needs you"
  tabs (#1375) and suggest a per-row "N new replies" line.
- Group headers that carry a count and an action button serve #1030's missing
  "sessions grouped by folder".
- The row anatomy adds a folder or role chip and a relative time, both fields
  that `TaskRow` already carries (#1374).
- The model and effort picker in the task header proposes an answer for the
  model-selector row of section 9 (row 4) — in the task header rather than at
  the top right that section 5 declines; the serve routes exist (`GET /models`,
  `POST /sessions/{id}/model`, `POST /sessions/{id}/effort`).
- The "In this chat" jump list of the user's own prompts is derivable from the
  session index for #1031.
- The side panel is the reference for the panel slice #1031 still misses:
  fixed tabs (Files, Changes, History, Usage), per-tab load states and empty
  states, and per-tab search and sort. The free multi-pane layout is not
  adopted for v1.
- The subagents pill maps onto tole's fork and tree data
  (`POST /sessions/{id}/fork`, `GET /sessions/{id}/tree`) for the task view.

What tole does not adopt. [tole] The multi-persona chat metaphor stays out:
channels, reactions and agents as chat partners belong to a shared inbox,
while tole's sidebar is a single owner's task list. The free multi-pane panel
layout stays out for v1, as does voice; the per-provider usage badges stay off
the rail until a model feeds them (section 3.2).

On 2026-12-02 the owner re-affirmed that GPUI work is stopped (frozen, fixes
only) and that all UI work continues model-first toward Rune; this reference
feeds #1377 and the #1031 panel slice.
