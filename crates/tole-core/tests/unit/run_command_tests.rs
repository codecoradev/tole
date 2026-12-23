use super::*;

fn n(c: char, k: usize) -> String {
    std::iter::repeat_n(c, k).collect()
}

#[test]
fn cap_exact_budget_unchanged_one_over_flagged() {
    assert_eq!(cap_output(&n('a', 4000), 4000), (n('a', 4000), false));
    assert!(cap_output(&n('a', 4001), 4000).1);
}

#[test]
fn cap_keeps_head_tail_and_exact_omitted_count() {
    let s = format!("HEAD_MARK{}TAIL_MARK", n('y', 40_000));
    let total = s.chars().count();
    let (out, cut) = cap_output(&s, 4000);
    assert!(cut);
    assert!(out.starts_with("HEAD_MARK") && out.ends_with("TAIL_MARK"));
    assert!(out.chars().count() <= 4000);
    let kept = out.chars().count() - out.split('\n').nth(1).unwrap().chars().count() - 2;
    let want = format!("[... {} characters omitted ...]", total - kept);
    assert_eq!(out.split('\n').nth(1).unwrap(), want);
}

#[test]
fn cap_multibyte_cuts_on_char_boundaries() {
    for c in ['é', '😀'] {
        let (out, cut) = cap_output(&n(c, 10_000), 2000);
        assert!(cut && out.chars().count() <= 2000);
        assert!(out.starts_with(c) && out.ends_with(c));
    }
}

#[test]
fn cap_tiny_budget_falls_back_to_head() {
    assert_eq!(cap_output("abcdef", 3), ("abc".to_owned(), true));
    assert_eq!(cap_output("abcdef", 0), (String::new(), true));
}
