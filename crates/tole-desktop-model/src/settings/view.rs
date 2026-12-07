//! What the pages draw, decided here: cards of rows, and what stands in a
//! value's place while the serve has not said (not read, reading, failed, not
//! offered). A view draws a [`Card`] as it is told; it never decides whether a
//! value is known, hidden or fixed.
//!
//! Where each row comes from, in terms of the serve's real configuration
//! (the full table is in `desktop/README.md`):
//!
//! | Row | Source | Can this window change it |
//! |---|---|---|
//! | Tole service, folders | the window's own connection and folders | no (no route; folders come from where the window was opened) |
//! | Default model, models | `GET /models` | no (a session picks its model; the default is config) |
//! | Care level | every task is made without `plan_mode` | no (a weaker level is never offered) |
//! | Question expiry | the approvals model's fixed wait (`EXPIRY_SECS`) | no (set by the serve) |
//! | Helpers | `GET /profiles` (user config `[profiles.<name>]`) | no (config file) |
//! | Usage | the usage the host handed to the shell | no (read only) |
//! | Version, protocol, access, features | `GET /info` | no (read only) |

use super::facts::{Access, Helper};
use super::group::Group;
use super::read::Read;
use super::redact::Shown;
use super::state::SettingsState;
use crate::approvals::EXPIRY_SECS;
use crate::plain::printable;
use crate::strings::settings as words;
use crate::task::PanelUsage;
use crate::ShellState;

/// What a row's value says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// The row has no value (a choice, or a row that is only words).
    None,
    /// A value, cleaned and cut.
    Text(String),
    /// A value that looks like a credential: only that it is set.
    Hidden,
    /// Not known now: not read yet, reading, or the read failed. Carries the words.
    Unknown(String),
    /// The serve or this version has no such thing. Carries the words.
    Unavailable(String),
}

impl Cell {
    fn of(shown: &Shown) -> Cell {
        match shown {
            Shown::Text(t) => Cell::Text(t.clone()),
            Shown::Secret => Cell::Hidden,
        }
    }

    fn text(t: impl Into<String>) -> Cell {
        Cell::Text(t.into())
    }

    /// The words to draw for this value (`None` for a row with no value).
    pub fn words(&self) -> Option<&str> {
        match self {
            Cell::None => None,
            Cell::Text(t) | Cell::Unknown(t) | Cell::Unavailable(t) => Some(t),
            Cell::Hidden => Some(words::SECRET_SET),
        }
    }

    /// The value is a fact the page has; false for one it lacks.
    pub fn is_known(&self) -> bool {
        matches!(self, Cell::Text(_) | Cell::Hidden)
    }
}

/// The mark of a choice row. A mark is a picture of what is in force; it is
/// never a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    On,
    Off,
}

/// One line of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub cell: Cell,
    pub note: Option<String>,
    pub mark: Mark,
    pub tag: Option<String>,
}

impl Row {
    fn new(label: impl Into<String>, cell: Cell) -> Row {
        Row {
            label: label.into(),
            cell,
            note: None,
            mark: Mark::None,
            tag: None,
        }
    }

    fn noted(mut self, note: &str) -> Row {
        self.note = Some(note.to_owned());
        self
    }

    fn choice(label: &str, note: &str, on: bool, tag: Option<&str>) -> Row {
        Row {
            label: label.to_owned(),
            cell: Cell::None,
            note: Some(note.to_owned()),
            mark: if on { Mark::On } else { Mark::Off },
            tag: tag.map(str::to_owned),
        }
    }
}

/// A titled group of rows with the words around them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Card {
    pub title: Option<String>,
    /// Words under the title, before the rows.
    pub lead: Option<String>,
    pub rows: Vec<Row>,
    pub bullets: Vec<String>,
    /// Words after the rows: what the owner does elsewhere.
    pub note: Option<String>,
}

impl Card {
    fn titled(title: &str) -> Card {
        Card {
            title: Some(title.to_owned()),
            ..Card::default()
        }
    }
}

/// What the page shows beside the window's own state.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub shell: &'a ShellState,
    /// The usage the host handed the shell; `None` is unknown.
    pub usage: Option<PanelUsage>,
}

impl SettingsState {
    /// The cards of `group`. The Helpers group is a list with a detail
    /// ([`SettingsState::helpers_body`], [`SettingsState::helper_detail`]),
    /// so it has no cards here.
    pub fn cards(&self, group: Group, around: Around<'_>) -> Vec<Card> {
        match group {
            Group::General => self.general(around.shell),
            Group::Safety => safety(),
            Group::Helpers => Vec::new(),
            Group::Usage => vec![usage(around.usage)],
            Group::Advanced => self.advanced(),
        }
    }

    /// What stands in a value's place while its route has not answered, `None`
    /// for an answer.
    fn standing<T>(&self, read: &Read<T>) -> Option<Cell> {
        match read {
            Read::Ready(_) => None,
            Read::NotOffered => Some(Cell::Unavailable(words::NOT_OFFERED.to_owned())),
            Read::Unread | Read::Failed if self.is_reading() => {
                Some(Cell::Unknown(words::READING.to_owned()))
            }
            Read::Unread => Some(Cell::Unknown(words::NOT_READ.to_owned())),
            Read::Failed => Some(Cell::Unknown(words::READ_FAILED.to_owned())),
        }
    }

    fn general(&self, shell: &ShellState) -> Vec<Card> {
        let indicator = shell.connection_indicator();
        let mut service = Card::titled(words::AI_SERVICE);
        service.rows.push(Row::new(
            words::ROW_SERVICE,
            Cell::text(printable(
                &format!("{}, {}", indicator.target, indicator.status),
                80,
            )),
        ));
        let (default, count) = match self.models.ready() {
            Some(models) => (
                models
                    .default
                    .as_ref()
                    .map_or_else(|| Cell::Unknown(words::NOT_KNOWN.to_owned()), Cell::of),
                Cell::text(models.count.to_string()),
            ),
            None => {
                let stand = self
                    .standing(&self.models)
                    .unwrap_or(Cell::Unknown(words::NOT_READ.to_owned()));
                (stand.clone(), stand)
            }
        };
        service
            .rows
            .push(Row::new(words::ROW_DEFAULT_MODEL, default));
        service.rows.push(Row::new(words::ROW_MODEL_COUNT, count));
        service.note = Some(words::AI_SERVICE_NOTE.to_owned());

        let mut folders = Card::titled(words::FOLDERS);
        folders.rows = shell
            .folders
            .iter()
            .map(|f| Row::new(printable(&f.name, 40), Cell::text(printable(&f.path, 80))))
            .collect();
        if folders.rows.is_empty() {
            folders.lead = Some(words::FOLDERS_EMPTY.to_owned());
        }
        folders.note = Some(words::FOLDERS_NOTE.to_owned());

        let mut display = Card::titled(words::REMINDERS);
        let unavailable = || Cell::Unavailable(words::NOT_AVAILABLE.to_owned());
        display
            .rows
            .push(Row::new(words::ROW_NOTIFY_NEEDS, unavailable()));
        display
            .rows
            .push(Row::new(words::ROW_NOTIFY_DONE, unavailable()));
        display.rows.push(
            Row::new(words::ROW_TEXT_SIZE, Cell::text(words::TEXT_SIZE_NORMAL))
                .noted(words::FIXED_NOTE),
        );
        display.rows.push(
            Row::new(words::ROW_LANGUAGE, Cell::text(words::LANGUAGE_ENGLISH))
                .noted(words::FIXED_NOTE),
        );
        display.note = Some(words::NOTIFY_NOTE.to_owned());
        vec![service, folders, display]
    }

    fn advanced(&self) -> Vec<Card> {
        let mut service = Card::titled(words::SERVICE_TITLE);
        match (self.serve.ready(), self.standing(&self.serve)) {
            (Some(s), _) => {
                service
                    .rows
                    .push(Row::new(words::ROW_VERSION, Cell::text(s.version.clone())));
                service.rows.push(Row::new(
                    words::ROW_PROTOCOL,
                    Cell::text(s.protocol.to_string()),
                ));
                let access = match s.access {
                    Access::Full => words::ACCESS_FULL,
                    Access::ReadOnly => words::ACCESS_READ_ONLY,
                };
                service
                    .rows
                    .push(Row::new(words::ROW_ACCESS, Cell::text(access)));
                let mut features = s.features.join(", ");
                if s.features_cut > 0 {
                    features.push_str(&format!(", {}", words::more(s.features_cut)));
                }
                service
                    .rows
                    .push(Row::new(words::ROW_FEATURES, Cell::text(features)));
            }
            (None, Some(stand)) => {
                for label in [
                    words::ROW_VERSION,
                    words::ROW_PROTOCOL,
                    words::ROW_ACCESS,
                    words::ROW_FEATURES,
                ] {
                    service.rows.push(Row::new(label, stand.clone()));
                }
            }
            (None, None) => {}
        }
        let mut closing = Card::titled(words::CLOSING_TITLE);
        closing.rows.push(
            Row::new(words::ROW_CLOSING, Cell::text(words::CLOSING_VALUE))
                .noted(words::CLOSING_NOTE),
        );
        let mut file = Card::titled(words::FILE_TITLE);
        file.lead = Some(words::FILE_LEAD.to_owned());
        vec![service, closing, file]
    }
}

/// The care levels as they are: one in force, the others not offered. Nothing
/// that would weaken safety is a control here.
fn safety() -> Vec<Card> {
    let mut care = Card::titled(words::CARE_TITLE);
    care.lead = Some(words::CARE_LEAD.to_owned());
    care.rows = vec![
        Row::choice(
            words::CARE_ASK,
            words::CARE_ASK_NOTE,
            true,
            Some(words::TAG_RECOMMENDED),
        ),
        Row::choice(
            words::CARE_LOOK,
            words::CARE_LOOK_NOTE,
            false,
            Some(words::TAG_NOT_OFFERED_YET),
        ),
        Row::choice(
            words::CARE_FREE,
            words::CARE_FREE_NOTE,
            false,
            Some(words::TAG_NOT_OFFERED),
        ),
    ];
    let mut asks = Card::titled(words::ALWAYS_ASKS);
    asks.bullets = words::ALWAYS_ASKS_ITEMS.map(str::to_owned).to_vec();
    asks.note = Some(words::ALWAYS_ASKS_NOTE.to_owned());
    let mut expiry = Card::titled(words::EXPIRY_TITLE);
    expiry.rows.push(
        Row::new(
            words::ROW_EXPIRY,
            Cell::text(words::duration_words(EXPIRY_SECS)),
        )
        .noted(words::EXPIRY_NOTE),
    );
    vec![care, asks, expiry]
}

fn usage(usage: Option<PanelUsage>) -> Card {
    let unknown = || Cell::Unknown(words::NOT_KNOWN.to_owned());
    let count = |n: Option<u64>| n.map_or_else(unknown, |n| Cell::text(n.to_string()));
    let u = usage.unwrap_or_default();
    let mut card = Card::titled(words::USAGE_TITLE);
    card.rows = vec![
        Row::new(
            words::ROW_CONTEXT,
            u.context_permille
                .map_or_else(unknown, |p| Cell::text(format!("{}%", p.min(1000) / 10))),
        ),
        Row::new(words::ROW_TOKENS_SENT, count(u.prompt_tokens)),
        Row::new(words::ROW_TOKENS_RECEIVED, count(u.completion_tokens)),
    ];
    card.note = Some(words::USAGE_NOTE.to_owned());
    card
}

/// What the helper list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpersBody {
    /// The list is not there: not read, reading, failed, or not offered. The
    /// words, with the cell that carries their colour.
    Standing(Cell),
    /// Read, and no helper is defined.
    Empty,
    /// Rows to draw.
    Rows,
}

/// One entry of the helper list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperEntry {
    pub name: String,
    pub initial: String,
    /// The persona's first line, or why there is none.
    pub line: String,
    pub broken: bool,
    pub picked: bool,
}

impl SettingsState {
    /// What stands in the helper list's place, or that it has rows.
    pub fn helpers_body(&self) -> HelpersBody {
        if let Some(cell) = self.standing(&self.helpers) {
            return HelpersBody::Standing(cell);
        }
        if self.helper_list().is_empty() {
            HelpersBody::Empty
        } else {
            HelpersBody::Rows
        }
    }

    /// The entries of the list, the picked one marked.
    pub fn helper_entries(&self) -> Vec<HelperEntry> {
        let picked = self.picked_helper();
        self.helper_list()
            .iter()
            .enumerate()
            .map(|(i, h)| HelperEntry {
                name: h.display_name().to_owned(),
                initial: h.initial.clone(),
                line: if h.error.is_some() {
                    words::HELPER_BROKEN.to_owned()
                } else {
                    persona_line(h)
                },
                broken: h.error.is_some(),
                picked: picked == Some(i),
            })
            .collect()
    }

    /// The cards of the picked helper, with its name and mark.
    pub fn helper_detail(&self) -> Option<HelperDetail> {
        let helper = self.helper_list().get(self.picked_helper()?)?;
        Some(HelperDetail {
            name: helper.display_name().to_owned(),
            initial: helper.initial.clone(),
            cards: helper_cards(helper),
        })
    }
}

/// The picked helper as the right-hand side draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperDetail {
    pub name: String,
    pub initial: String,
    pub cards: Vec<Card>,
}

fn persona_line(h: &Helper) -> String {
    match &h.persona {
        Some(Shown::Text(t)) => t.clone(),
        Some(Shown::Secret) => words::SECRET_SET.to_owned(),
        None => words::HELPER_NO_PERSONA.to_owned(),
    }
}

fn helper_cards(h: &Helper) -> Vec<Card> {
    if let Some(error) = &h.error {
        let mut card = Card::titled(words::HELPER_BROKEN);
        if !error.is_empty() {
            card.lead = Some(error.clone());
        }
        return vec![card];
    }
    let mut thinks = Card::titled(words::THINKS);
    thinks.lead = Some(persona_line(h));
    thinks.note = Some(words::PERSONA_NOTE.to_owned());

    let mut models = Card::default();
    models.rows.push(Row::new(
        words::ROW_MODEL,
        h.model
            .as_ref()
            .map_or_else(|| Cell::text(words::MODEL_SAME), Cell::of),
    ));
    models.rows.push(Row::new(
        words::ROW_SECOND_OPINION,
        h.second_opinion
            .as_ref()
            .map_or_else(|| Cell::text(words::SECOND_OPINION_NONE), Cell::of),
    ));
    models
        .rows
        .extend(h.tiers.iter().map(|(tier, m)| Row::new(tier, Cell::of(m))));

    let mut out = vec![thinks, models];
    if let Some(room) = &h.memory_room {
        let mut memory = Card::titled(words::MEMORY);
        memory
            .rows
            .push(Row::new(words::ROW_MEMORY_ROOM, Cell::of(room)));
        memory.note = Some(words::MEMORY_NOTE.to_owned());
        out.push(memory);
    }
    let mut may = Card::titled(words::MAY_USE);
    if h.allowed.is_empty() {
        may.lead = Some(words::MAY_USE_NONE.to_owned());
    } else {
        may.lead = Some(words::MAY_USE_LEAD.to_owned());
        may.bullets = h
            .allowed
            .iter()
            .map(|a| a.text().unwrap_or(words::SECRET_SET).to_owned())
            .collect();
        if h.allowed_cut > 0 {
            may.bullets.push(words::more(h.allowed_cut));
        }
    }
    may.note = Some(words::MAY_USE_NOTE.to_owned());
    out.push(may);
    out
}
