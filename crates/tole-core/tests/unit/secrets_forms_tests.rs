//! Encoded forms of a known secret, and values split by invisible characters
//! (#595, #681). Included by `src/secrets/mod.rs`.

use super::tests::set;
use super::*;

const GH: &str = "tok_0123456789abcdefghijklmnopqrstuvwxyzAB";

#[test]
fn base64_of_an_embedded_secret_is_redacted() {
    // HTTP Basic / git credential, docker config `auth`, `base64 .env`,
    // at every offset mod 3, in both alphabets (#681).
    use base64::engine::general_purpose::{STANDARD, URL_SAFE};
    let s = set(&[("GITHUB_TOKEN", GH)]);
    for plain in [
        format!("x-access-token:{GH}"),
        format!("user:{GH}"),
        format!("GITHUB_TOKEN={GH}\n"),
        format!("a:{GH}:tail"),
        format!("ab:{GH}!"),
        format!("abc:{GH}??"),
    ] {
        for enc in [STANDARD.encode(&plain), URL_SAFE.encode(&plain)] {
            let out = s
                .redact(&format!("Authorization: Basic {enc}"))
                .into_owned();
            // The shape pass (#597) may mask the whole Basic credential.
            assert!(
                out.contains("«GITHUB_TOKEN»") || out.contains("[REDACTED:basic-auth]"),
                "{plain:?} leaked: {out}"
            );
        }
    }
}

#[test]
fn an_embedded_url_safe_base64_form_is_redacted() {
    // A value whose base64 needs `+` and `/` (standard) or `-` and `_`.
    use base64::engine::general_purpose::{STANDARD, URL_SAFE};
    let v = "p@ss/w??rd>>>key=1";
    let s = set(&[("DB_PASSWORD", v)]);
    for pre in ["a:", "ab:", "abc:"] {
        let plain = format!("{pre}{v}!!");
        let (std64, url64) = (STANDARD.encode(&plain), URL_SAFE.encode(&plain));
        assert_ne!(std64, url64, "{plain}: must exercise both alphabets");
        for enc in [std64, url64] {
            let out = s.redact(&format!("Basic {enc}")).into_owned();
            assert!(out.contains("«DB_PASSWORD»"), "{enc} -> {out}");
        }
    }
}

#[test]
fn an_embedded_base64_needle_keeps_the_surrounding_text() {
    use base64::engine::general_purpose::STANDARD;
    let s = set(&[("GITHUB_TOKEN", GH)]);
    let enc = STANDARD.encode(format!("user:{GH}"));
    let out = s.redact(&format!("auth={enc}\n")).into_owned();
    assert!(out.starts_with("auth=") && out.ends_with('\n'), "{out}");
    assert_eq!(out.matches("«GITHUB_TOKEN»").count(), 1, "{out}");
}

#[test]
fn hex_forms_are_redacted_in_both_cases() {
    let s = set(&[("GITHUB_TOKEN", GH)]);
    let lower = hex_encode(GH, false);
    let upper = hex_encode(GH, true);
    assert_ne!(lower, upper);
    assert!(lower.starts_with("746f6b5f"), "sanity: hex of tok_");
    for hex in [lower, upper] {
        assert_eq!(s.redact(&format!("od: {hex}.")), "od: «GITHUB_TOKEN».");
    }
}

#[test]
fn json_slash_and_unicode_escape_forms_are_redacted() {
    let s = set(&[("X_TOKEN", "abc/def/ghi/jkl")]);
    assert_eq!(
        s.redact(r#"{"k":"abc\/def\/ghi\/jkl"}"#),
        r#"{"k":"«X_TOKEN»"}"#
    );
    // Python json.dumps(ensure_ascii=True), either case, a surrogate
    // pair for a character above the BMP, and with `\/` too.
    let s = set(&[("U_SECRET", "pässwörd/😀-ключ")]);
    for text in [
        r#"{"k":"pässwörd/😀-ключ"}"#,
        r#"{"k":"pässwörd/😀-ключ"}"#,
        r#"{"k":"pässwörd\/😀-ключ"}"#,
        r#"{"k":"pässwörd\/😀-ключ"}"#,
        r#"{"k":"pässwörd/😀-ключ"}"#,
    ] {
        assert_eq!(s.redact(text), r#"{"k":"«U_SECRET»"}"#, "{text}");
    }
    // Every character escaped, as some encoders do.
    let all: String = "abcdefgh1"
        .encode_utf16()
        .map(|u| format!("\\u{u:04x}"))
        .collect();
    let s = set(&[("A_TOKEN", "abcdefgh1")]);
    assert_eq!(s.redact(&format!("\"{all}\"")), "\"«A_TOKEN»\"");
}

#[test]
fn json_form_agrees_with_serde_for_the_plain_escape() {
    let v = "q\"b\\s/n\nr\rt\tb\u{8}f\u{c}c\u{1}é";
    let serde = serde_json::to_string(v).unwrap();
    assert_eq!(json_form(v, false, None), serde[1..serde.len() - 1]);
}

#[test]
fn a_secret_split_by_an_invisible_character_is_redacted() {
    let s = set(&[("GITHUB_TOKEN", GH)]);
    let all: Vec<char> = ('\0'..=char::MAX).filter(|c| is_invisible(*c)).collect();
    for zw in all.chunks(200).map(|c| c.iter().collect::<String>()) {
        let split = format!("{}{zw}{}", &GH[..10], &GH[10..]);
        assert_eq!(
            s.redact(&format!("x={split};")),
            "x=«GITHUB_TOKEN»;",
            "{zw:?}"
        );
    }
    // Several, at the edges and between multibyte neighbours.
    let text = format!("é\u{200b}{}\u{200b}{}\u{200b}é", &GH[..3], &GH[3..]);
    assert_eq!(s.redact(&text), "é\u{200b}«GITHUB_TOKEN»\u{200b}é");
    // A split encoded form is found too (base64 of the value).
    let enc = base64::engine::general_purpose::STANDARD_NO_PAD.encode(GH);
    let split = format!("{}\u{200b}{}", &enc[..9], &enc[9..]);
    assert_eq!(s.redact(&split), "«GITHUB_TOKEN»");
}

#[test]
fn invisible_scanning_merges_with_the_plain_scan_and_stays_idempotent() {
    let s = set(&[("A_TOKEN", "abcdefgh"), ("B_TOKEN", "zzzzyyyy1")]);
    let text = "abcdefgh a\u{200b}bcdefgh zzzz\u{200b}yyyy1 abcdefgh";
    let once = s.redact(text).into_owned();
    assert_eq!(once, "«A_TOKEN» «A_TOKEN» «B_TOKEN» «A_TOKEN»");
    assert_eq!(s.redact(&once), once);
    // Overlap across the two scans names each secret once.
    let s = set(&[("A_TOKEN", "11112222xx"), ("B_TOKEN", "2222xx33334444")]);
    assert_eq!(
        s.redact("<11112222\u{200b}xx33334444>"),
        "<«A_TOKEN»«B_TOKEN»>"
    );
}

#[test]
fn invisible_characters_alone_redact_nothing() {
    let s = set(&[("A_TOKEN", "abcdefgh")]);
    for text in [
        "plain \u{200b}text\u{feff}",
        "abcdefg\u{200b}x",
        "ab\u{200b}cdefg",
    ] {
        assert!(matches!(s.redact(text), Cow::Borrowed(_)), "{text:?}");
    }
    // A secret that itself holds an invisible character still matches.
    let s = set(&[("Z_TOKEN", "ab\u{200b}cdefgh")]);
    assert_eq!(s.redact("x ab\u{200b}cdefgh y"), "x «Z_TOKEN» y");
}

#[test]
fn needles_per_value_are_bounded_and_long_enough() {
    for v in [
        "abcdefgh",
        GH,
        "p@ss/w??rd>>>key=1",
        "pässwörd/😀-ключ-with-a-long-tail-0123456789",
        "a\"b\\c\nd/e/f/g/h",
    ] {
        let f = forms(v);
        assert!(f.len() <= MAX_FORMS, "{v}: {}", f.len());
        // The false-positive floor: no needle is shorter than the
        // shortest value (8 characters), embedded base64 included.
        for n in &f {
            assert!(n.chars().count() >= MIN_SECRET_LEN, "{v}: {n}");
        }
    }
    assert_eq!(forms("abcdefgh").iter().map(|n| n.len()).min(), Some(8));
    assert!(forms("abcdefgh").iter().all(|n| n.len() >= 8));
}

#[test]
fn a_large_text_with_invisible_characters_is_still_linear() {
    // Not a timing gate: 4 MiB with an invisible character in every
    // line must finish and redact every planted value.
    let s = set(&[("GITHUB_TOKEN", GH)]);
    let unit = format!("{}\u{200b}{}\n", &GH[..7], &GH[7..]);
    let text = unit.repeat(4 * 1024 * 1024 / unit.len());
    let out = s.redact(&text);
    assert_eq!(
        out.matches("«GITHUB_TOKEN»").count(),
        text.matches('\n').count()
    );
    assert!(!out.contains("tok_"));
}
