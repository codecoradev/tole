use super::cap_text_blocks;

#[test]
fn under_cap_joins_blocks_with_newlines() {
    let out = cap_text_blocks(&["alpha", "beta"], 1024);
    assert_eq!(out, "alpha\nbeta\n");
    assert!(!out.contains("truncated"));
}

#[test]
fn single_oversized_block_is_capped_incrementally() {
    let big = "x".repeat(5000);
    let out = cap_text_blocks(&[big.as_str()], 1000);
    assert!(out.chars().count() < 1200, "must not carry the full block");
    assert!(out.contains("truncated, server output exceeded 1000 chars"));
}

#[test]
fn later_blocks_dropped_once_cap_hit() {
    let out = cap_text_blocks(&["aaaa", "bbbb", "cccc"], 6);
    // "aaaa\n" fills 5; "bbbb" contributes 1 char then the cap trips.
    assert!(out.starts_with("aaaa\nb"));
    assert!(out.contains("truncated, server output exceeded 6 chars"));
}

#[test]
fn empty_input_yields_empty_string() {
    assert_eq!(cap_text_blocks(&[], 100), "");
}

/// Issue #251 regression: separators count toward the cap — a
/// hostile server cannot exceed MAX_RESULT_CHARS with thousands of
/// empty (or 1-char) blocks.
#[test]
fn many_small_blocks_cannot_bypass_the_cap() {
    let blocks: Vec<&str> = vec!["a"; 5000];
    let out = cap_text_blocks(&blocks, 1000);
    let content_len =
        out.chars().count() - "…[truncated, server output exceeded 1000 chars]".len() - 1;
    assert!(
        content_len <= 1000 + 2,
        "total content must stay at the cap (+ separator/truncation slack): {content_len}"
    );
    assert!(out.contains("truncated"));
    // The all-empty-block variant: pure newline flood. At most ONE
    // separator byte slips past (the byte that reaches the cap was
    // pushed before the check) — bounded, versus unbounded before.
    let empty: Vec<&str> = vec![""; 5000];
    let out2 = cap_text_blocks(&empty, 1000);
    assert!(
        out2.contains("truncated"),
        "empty-block flood must trip the cap"
    );
    assert!(
        out2.chars().count() <= 1000 + 50,
        "got {}",
        out2.chars().count()
    );
}
