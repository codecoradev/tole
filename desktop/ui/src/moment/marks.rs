//! The marks of a moment: one per [`Glyph`] beside the title and one per
//! [`StepState`] in the checklist. Plain strokes on a 16-point square, drawn
//! in the colour of their tone; decoration only (hidden from the accessibility
//! tree), because the title and the state word carry the meaning and a shape
//! is never the only signal.

use rune::Icon;
use rune_kit::glyphs;
use tole_desktop_model::tokens::Tone;
use tole_desktop_model::{Glyph, StepState};

static INFO: Icon = Icon {
    name: "tole-moment-info",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor"/><path d="M8 7.25v3.5" stroke="currentColor" stroke-linecap="round"/><circle cx="8" cy="5.1" r="0.8" fill="currentColor"/>"#,
};

static WAITING: Icon = Icon {
    name: "tole-moment-waiting",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor"/><path d="M8 4.5V8l2.25 1.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static RETRY: Icon = Icon {
    name: "tole-moment-retry",
    view: 16.0,
    body: r#"<path d="M13 8a5 5 0 1 1-1.6-3.7" stroke="currentColor" stroke-linecap="round"/><path d="M12.6 2.2v2.6h-2.6" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static WARNING: Icon = Icon {
    name: "tole-moment-warning",
    view: 16.0,
    body: r#"<path d="M8 2.25L14.25 13H1.75L8 2.25Z" stroke="currentColor" stroke-linejoin="round"/><path d="M8 6.5v3" stroke="currentColor" stroke-linecap="round"/><circle cx="8" cy="11.3" r="0.75" fill="currentColor"/>"#,
};

static QUESTION: Icon = Icon {
    name: "tole-moment-question",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor"/><path d="M6.4 6.4a1.7 1.7 0 1 1 2.4 1.55c-.5.25-.8.6-.8 1.15" stroke="currentColor" stroke-linecap="round"/><circle cx="8" cy="11" r="0.75" fill="currentColor"/>"#,
};

static EMPTY: Icon = Icon {
    name: "tole-moment-empty",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-dasharray="2 2"/>"#,
};

/// The mark beside a moment's title.
pub fn glyph(glyph: Glyph) -> &'static Icon {
    match glyph {
        Glyph::Done => &glyphs::CHECK,
        Glyph::Info => &INFO,
        Glyph::Waiting => &WAITING,
        Glyph::Retry => &RETRY,
        Glyph::Locked => &glyphs::LOCK,
        Glyph::Warning => &WARNING,
    }
}

/// The mark of a step.
pub fn step(state: StepState) -> &'static Icon {
    match state {
        StepState::Done => &glyphs::CHECK,
        StepState::Waiting => &WAITING,
        StepState::Blocked => &WARNING,
        StepState::Missing => &EMPTY,
        StepState::Unknown => &QUESTION,
    }
}

/// The colour meaning of a step. Never the only signal: the state word and
/// the mark say the same.
pub fn step_tone(state: StepState) -> Tone {
    match state {
        StepState::Done => Tone::Good,
        StepState::Waiting => Tone::Attention,
        StepState::Blocked => Tone::Bad,
        StepState::Missing | StepState::Unknown => Tone::Neutral,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const STATES: [StepState; 5] = [
        StepState::Done,
        StepState::Waiting,
        StepState::Blocked,
        StepState::Missing,
        StepState::Unknown,
    ];

    #[test]
    fn every_glyph_has_its_own_mark() {
        let all = [
            Glyph::Info,
            Glyph::Waiting,
            Glyph::Retry,
            Glyph::Locked,
            Glyph::Warning,
        ];
        let names: HashSet<_> = all.iter().map(|g| glyph(*g).name).collect();
        assert_eq!(names.len(), all.len());
    }

    #[test]
    fn every_step_state_has_its_own_mark_so_it_is_not_colour_alone() {
        let names: HashSet<_> = STATES.iter().map(|s| step(*s).name).collect();
        assert_eq!(names.len(), STATES.len());
    }

    #[test]
    fn a_step_that_needs_attention_is_never_drawn_as_a_good_one() {
        assert_eq!(step_tone(StepState::Done), Tone::Good);
        assert_eq!(step_tone(StepState::Blocked), Tone::Bad);
        assert_ne!(step_tone(StepState::Waiting), step_tone(StepState::Done));
        assert_eq!(step_tone(StepState::Unknown), Tone::Neutral);
    }
}
