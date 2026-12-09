//! Contrast of the colour tokens (WCAG 2.x relative luminance), so the rule
//! "text and status colours read on every surface" is a test and not a hope.
//! The checklist is docs/design/desktop/accessibility.md, rule C1.
//!
//! What is NOT asserted, and why: the `line` token (borders and dividers) is
//! decoration under 3:1 on every surface, so a control that is told apart from
//! its surroundings by its hairline alone would fail WCAG 1.4.11. Every
//! control of the desktop also carries a label or an icon with a name, so none
//! relies on the hairline; the checklist lists it as a known gap.

use crate::tokens::{tint, Gradient, Palette, Rgb, Tone, BACKDROP, DARK};

/// The WCAG contrast of a text token against the backdrop gradient's
/// lightest stop (#1420: every text token keeps at least 4.5).
#[test]
fn every_text_token_keeps_45_contrast_on_the_backdrop_lightest_stop() {
    let lightest = BACKDROP.lightest();
    for (name, token) in [
        ("text_primary", DARK.text_primary),
        ("text_secondary", DARK.text_secondary),
        ("text_muted", DARK.text_muted),
        ("text_faint", DARK.text_faint),
    ] {
        let ratio = ratio(token, lightest);
        assert!(
            ratio >= 4.5,
            "{name} on the backdrop's lightest stop is {ratio:.2}, under 4.5"
        );
    }
}

#[test]
fn the_backdrop_has_four_ascending_stops_and_a_down_angle() {
    assert_eq!(
        BACKDROP.angle_degrees, 180,
        "the backdrop runs top to bottom"
    );
    let stops = [
        BACKDROP.stop0,
        BACKDROP.stop1,
        BACKDROP.stop2,
        BACKDROP.stop3,
    ];
    // Ascending in position is structural; here the colours themselves must
    // stay within the dark family: none lighter than the panel token (the
    // backdrop is a backdrop, not a surface to read long text on).
    for (i, stop) in stops.iter().enumerate() {
        assert!(
            luminance(*stop) <= luminance(DARK.panel) + 0.02,
            "stop {i} is lighter than the panel token: the backdrop drifts off the theme"
        );
    }
}

/// The sRGB channel `c` (0 to 255) as linear light.
fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.039_28 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Rgb) -> f64 {
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

/// The WCAG contrast ratio of two colours, 1 to 21.
fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

fn surfaces(p: &Palette) -> [(&'static str, Rgb); 6] {
    [
        ("background", p.background),
        ("panel", p.panel),
        ("raised", p.raised),
        ("added", tint::ADDED),
        ("removed", tint::REMOVED),
        ("warning", tint::WARNING),
    ]
}

/// The ratio of the tokens, as a table a failure prints.
fn weakest(p: &Palette, ink: &[(&'static str, Rgb)]) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    for (name, c) in ink {
        for (surface, s) in surfaces(p) {
            out.push((format!("{name} on {surface}"), ratio(*c, s)));
        }
    }
    out
}

#[test]
fn the_ratio_is_the_wcag_one() {
    assert!((ratio(Rgb(0x000000), Rgb(0xFFFFFF)) - 21.0).abs() < 0.01);
    assert!((ratio(Rgb(0x777777), Rgb(0xFFFFFF)) - 4.48).abs() < 0.02);
    assert_eq!(ratio(Rgb(0x123456), Rgb(0x123456)), 1.0);
}

#[test]
fn every_text_token_reads_on_every_surface_at_4_5_to_1() {
    let ink = [
        ("text_primary", DARK.text_primary),
        ("text_secondary", DARK.text_secondary),
        ("text_muted", DARK.text_muted),
        ("text_faint", DARK.text_faint),
    ];
    for (what, r) in weakest(&DARK, &ink) {
        assert!(r >= 4.5, "{what}: {r:.2}");
    }
}

#[test]
fn every_status_and_accent_colour_reads_as_text_on_every_surface() {
    let ink = [
        ("accent", DARK.accent),
        ("ok", DARK.ok),
        ("amber", DARK.amber),
        ("danger", DARK.danger),
    ];
    for (what, r) in weakest(&DARK, &ink) {
        assert!(r >= 4.5, "{what}: {r:.2}");
    }
    for tone in [Tone::Neutral, Tone::Good, Tone::Attention, Tone::Bad] {
        for (surface, s) in surfaces(&DARK) {
            let r = ratio(DARK.tone(tone), s);
            assert!(r >= 4.5, "{tone:?} on {surface}: {r:.2}");
        }
    }
}

#[test]
fn the_tones_are_told_apart_by_more_than_the_ratio() {
    // Contrast is not meaning: two tones that read as one colour to a person
    // who cannot tell red from green are told apart by words and marks (the
    // moments' glyphs and the states' words). This pins that the palette does
    // not give two tones the same colour, which would make even those fail.
    let tones = [Tone::Neutral, Tone::Good, Tone::Attention, Tone::Bad];
    for (i, a) in tones.iter().enumerate() {
        for b in &tones[i + 1..] {
            assert_ne!(DARK.tone(*a), DARK.tone(*b), "{a:?} and {b:?}");
        }
    }
}
