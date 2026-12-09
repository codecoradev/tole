//! Tokens glue: the model's colours, sizes and type in Rune's terms.
//!
//! `tole_desktop_model::tokens` is the one place a colour or a length is
//! defined. This module only converts: an sRGB `Rgb` becomes Rune's linear
//! `Color`, a `Tone` picks its palette colour, and the few lengths the rail
//! needs are *derived* from the model's own (a tile is a row and a gutter, the
//! rail is a tile and two gutters), so no number is typed twice.

use rune::{Color, TextStyle};
use tole_desktop_model::tokens::{font, size, Palette, Rgb, Tone, DARK};

/// The palette of the window (the dark one is the only theme for now).
pub fn palette() -> Palette {
    DARK
}

/// The backdrop gradient of the non-work surfaces (#1420), as Rune paints
/// it: a top and a bottom colour. The model's token is the source; the ui
/// layer holds no colour literal.
pub fn backdrop_gradient() -> (Color, Color) {
    let g = tole_desktop_model::BACKDROP;
    (color(g.stop0), color(g.stop3))
}

/// A model colour as Rune draws it (`Rgb` is sRGB, `Color` is linear light).
pub fn color(c: Rgb) -> Color {
    let channel = |v: u8| rune::color::srgb_decode(f32::from(v) / 255.0);
    Color {
        r: channel(c.r()),
        g: channel(c.g()),
        b: channel(c.b()),
        a: 1.0,
    }
}

/// The colour of a status meaning (`Palette::tone`).
pub fn tone(t: Tone) -> Color {
    color(palette().tone(t))
}

/// Weight of body text. The model names sizes and families but no weight, so
/// the two weights the shell uses are written here, once.
pub const REGULAR: f32 = 400.0;
/// Weight of names, headings and the selected row.
pub const MEDIUM: f32 = 500.0;

/// Body text (`font::BODY`).
pub fn body() -> TextStyle {
    TextStyle::new(font::BODY, REGULAR)
}

/// Body text at the medium weight: names, the page heading.
pub fn body_medium() -> TextStyle {
    TextStyle::new(font::BODY, MEDIUM)
}

/// Secondary lines and captions (`font::SMALL`).
pub fn small() -> TextStyle {
    TextStyle::new(font::SMALL, REGULAR)
}

/// The heading of a card, at the model's card title size (`font::CARD_TITLE`):
/// the approval card's title and the history's heading.
pub fn card_title() -> TextStyle {
    TextStyle::new(font::CARD_TITLE, MEDIUM)
}

/// Section captions and badges (`font::CAPTION`).
pub fn caption() -> TextStyle {
    TextStyle::new(font::CAPTION, MEDIUM)
}

/// The side of a rail tile: a row and a gutter.
pub fn rail_tile() -> f32 {
    size::ROW_HEIGHT + size::GUTTER
}

/// The width of the rail: a tile between two gutters.
pub fn rail_width() -> f32 {
    rail_tile() + 2.0 * size::GUTTER
}

/// The side of the icon in a rail tile.
pub fn rail_icon() -> f32 {
    size::ICON
}

/// The side of the round connection ring, as wide as a tile.
pub fn ring() -> f32 {
    rail_tile()
}

/// The height of the status line: a row less its gutter.
pub fn status_line_height() -> f32 {
    size::ROW_HEIGHT - size::GUTTER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_colour_round_trips_through_rune_as_the_same_srgb_hex() {
        for rgb in [DARK.background, DARK.accent, DARK.amber, DARK.danger] {
            assert_eq!(
                color(rgb).hex(),
                format!("#{:06x}ff", rgb.hex()),
                "{:06x}",
                rgb.hex()
            );
        }
    }

    #[test]
    fn every_tone_has_its_own_drawn_colour() {
        let tones = [Tone::Neutral, Tone::Good, Tone::Attention, Tone::Bad];
        for (i, a) in tones.iter().enumerate() {
            assert!(tones[i + 1..].iter().all(|b| tone(*a) != tone(*b)));
        }
    }

    #[test]
    fn the_rail_holds_an_icon_in_a_tile_and_a_tile_between_gutters_and_leaves_the_sidebar_wider() {
        // Said against the model's own lengths, not against the formulas above.
        assert!(rail_tile() >= size::ROW_HEIGHT, "a tile is at least a row");
        assert!(
            rail_tile() >= rail_icon() + 2.0 * size::GUTTER,
            "the icon has a gutter on every side"
        );
        assert_eq!(rail_icon(), size::ICON);
        let around = rail_width() - rail_tile();
        assert_eq!(
            around,
            2.0 * size::GUTTER,
            "a gutter on each side of a tile"
        );
        assert!(rail_width() < tole_desktop_model::SIDEBAR_MIN_WIDTH as f32);
        assert_eq!(ring(), rail_tile(), "the ring is as wide as a tile");
        assert!(status_line_height() > 0.0 && status_line_height() < size::ROW_HEIGHT);
    }
}
