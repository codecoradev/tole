//! A key must not reach any text, and an address must not carry anything but
//! an address.

use super::*;
use crate::strings::ai as words;

const KEY: &str = "sk-hostile-Zx9Qw7Er5Ty3Ui1Op";

#[test]
fn a_secret_prints_no_text_in_any_format_and_the_key_is_in_no_error() {
    let secret = clean_key(KEY).unwrap();
    for shown in [
        format!("{secret:?}"),
        format!("{secret:#?}"),
        format!("{:?}", Some(&secret)),
        format!("{:?}", vec![&secret]),
    ] {
        assert!(!shown.contains(KEY) && !shown.contains("Zx9Q"), "{shown}");
        assert!(shown.contains("redacted"), "{shown}");
    }
    // A refused key says why in fixed words, whatever was pasted.
    for pasted in [
        format!("{KEY} {KEY}"),
        format!("{KEY}\u{0}"),
        KEY.repeat(40),
        format!("{KEY}\u{202e}"),
    ] {
        let err = clean_key(&pasted).unwrap_err();
        assert!(!format!("{err:?}").contains("Zx9Q"));
        assert!(!words::key_error(err).contains("Zx9Q"));
    }
}

#[test]
fn an_address_with_anything_but_an_address_in_it_is_refused() {
    let hostile = [
        ("https://user:pw@api.example.com/v1", AddressError::Userinfo),
        (
            "https://sk-live-abc123@api.example.com/v1",
            AddressError::Userinfo,
        ),
        (
            "https://api.example.com/v1?api_key=sk-1",
            AddressError::Shape,
        ),
        ("https://api.example.com/v1#frag", AddressError::Shape),
        ("http://api.example.com/v1", AddressError::NotSecure),
        ("http://10.0.0.5/v1", AddressError::NotSecure),
        ("http://localhost.evil.com/v1", AddressError::NotSecure),
        ("ftp://api.example.com", AddressError::Scheme),
        ("file:///etc/passwd", AddressError::Scheme),
        ("javascript:alert(1)", AddressError::Scheme),
        ("api.example.com/v1", AddressError::Scheme),
        ("//api.example.com", AddressError::Scheme),
        ("https://api.example.com/v 1", AddressError::Characters),
        ("https://api.example.com/\u{7}", AddressError::Characters),
        ("https://api.example.com/a\nb", AddressError::Characters),
        ("https://api.exampl\u{e9}.com", AddressError::Characters),
        (
            "https://api.example.com/\u{202e}v1",
            AddressError::Characters,
        ),
        ("https://api.example.com/\u{200b}", AddressError::Characters),
        ("https://", AddressError::Shape),
        ("https://:443", AddressError::Shape),
        ("https://api.example.com:0", AddressError::Shape),
        ("https://api.example.com:99999", AddressError::Shape),
        ("https://0x7f.1", AddressError::Shape),
        ("", AddressError::Empty),
        ("   ", AddressError::Empty),
    ];
    for (address, why) in hostile {
        assert_eq!(
            AiService::another(address, None).err(),
            Some(ServiceError::Address(why)),
            "{address:?}"
        );
    }
}

#[test]
fn a_huge_address_or_model_is_refused_before_it_is_walked() {
    let huge = format!("https://example.com/{}", "a".repeat(10_000_000));
    assert_eq!(
        AiService::another(&huge, None).err(),
        Some(ServiceError::Address(AddressError::TooLong))
    );
    let edge = format!("https://example.com/{}", "a".repeat(MAX_ADDRESS_CHARS - 20));
    assert!(AiService::another(&edge, None).is_ok());
    let over = format!("https://example.com/{}", "a".repeat(MAX_ADDRESS_CHARS));
    assert!(AiService::another(&over, None).is_err());
    assert_eq!(
        AiService::another(
            "https://example.com",
            Some(&"m".repeat(MAX_MODEL_CHARS + 1))
        )
        .err(),
        Some(ServiceError::Model(ModelError::TooLong))
    );
    assert_eq!(
        AiService::another("https://example.com", Some("a b")).err(),
        Some(ServiceError::Model(ModelError::Characters))
    );
    assert_eq!(
        AiService::another("https://example.com", Some("m\u{0}")).err(),
        Some(ServiceError::Model(ModelError::Characters))
    );
}

#[test]
fn an_address_is_kept_cleaned_so_what_reaches_the_environment_is_plain() {
    let s = AiService::another("https://API.Example.com/v1//", None).unwrap();
    let url = s.base_url();
    assert!(url.is_ascii() && !url.chars().any(|c| c.is_control() || c.is_whitespace()));
    assert_eq!(url, "https://api.example.com/v1");
}

#[test]
fn an_address_in_international_form_is_refused_and_a_plain_one_with_xn_inside_is_not() {
    // The key goes wherever the address says; a look-alike written in ASCII
    // (xn--) is not taken, at any label and in any case. Nothing else is
    // judged about the host: a look-alike in plain letters is the owner's to read.
    for address in [
        "https://xn--pple-43d.com/v1",
        "https://api.xn--pple-43d.com",
        "https://XN--pple-43d.com",
        "https://example.xn--p1ai/v1",
    ] {
        assert_eq!(
            AiService::another(address, None).err(),
            Some(ServiceError::Address(AddressError::International)),
            "{address}"
        );
    }
    for address in [
        "https://api.exn--ample.com/v1",
        "https://xn-example.com",
        "https://example.com/xn--path",
    ] {
        assert!(AiService::another(address, None).is_ok(), "{address}");
    }
}
