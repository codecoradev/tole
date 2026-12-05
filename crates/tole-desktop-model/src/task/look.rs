//! How the rows of a task look, as meanings and not as colours: which ink a
//! step's dot and state take, which a plan item's dot takes, how the owner's
//! own words are made safe to draw, and how tall the composer is. A window
//! turns an [`Ink`] into a colour with [`ink`]; the GPUI view wrote these
//! choices inline, and every window now draws the same ones.

use super::event::PlanStatus;
use super::event::MAX_ANSWER_CHARS;
use super::transcript::StepState;
use crate::plain::printable_text;
use crate::tokens::{Palette, Rgb};

/// A named colour of the palette a row is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ink {
    Primary,
    Secondary,
    Muted,
    Faint,
    Accent,
    Ok,
    Amber,
    Danger,
}

/// The colour of an [`Ink`] in `palette`.
pub const fn ink(palette: &Palette, ink: Ink) -> Rgb {
    match ink {
        Ink::Primary => palette.text_primary,
        Ink::Secondary => palette.text_secondary,
        Ink::Muted => palette.text_muted,
        Ink::Faint => palette.text_faint,
        Ink::Accent => palette.accent,
        Ink::Ok => palette.ok,
        Ink::Amber => palette.amber,
        Ink::Danger => palette.danger,
    }
}

/// The dot before a line and the ink of how it stands at the end of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub dot: Ink,
    pub state: Ink,
}

/// A step of a "Working" group: one going on is the accent, one done is quiet
/// and green, one that did not work is the danger colour in both places (so a
/// failure is never only a dot), one that was abandoned is faint.
pub const fn step_look(state: StepState) -> Look {
    match state {
        StepState::Running => Look {
            dot: Ink::Accent,
            state: Ink::Muted,
        },
        StepState::Done => Look {
            dot: Ink::Ok,
            state: Ink::Faint,
        },
        StepState::Failed => Look {
            dot: Ink::Danger,
            state: Ink::Danger,
        },
        StepState::Unfinished => Look {
            dot: Ink::Faint,
            state: Ink::Faint,
        },
    }
}

/// An item of a plan: the dot says how far it is, the word after it (`plan_mark`)
/// is always faint.
pub const fn plan_look(status: PlanStatus) -> Look {
    Look {
        dot: match status {
            PlanStatus::Completed => Ink::Ok,
            PlanStatus::InProgress => Ink::Accent,
            PlanStatus::Pending => Ink::Faint,
        },
        state: Ink::Faint,
    }
}

/// The owner's own words made safe to draw. The transcript keeps a prompt and
/// a note as typed (they are the owner's), so what is drawn is cleaned here:
/// control characters and the marks that hide or reorder text go, lines stay,
/// and a very long text is cut with a mark. The flag says it was cut.
pub fn owner_words(text: &str) -> (String, bool) {
    printable_text(text, MAX_ANSWER_CHARS)
}

/// The composer is this many lines tall when empty, and at the most.
pub const COMPOSER_LINES: (usize, usize) = (2, 8);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::DARK;

    #[test]
    fn a_failed_step_is_danger_in_the_dot_and_in_the_words_and_nothing_else_is() {
        let steps = [
            StepState::Running,
            StepState::Done,
            StepState::Failed,
            StepState::Unfinished,
        ];
        let danger = |l: Look| [l.dot, l.state].contains(&Ink::Danger);
        let looks = steps.map(step_look);
        assert_eq!(looks.map(danger), [false, false, true, false]);
        assert_eq!(step_look(StepState::Failed).dot, Ink::Danger);
        assert_eq!(step_look(StepState::Failed).state, Ink::Danger);
        assert_ne!(looks[0], looks[1], "going on and done differ");
    }

    #[test]
    fn a_plan_item_says_how_far_it_is_by_its_dot() {
        let dots: Vec<_> = [
            PlanStatus::Pending,
            PlanStatus::InProgress,
            PlanStatus::Completed,
        ]
        .map(|s| plan_look(s).dot)
        .to_vec();
        assert_eq!(dots, [Ink::Faint, Ink::Accent, Ink::Ok]);
    }

    #[test]
    fn every_ink_is_a_palette_colour_and_the_inks_differ() {
        let all = [
            Ink::Primary,
            Ink::Secondary,
            Ink::Muted,
            Ink::Faint,
            Ink::Accent,
            Ink::Ok,
            Ink::Amber,
            Ink::Danger,
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..]
                .iter()
                .all(|b| ink(&DARK, *a) != ink(&DARK, *b)));
        }
        assert_eq!(ink(&DARK, Ink::Danger), DARK.danger);
    }

    #[test]
    fn the_owners_words_lose_what_hides_text_keep_their_lines_and_are_cut() {
        let (clean, cut) = owner_words("pay\u{202E}evil\u{200B}\r\nsecond\tline\u{1b}[31m");
        assert_eq!(clean, "payevil\nsecond\tline [31m");
        assert!(!cut);
        let (long, cut) = owner_words(&"a".repeat(MAX_ANSWER_CHARS + 5));
        assert!(cut && long.chars().count() == MAX_ANSWER_CHARS && long.ends_with('\u{2026}'));
    }

    #[test]
    fn the_composer_is_at_least_a_line_and_grows() {
        assert!(COMPOSER_LINES.0 >= 1 && COMPOSER_LINES.0 < COMPOSER_LINES.1);
    }
}
