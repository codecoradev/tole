//! A passage redacted by what the whole text shows (#1519). Included by
//! `src/secrets/span.rs`.

use super::*;

const KEY: &str = "Zx9kQ2mPz7Lw4Rt8Vb3N";
const GH: &str = "tok_0123456789abcdefghijklmnopqrstuvwxyzAB";

/// `needle` of `text`, redacted in its context.
fn part(set: &SecretSet, text: &str, needle: &str) -> String {
    let at = text.find(needle).unwrap();
    set.redact_passage(text, at..at + needle.len())
}

#[test]
fn a_shape_named_before_the_passage_is_masked_in_it() {
    let set = SecretSet::default();
    let text = format!("The notes say API_KEY={KEY} is required for the panel. Bye.");
    // on its own the value has no shape
    assert_eq!(set.redact(KEY), KEY);
    let out = part(&set, &text, &format!("{KEY} is required"));
    assert_eq!(out, "[REDACTED:env-secret] is required");
    // a passage that starts or ends inside the value gets the mask too
    assert_eq!(part(&set, &text, &KEY[5..9]), "[REDACTED:env-secret]");
    // text around it is shown as it is
    assert_eq!(part(&set, &text, "The notes say"), "The notes say");
    assert_eq!(
        part(&set, &text, "for the panel. Bye."),
        "for the panel. Bye."
    );
}

#[test]
fn a_private_key_is_masked_by_its_header() {
    let body = "MIIEpAIBAAKCAQEA7bq1Zk0pXv9dLw3sT5uYh2Rj8Nc4Me6Fg\n".repeat(6);
    // put together here, so that no secret scanner takes this file for a key
    let kind = ["RSA ", "PRIVATE KEY"].concat();
    let text = format!("intro\n-----BEGIN {kind}-----\n{body}-----END {kind}-----\noutro text");
    let out = part(&SecretSet::default(), &text, &body[60..160]);
    assert_eq!(out, "[REDACTED:private-key]");
    assert_eq!(
        part(&SecretSet::default(), &text, "outro text"),
        "outro text"
    );
}

#[test]
fn known_values_and_several_masks_line_up() {
    let set = SecretSet::default().with("GITHUB_TOKEN", GH);
    let text = format!("a {GH} b API_KEY={KEY} c {GH}{GH} d «GITHUB_TOKEN» e");
    let whole = set.redact(&text).into_owned();
    assert_eq!(set.redact_passage(&text, 0..text.len()), whole);
    assert_eq!(
        part(&set, &text, &format!("{} b API", &GH[9..])),
        "«GITHUB_TOKEN» b API"
    );
    assert_eq!(part(&set, &text, " c "), " c ");
    assert_eq!(part(&set, &text, " d "), " d ");
}

#[test]
fn any_passage_is_a_slice_of_the_redacted_text() {
    let set = SecretSet::default().with("GITHUB_TOKEN", GH);
    // masks and brackets of the page's own, a secret that repeats what follows it
    let text = format!(
        "é «x» [REDACTED:env-secret] [REDACTED: {GH} , , {GH}, TOKEN={KEY}{KEY} TOKEN={KEY} ü {KEY}"
    );
    let whole = set.redact(&text).into_owned();
    assert!(!text.contains('\n'), "a second pass changes nothing here");
    let ends: Vec<usize> = (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect();
    for (n, &from) in ends.iter().enumerate() {
        for &to in ends[n + 1..].iter().step_by(7) {
            let out = set.redact_passage(&text, from..to);
            assert!(whole.contains(&out), "{from}..{to}: {out}");
            assert!(!out.contains(&GH[..12]), "{from}..{to}: {out}");
        }
    }
}

#[test]
fn a_look_alike_of_the_page_does_not_move_the_passage() {
    let set = SecretSet::default();
    // an unclosed `[REDACTED:` before a real mask is text, not a longer mask
    let text = "see [REDACTED: one : two https://bob:hunt@er2@host.io/x";
    let out = part(&set, text, "ob:hunt@er2@host.");
    assert_eq!(out, "ob:[REDACTED:url-password]@host.");
    assert_eq!(part(&set, text, "one : two"), "one : two");
    // a name may hold a bracket
    let set = SecretSet::default().with("A]B", GH);
    let text = format!("x [REDACTED:{GH} y {GH} z");
    assert_eq!(part(&set, &text, " y "), " y ");
    assert_eq!(part(&set, &text, " z"), " z");
}

#[test]
fn masks_that_touch_are_returned_together() {
    let two = "key_abcdefghijklmnopqrstuvwxyz0123456789XY";
    let set = SecretSet::default().with("ONE", GH).with("TWO", two);
    let text = format!("a {GH}{two} b");
    let whole = set.redact(&text).into_owned();
    for needle in [GH, two] {
        assert_eq!(format!("a {} b", part(&set, &text, needle)), whole);
    }
}

#[test]
fn a_value_on_the_line_after_its_name_is_masked() {
    let set = SecretSet::default().with("GITHUB_TOKEN", GH);
    let text = format!("Authorization: Bearer\n\n{KEY} to every call\r\n{GH}\nAPI_KEY={KEY} end");
    // on two lines the redactor does not see it
    assert!(set.redact(&text).contains(KEY));
    let out = part(&set, &text, &format!("{KEY} to every call\r\n{GH}"));
    assert_eq!(out, "[REDACTED:bearer-token] to every call  «GITHUB_TOKEN»");
    assert_eq!(part(&set, &text, " end"), " end");
}

#[test]
fn texts_that_do_not_line_up_give_a_mask() {
    assert_eq!(place("abc", "abd", &[], &(0..2)), None);
    assert_eq!(place("a secret b", "a [REDACTED:x] c", &[], &(0..3)), None);
    assert_eq!(place("ab", "a[REDACTED:x]ab", &[], &(0..2)), None);
}
