//! #1046: the deterministic quote matcher (`tole_core::receipts`). Table tests:
//! verbatim and near matches, partial matches, failures, and adversarial input.

use tole_core::receipts::{
    match_quote, Support, MAX_QUOTE_TOKENS, MAX_TEXT_BYTES, PARTIAL_MIN_PERMILLE,
};

const PAGE: &str = "Acme Corp reported that revenue grew 14% in 2023, driven by the new \
    “Atlas” product line. The CEO said the company does not plan layoffs.\n\n\
    Separately, the board approved a state-of-the-art data centre in Jakarta.";

fn full(quote: &str, text: &str) -> String {
    let m = match_quote(quote, text);
    assert_eq!(m.supported, Support::Full, "{quote:?}: {m:?}");
    assert_eq!(m.similarity, 1000);
    assert_eq!(m.reason, None);
    m.matched_quote.expect("a full match carries its passage")
}

#[test]
fn verbatim_and_normalised_quotes_are_full() {
    for quote in [
        "revenue grew 14% in 2023, driven by the new",
        "REVENUE GREW 14% IN 2023 DRIVEN BY THE NEW",
        "revenue   grew\n14% in\t2023 -- driven by the new",
        "the new \"Atlas\" product line",
        "the new 'Atlas' product line",
        "The CEO said the company does not plan layoffs",
        "a state of the art data centre in Jakarta",
        "reported that revenue grew 14% in 2023, driven by the new “Atlas” product line.",
    ] {
        full(quote, PAGE);
    }
}

#[test]
fn the_matched_quote_is_the_source_passage() {
    let got = full(
        "revenue grew 14% in 2023 driven by the new atlas product",
        PAGE,
    );
    assert_eq!(
        got,
        "revenue grew 14% in 2023, driven by the new “Atlas” product"
    );
}

#[test]
fn glyphs_hyphenation_ligatures_and_invisibles_are_normalised() {
    let text = "The ﬁnal inter-\nnational agreement doesn’t cover the zero\u{200B}width case \
        or the soft\u{00AD}hyphen one.";
    for quote in [
        "the final international agreement doesn't cover",
        "doesn’t cover the zerowidth case or the softhyphen one",
        "THE FINAL INTERNATIONAL AGREEMENT",
    ] {
        full(quote, text);
    }
}

#[test]
fn a_changed_number_or_a_dropped_word_is_partial_never_full() {
    let cases = [
        (
            "revenue grew 12% in 2023, driven by the new Atlas product line",
            "14%",
        ),
        (
            "the CEO said the company does plan layoffs next year",
            "does not plan",
        ),
        (
            "Acme Corp announced that revenue grew 14% in 2023 driven by Atlas",
            "reported",
        ),
    ];
    for (quote, _what) in cases {
        let m = match_quote(quote, PAGE);
        assert_eq!(m.supported, Support::Partial, "{quote:?}: {m:?}");
        assert!(
            m.similarity >= PARTIAL_MIN_PERMILLE && m.similarity < 1000,
            "{m:?}"
        );
        let passage = m.matched_quote.unwrap();
        assert!(
            passage.contains("revenue") || passage.contains("CEO"),
            "{passage}"
        );
    }
}

#[test]
fn unrelated_or_absent_quotes_are_none_with_a_reason() {
    for quote in [
        "the moon is made of green cheese and nothing else",
        "Acme Corp reported that profit collapsed in 2019 because of fraud",
        "completely different words about gardening in spring weather",
    ] {
        let m = match_quote(quote, PAGE);
        assert_eq!(m.supported, Support::None, "{quote:?}: {m:?}");
        assert_eq!((m.matched_quote, m.similarity), (None, 0));
        assert_eq!(m.reason, Some("no matching passage"));
    }
    let m = match_quote("some quote that is long enough to check", "");
    assert_eq!(m.supported, Support::None);
}

#[test]
fn a_quote_smuggled_across_paragraphs_is_not_full() {
    // the tail of paragraph one joined to the head of paragraph two
    let m = match_quote(
        "does not plan layoffs. Separately, the board approved",
        PAGE,
    );
    assert_ne!(m.supported, Support::Full, "{m:?}");
    // the same words inside one paragraph are full
    let flat = PAGE.replace("\n\n", " ");
    full(
        "does not plan layoffs. Separately, the board approved",
        &flat,
    );
    // a quote with its own paragraph break matches a text with that break
    full(
        "does not plan layoffs.\n\nSeparately, the board approved",
        PAGE,
    );
    // a window never spans two paragraphs: half and half is not a partial match
    let text = "alpha beta gamma delta epsilon.\n\nzeta eta theta iota kappa.";
    let m = match_quote("alpha beta gamma delta zeta eta theta iota", text);
    assert_eq!(m.supported, Support::None, "{m:?}");
}

#[test]
fn short_and_long_quotes_are_refused() {
    for quote in [
        "",
        "   ",
        "revenue grew",
        "revenue grew 14%",
        "a b c d e",
        "x y z w",
    ] {
        let m = match_quote(quote, PAGE);
        assert_eq!(m.supported, Support::None, "{quote:?}");
        assert_eq!(m.reason, Some("quote too short to verify"));
    }
    let words = vec!["word"; MAX_QUOTE_TOKENS + 1].join(" ");
    let m = match_quote(&words, &words);
    assert_eq!(
        (m.supported, m.reason),
        (Support::None, Some("quote too long"))
    );
    let ok = vec!["word"; MAX_QUOTE_TOKENS].join(" ");
    assert_eq!(match_quote(&ok, &ok).supported, Support::Full);
    let huge = "x".repeat(100_000);
    assert_eq!(match_quote(&huge, &huge).reason, Some("quote too long"));
}

#[test]
fn repeated_text_matches_the_first_passage_and_stays_fast() {
    let text = "the cat sat on the mat. ".repeat(5000);
    let got = full("the cat sat on the mat the cat sat", &text);
    assert!(got.starts_with("the cat sat on the mat."), "{got}");
    // pathological repetition for the matcher's inner loops
    let a = "a ".repeat(200_000);
    let q = "a ".repeat(MAX_QUOTE_TOKENS - 1) + "b";
    let t = std::time::Instant::now();
    assert_eq!(match_quote(&q, &a).supported, Support::Partial);
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

#[test]
fn oversized_odd_and_hostile_text_never_panics() {
    let big = "lorem ipsum dolor sit amet ".repeat(MAX_TEXT_BYTES / 20);
    let m = match_quote("lorem ipsum dolor sit amet lorem", &big);
    assert_eq!(m.supported, Support::Full);
    assert!(m.text_truncated);
    // a passage past the cap is not found and the verdict says why it may be
    let tail = format!(
        "{}needle haystack thread cotton wool",
        "pad ".repeat(MAX_TEXT_BYTES)
    );
    let m = match_quote("needle haystack thread cotton wool", &tail);
    assert_eq!((m.supported, m.text_truncated), (Support::None, true));
    // the cut lands inside a multi-byte character
    let wide = "é".repeat(MAX_TEXT_BYTES);
    assert!(match_quote("some quote that is long enough", &wide).text_truncated);
    for text in [
        "\0\0\0 \u{FFFD}\u{FFFD} \u{202E}evil\u{202C} word word word word",
        &"-\n".repeat(10_000),
        &"\u{200B}".repeat(10_000),
        &"'".repeat(10_000),
        &"x".repeat(MAX_TEXT_BYTES),
        "ünï cödé ẞ ǅ İ ﬃ ﬆ 😀😀😀 日本語のテキスト",
    ] {
        match_quote("word word word word and more words", text);
        match_quote(
            &String::from_utf8_lossy(&[0xff, 0xfe, b' ', 0x80, b'a']),
            text,
        );
    }
}

#[test]
fn the_matched_quote_shows_invisible_characters_and_stays_bounded() {
    let text = "this is a \u{202E}spoofed\u{202C} passage of text here";
    let got = full("this is a spoofed passage of text here", text);
    assert!(
        got.contains("\\u{202e}") && got.contains("\\u{202c}"),
        "{got}"
    );
    assert!(
        !got.chars().any(|c| c.is_control() || c == '\u{202E}'),
        "{got}"
    );
    let spaced = format!("alpha{}beta gamma delta epsilon zeta", " \t".repeat(50_000));
    assert_eq!(
        full("alpha beta gamma delta epsilon zeta", &spaced),
        "alpha beta gamma delta epsilon zeta"
    );
}

#[test]
fn the_verdict_serialises_for_the_tool_output() {
    let m = match_quote("revenue grew 14% in 2023 driven by", PAGE);
    let v = serde_json::to_value(&m).unwrap();
    assert_eq!(v["supported"], "full");
    assert_eq!(v["text_truncated"], false);
    let n = serde_json::to_value(match_quote("too short", PAGE)).unwrap();
    assert_eq!(
        (n["supported"].as_str(), n["matched_quote"].is_null()),
        (Some("none"), true)
    );
}

#[test]
fn a_changed_sign_symbol_or_separator_is_never_full() {
    // (source phrase, claimed phrase): each pair differs only in what a number says
    let pairs = [
        (
            "the net result was -5 points overall",
            "the net result was 5 points overall",
        ),
        (
            "the net result was \u{2212}5 points overall",
            "the net result was 5 points overall",
        ),
        (
            "the net result was -5 points overall",
            "the net result was +5 points overall",
        ),
        (
            "the price rose to $5 for the whole pack",
            "the price rose to \u{20AC}5 for the whole pack",
        ),
        (
            "the price rose to $5 for the whole pack",
            "the price rose to 5 for the whole pack",
        ),
        (
            "the share rose to 5% for the whole year",
            "the share rose to 5 for the whole year",
        ),
        (
            "the fund holds 1,000 shares in the firm",
            "the fund holds 1.000 shares in the firm",
        ),
        (
            "the fund holds 1,000 shares in the firm",
            "the fund holds 1000 shares in the firm",
        ),
    ];
    for (source, claim) in pairs {
        let text = format!("Intro text here. {source}. Closing words follow.");
        let m = match_quote(claim, &text);
        assert_eq!(
            m.supported,
            Support::Partial,
            "{claim:?} vs {source:?}: {m:?}"
        );
        assert!(m.similarity < 1000);
        // and the other way round
        let m = match_quote(
            source,
            &format!("Intro text here. {claim}. Closing words follow."),
        );
        assert_eq!(
            m.supported,
            Support::Partial,
            "{source:?} vs {claim:?}: {m:?}"
        );
    }
    // controls: the same number with other punctuation, glyphs and spacing is full
    let text = "The net result was -5 points, a \u{201C}fall\u{201D} of $1,000 or 5% overall.";
    for quote in [
        "the net result was -5 points a fall of $1,000 or 5% overall",
        "THE NET RESULT WAS \u{2212}5 POINTS, A \"FALL\" OF $ 1,000 OR 5 % OVERALL",
        "a 'fall' of $1,000 or 5% overall",
    ] {
        full(quote, text);
    }
}

#[test]
fn a_sign_or_percent_clipped_at_the_span_edge_is_never_full() {
    // (source phrase, claimed phrase): the source number carries a sign or
    // unit token that sits just outside the claimed run's edge (#1523)
    let pairs = [
        // sign clipped left: the text says -5, the quote claims 5
        (
            "-5 percent growth rate overall",
            "5 percent growth rate overall",
        ),
        (
            "\u{2212}5 percent growth rate overall",
            "5 percent growth rate overall",
        ),
        // currency clipped left: $5 claimed as 5
        (
            "$5 percent growth rate overall",
            "5 percent growth rate overall",
        ),
        // percent clipped left: %45 claimed as 45
        (
            "%45 index level today overall",
            "45 index level today overall",
        ),
        // percent clipped right: the text says 5%, the quote claims 5
        (
            "the overall index grew by 5%",
            "the overall index grew by 5",
        ),
        (
            "the overall index grew by 5\u{2030}",
            "the overall index grew by 5",
        ),
        // currency clipped right
        (
            "the overall price fell to 5\u{20AC}",
            "the overall price fell to 5",
        ),
        // both edges clipped at once
        (
            "-5 reportedly grew from 9 to 77%",
            "5 reportedly grew from 9 to 77",
        ),
    ];
    for (source, claim) in pairs {
        let text = format!("Intro text here. {source}. Closing words follow.");
        let m = match_quote(claim, &text);
        assert_eq!(
            m.supported,
            Support::Partial,
            "{claim:?} vs {source:?}: {m:?}"
        );
        assert!(
            m.similarity >= PARTIAL_MIN_PERMILLE && m.similarity < 1000,
            "{m:?}"
        );
        // the passage shown to the human carries the clipped token
        let passage = m
            .matched_quote
            .expect("a partial match carries its passage");
        assert!(
            passage.contains(source),
            "{claim:?} vs {source:?}: {passage:?}"
        );
    }
    // the same at the very start and the very end of the text
    let m = match_quote(
        "5 percent growth rate overall",
        "-5 percent growth rate overall. Closing words follow.",
    );
    assert_eq!(m.supported, Support::Partial, "{m:?}");
    let m = match_quote(
        "the overall index grew by 5",
        "Intro text here. the overall index grew by 5%.",
    );
    assert_eq!(m.supported, Support::Partial, "{m:?}");

    // controls: the quote stays full when nothing at the run's edge is clipped
    for (source, claim) in [
        // no sign or symbol next to the edge number
        (
            "5 percent growth rate overall",
            "5 percent growth rate overall",
        ),
        // the quote carries the sign itself
        (
            "-5 percent growth rate overall",
            "-5 percent growth rate overall",
        ),
        // ordinary punctuation next to the run is dropped, not clipped
        (
            ", 5 percent growth rate overall",
            "5 percent growth rate overall",
        ),
        (
            "the overall index grew by 5.",
            "the overall index grew by 5",
        ),
        // a hyphen after the number is punctuation: the tokenizer makes no
        // sign token of it, so there is nothing to clip
        (
            "5- percent growth rate overall",
            "5 percent growth rate overall",
        ),
    ] {
        full(
            claim,
            &format!("Intro text here. {source}. Closing words follow."),
        );
    }
}

#[test]
fn every_line_break_style_can_be_a_paragraph_boundary() {
    for sep in [
        "\n\n",
        "\r\n\r\n",
        "\r\r",
        "\n\r\n",
        "\u{2029}",
        "\u{85}\u{85}",
        "\u{2028}\u{2028}",
    ] {
        let text = format!("alpha beta gamma delta epsilon.{sep}zeta eta theta iota kappa.");
        let m = match_quote("delta epsilon zeta eta theta", &text);
        assert_ne!(m.supported, Support::Full, "{sep:?}: {m:?}");
    }
    // a single break of any style is plain wrapping, and a line-end hyphen still joins
    for sep in ["\n", "\r\n", "\r", "\u{85}", "\u{2028}"] {
        let text = format!("alpha beta gamma delta epsilon.{sep}zeta eta theta iota kappa.");
        full("delta epsilon zeta eta theta", &text);
        full(
            "the international deal covered it",
            &format!("the inter-{sep}national deal covered it"),
        );
    }
}

/// #1519: on a long page, passages with the quote's words in another order
/// must not crowd out the one that lines up.
#[test]
fn shuffled_copies_of_the_words_do_not_hide_a_partial() {
    let quote = "revenue at the northern plant grew 14 points in 2023 after the new line opened";
    let shuffled: Vec<&str> = quote.split(' ').rev().collect();
    let real = quote.replace("14", "17");
    let copies = format!("{} filler ", shuffled.join(" ")).repeat(2_000);
    for text in [
        format!("{real} and then more text follows. {copies}"),
        format!("{copies}{real}"),
        format!("{copies}{real} filler {copies}"),
    ] {
        let m = match_quote(quote, &text);
        assert_eq!(m.supported, Support::Partial, "{m:?}");
        assert!(m.matched_quote.unwrap().contains("17 points"));
    }
}

/// The best window by shared words may line up worse than its neighbour.
#[test]
fn a_neighbour_of_the_best_window_is_compared_too() {
    let quote = "word0 word1 word2 word3 word4 word5 word6 word7";
    let page = "x word2 word3 x word5 x word7 word3 word1 word0 word6 word4 word7 word2 word5 \
        word1 word2 word3 word4 x word6 word7 word5 word3 word7 word4 word1 word2 word6 word0";
    let m = match_quote(quote, page);
    let found = m.matched_quote.as_deref();
    assert_eq!(found, Some("word1 word2 word3 word4 x word6 word7"));
    assert_eq!((m.supported, m.similarity), (Support::Partial, 800));
}
