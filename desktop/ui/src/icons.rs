//! The marks of the rail and the list.
//!
//! The model has no icon set and the design draft's glyphs are not in the
//! repository, so these are plain strokes on a 16-point square: one per
//! section, drawn in the colour of their element. They are decoration only
//! (always hidden from the accessibility tree); the name of a control is its
//! label from the string table.

use rune::Icon;
use rune_kit::glyphs;
use tole_desktop_model::Section;

static PLUS: Icon = Icon {
    name: "tole-plus",
    view: 16.0,
    body: r#"<path d="M8 3.5v9M3.5 8h9" stroke="currentColor" stroke-linecap="round"/>"#,
};

static SHIELD: Icon = Icon {
    name: "tole-shield",
    view: 16.0,
    body: r#"<path d="M8 1.75L13 3.5v4c0 3-2.1 5.4-5 6.75C5.1 12.9 3 10.5 3 7.5v-4L8 1.75Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

static CLOCK: Icon = Icon {
    name: "tole-clock",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor"/><path d="M8 4.5V8l2.25 1.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static CHAT: Icon = Icon {
    name: "tole-chat",
    view: 16.0,
    body: r#"<path d="M3 3.5h10v7H7.5L4.75 13v-2.5H3v-7Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

static GEAR: Icon = Icon {
    name: "tole-gear",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.25" stroke="currentColor"/><path d="M8 1.75v1.5M8 12.75v1.5M1.75 8h1.5M12.75 8h1.5M3.6 3.6l1.05 1.05M11.35 11.35l1.05 1.05M3.6 12.4l1.05-1.05M11.35 4.65l1.05-1.05" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// The mark of the Settings button at the foot of the rail.
pub fn gear() -> &'static Icon {
    &GEAR
}

/// The mark of a rail tile.
pub fn section(section: Section) -> &'static Icon {
    match section {
        Section::NewTask => &PLUS,
        Section::Search => &glyphs::SEARCH,
        Section::Approvals => &SHIELD,
        Section::Automations => &CLOCK,
        Section::Discussions => &CHAT,
        Section::SkillsAndTools => &glyphs::STAR,
    }
}

/// The disclosure mark of a group header: open points down.
pub fn disclosure(open: bool) -> &'static Icon {
    if open {
        &glyphs::TRIANGLE_DOWN
    } else {
        &glyphs::TRIANGLE_RIGHT
    }
}

/// The mark of a group's "New task" action.
pub fn plus() -> &'static Icon {
    &PLUS
}

/// The mark in the search field.
pub fn search() -> &'static Icon {
    &glyphs::SEARCH
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_section_has_its_own_mark() {
        let names: HashSet<_> = Section::ALL.iter().map(|s| section(*s).name).collect();
        assert_eq!(names.len(), Section::ALL.len());
    }

    #[test]
    fn the_disclosure_mark_says_open_or_closed() {
        assert_ne!(disclosure(true).name, disclosure(false).name);
    }
}
