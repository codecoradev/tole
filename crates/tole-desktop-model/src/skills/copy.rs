//! "Copy the command": the one thing the read-only Skills and Connected tools
//! pages can offer toward an approval. The page never approves a skill or
//! trusts a tool (that is an owner decision and a terminal command); it can
//! only put the command that starts the owner's review on the clipboard.
//!
//! The command names a skill, a draft or a tool, and those names come from
//! outside (a model can write a draft's name; a tool's name is a config key),
//! so a word is put into a command only when it is one plain word of
//! [`is_command_word`], and that is decided on the RAW value as the serve gave
//! it ([`plain_word`], kept on the row), never on the cleaned text: cleaning
//! drops hidden characters and trims, so `good<U+200B>` would clean to the
//! word `good`, which is another skill. A name that is not (cut, with a space, a quote, a
//! `;` or `$(`...) gets no offer at all: nothing is quoted or escaped, because
//! nothing unsafe is ever let in. The commands are the ones that read first:
//! `tole skills approve` and `tole plugin approve` show every file and tool
//! before they ask, `tole skills drafts show` and `tole plugin diff` only read.

use super::screen::Body;
use super::skill::ReviewReason;
use super::state::{SkillsPageState, Tab};
use super::tool::ToolTrust;
use super::SkillsPane;
use crate::strings::skills as words;

/// Longest word a command may carry (a name the model cut is longer).
const MAX_WORD: usize = 64;

/// One plain word: `[A-Za-z0-9._-]`, 1 to 64 characters, not starting with a
/// dot or a dash (so it can never read as an option or a path).
pub fn is_command_word(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && word.len() <= MAX_WORD
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// `raw` itself when it is one plain word. Called on the value as it came from
/// the serve, BEFORE any cleaning: the cleaned text drops hidden characters and
/// trims, so `good<U+200B>`, ` good` and `good\n` would clean to `good`, a
/// different skill than the one named. The result is kept on the row
/// (`name_word`, `id_word`) and is the only text that reaches a command.
pub(crate) fn plain_word(raw: &str) -> Option<String> {
    is_command_word(raw).then(|| raw.to_owned())
}

/// Where on the page the card of an offer is (the place in its own list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CopyPlace {
    /// A card of "Waiting for your review".
    Review(usize),
    /// An approved skill whose approval has no history record.
    Approved(usize),
    /// A card of the Connected tools list.
    Tool(usize),
}

/// A command the owner can copy, and the card it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOffer {
    pub place: CopyPlace,
    /// The name of the skill or tool, for the button's accessible name.
    pub subject: String,
    /// The whole command line, made of fixed words and one plain word.
    pub command: String,
}

fn offer(place: CopyPlace, subject: &str, verb: &str, word: Option<&str>) -> Option<CopyOffer> {
    word.map(|word| CopyOffer {
        place,
        subject: subject.to_owned(),
        command: format!("{verb} {word}"),
    })
}

impl SkillsPageState {
    /// The offers of `tab`, in the order the page draws their cards. This does
    /// not look at whether the rows are shown: [`SkillsPane::copy_offers`] does.
    pub fn copy_offers(&self, tab: Tab) -> Vec<CopyOffer> {
        match tab {
            Tab::Skills => {
                let review = self.skills.review.iter().enumerate().filter_map(|(at, i)| {
                    // A draft is read by its id; a skill on disk or one that
                    // changed is approved by its name. A draft whose id is not
                    // one plain word has no offer (its name is not a skill's).
                    match (&i.draft_id, i.reason) {
                        (Some(_), _) => offer(
                            CopyPlace::Review(at),
                            &i.name,
                            words::SHOW_DRAFT_COMMAND,
                            i.id_word.as_deref(),
                        ),
                        (None, ReviewReason::SuggestedByTole) => None,
                        (None, _) => offer(
                            CopyPlace::Review(at),
                            &i.name,
                            words::APPROVE_SKILL_COMMAND,
                            i.name_word.as_deref(),
                        ),
                    }
                });
                let unrecorded = self
                    .skills
                    .approved
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.unrecorded)
                    .filter_map(|(at, s)| {
                        offer(
                            CopyPlace::Approved(at),
                            &s.name,
                            words::APPROVE_SKILL_COMMAND,
                            s.name_word.as_deref(),
                        )
                    });
                review.chain(unrecorded).collect()
            }
            Tab::ConnectedTools => self
                .tools
                .iter()
                .enumerate()
                .filter_map(|(at, t)| match t.trust {
                    ToolTrust::Changed => offer(
                        CopyPlace::Tool(at),
                        &t.name,
                        words::DIFF_TOOL_COMMAND,
                        t.name_word.as_deref(),
                    ),
                    ToolTrust::NotTrusted => offer(
                        CopyPlace::Tool(at),
                        &t.name,
                        words::APPROVE_TOOL_COMMAND,
                        t.name_word.as_deref(),
                    ),
                    ToolTrust::Trusted | ToolTrust::Removed => None,
                })
                .collect(),
        }
    }
}

impl SkillsPane {
    /// The offers of the tab on show: none unless its rows are drawn (a tab
    /// that was not read, is being read or failed shows no cards to copy from).
    pub fn copy_offers(&self) -> Vec<CopyOffer> {
        let tab = self.page.tab;
        match self.page.body(tab, self.call_out(tab)) {
            Body::Rows => self.page.copy_offers(tab),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{RawDraft, RawSkill, RawTool};

    fn skill(name: &str, state: &str, status: &str) -> RawSkill {
        RawSkill {
            name: name.into(),
            state: state.into(),
            status: status.into(),
            source_text: String::new(),
            approved_at: None,
            hash: None,
        }
    }

    fn draft(id: &str, name: &str) -> RawDraft {
        RawDraft {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            created_at: String::new(),
            hash: String::new(),
            tainted: false,
            warnings: vec![],
            nearest: None,
        }
    }

    fn tool(name: &str, trust: &str, state: &str) -> RawTool {
        RawTool {
            trust: trust.into(),
            name: name.into(),
            state: state.into(),
            tier: "user".into(),
            source: None,
            version: None,
            approved_at: None,
            secrets: vec![],
            sandbox: "none".into(),
        }
    }

    #[test]
    fn a_word_is_one_plain_word() {
        for ok in ["a", "weekly-report", "x.y_z", "A1", &"a".repeat(64)] {
            assert!(is_command_word(ok), "{ok}");
        }
        for bad in [
            "",
            "-rf",
            ".hidden",
            "a b",
            "a;b",
            "a$(b)",
            "a`b`",
            "a'b",
            "a\"b",
            "a|b",
            "a&b",
            "a>b",
            "a\nb",
            "a/b",
            "\u{202e}a",
            "caf\u{e9}",
            &"a".repeat(65),
        ] {
            assert!(!is_command_word(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_draft_is_read_by_id_and_a_skill_on_disk_is_approved_by_name() {
        let mut page = SkillsPageState::default();
        page.skills_loaded(
            vec![
                skill("on-disk", "not_approved", "not approved"),
                skill("moved", "changed", "changed since approval"),
                skill("quiet", "approved", "approved"),
                skill(
                    "loose",
                    "approved",
                    "approved, unrecorded in the ledger (x)",
                ),
            ],
            vec![draft("d-1", "from-a-model")],
            vec![],
            vec![],
        );
        let offers = page.copy_offers(Tab::Skills);
        let commands: Vec<_> = offers.iter().map(|o| o.command.as_str()).collect();
        assert!(
            commands.contains(&"tole skills drafts show d-1"),
            "{commands:?}"
        );
        assert!(
            commands.contains(&"tole skills approve on-disk"),
            "{commands:?}"
        );
        assert!(
            commands.contains(&"tole skills approve moved"),
            "{commands:?}"
        );
        // An approved skill needs the owner again only when its approval is
        // not recorded; one that is in order has no offer.
        assert!(
            commands.contains(&"tole skills approve loose"),
            "{commands:?}"
        );
        assert!(
            !commands.iter().any(|c| c.ends_with("quiet")),
            "{commands:?}"
        );
        let places: Vec<_> = offers.iter().map(|o| o.place).collect();
        assert!(places.contains(&CopyPlace::Approved(1)), "{places:?}");
    }

    #[test]
    fn a_name_that_is_not_one_plain_word_gets_no_offer_and_nothing_is_quoted() {
        let mut page = SkillsPageState::default();
        page.skills_loaded(
            vec![skill("x; rm -rf ~", "not_approved", "not approved")],
            vec![draft("d 1", "ok"), draft("d-2$(id)", "ok")],
            vec![],
            vec![],
        );
        page.tools_loaded(
            vec![
                tool("a b", "not_trusted", "unapproved"),
                tool("$(x)", "not_trusted", "unapproved"),
            ],
            vec![],
            false,
        );
        assert!(page.copy_offers(Tab::Skills).is_empty());
        assert!(page.copy_offers(Tab::ConnectedTools).is_empty());
    }

    #[test]
    fn only_a_tool_that_needs_the_owner_has_an_offer_and_a_changed_one_is_diffed_first() {
        let mut page = SkillsPageState::default();
        page.tools_loaded(
            vec![
                tool("good", "trusted", "approved"),
                tool("new", "not_trusted", "unapproved"),
                tool("moved", "changed", "changed (another command or URL)"),
                tool("gone", "removed", "revoked"),
            ],
            vec![],
            false,
        );
        let offers = page.copy_offers(Tab::ConnectedTools);
        let got: Vec<_> = offers
            .iter()
            .map(|o| (o.place, o.command.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (CopyPlace::Tool(1), "tole plugin approve new"),
                (CopyPlace::Tool(2), "tole plugin diff moved"),
            ]
        );
    }

    #[test]
    fn the_pane_offers_nothing_for_a_tab_that_is_not_drawn_with_rows() {
        let mut pane = SkillsPane::default();
        pane.page.select_tab(Tab::ConnectedTools);
        pane.page.tools_loaded(
            vec![tool("new", "not_trusted", "unapproved")],
            vec![],
            false,
        );
        assert_eq!(pane.copy_offers().len(), 1);
        pane.page.tools_failed("not reachable");
        assert!(
            pane.copy_offers().is_empty(),
            "a failed read draws no cards"
        );
        let unread = SkillsPane::default();
        assert!(unread.copy_offers().is_empty());
    }

    /// Raw values that clean (`printable`) to a plain word but are not one: the
    /// card would show `good` and the command would name a skill or tool that
    /// is not the card's. Each must give no offer, on every kind of card.
    const CLEANS_TO_GOOD: [&str; 9] = [
        "good\u{200b}",
        "\u{200b}good",
        "good\u{202e}",
        "\u{202e}good",
        " good",
        "good ",
        "good\n",
        "\tgood",
        "go\u{feff}od",
    ];

    #[test]
    fn a_raw_name_that_only_cleans_to_a_plain_word_gets_no_offer_on_any_card() {
        for raw in CLEANS_TO_GOOD {
            assert_eq!(
                crate::plain::printable(raw, 80),
                "good",
                "{raw:?} is a case that cleans to a word"
            );
            let mut page = SkillsPageState::default();
            page.skills_loaded(
                vec![
                    skill(raw, "not_approved", "not approved"),
                    skill(raw, "changed", "changed since approval"),
                    skill(raw, "approved", "approved, unrecorded in the ledger (x)"),
                ],
                vec![draft(raw, "ok")],
                vec![],
                vec![],
            );
            page.tools_loaded(
                vec![
                    tool(raw, "not_trusted", "unapproved"),
                    tool(raw, "changed", "changed (another command or URL)"),
                ],
                vec![],
                false,
            );
            assert!(page.copy_offers(Tab::Skills).is_empty(), "{raw:?}");
            assert!(page.copy_offers(Tab::ConnectedTools).is_empty(), "{raw:?}");
        }
        // The plain word itself, in the same places, does get its offers.
        let mut page = SkillsPageState::default();
        page.skills_loaded(
            vec![skill("good", "not_approved", "not approved")],
            vec![draft("good", "ok")],
            vec![],
            vec![],
        );
        page.tools_loaded(
            vec![tool("good", "not_trusted", "unapproved")],
            vec![],
            false,
        );
        assert_eq!(page.copy_offers(Tab::Skills).len(), 2);
        assert_eq!(page.copy_offers(Tab::ConnectedTools).len(), 1);
    }

    #[test]
    fn the_other_rejects_still_hold_on_the_raw_value() {
        for raw in [
            "-good",
            "--help",
            ".good",
            "..",
            ".",
            "g\u{43e}od",
            "\u{ff47}ood",
            &"a".repeat(65),
        ] {
            assert!(plain_word(raw).is_none(), "{raw:?}");
        }
        assert_eq!(plain_word("good-1.2_x").as_deref(), Some("good-1.2_x"));
    }
}
