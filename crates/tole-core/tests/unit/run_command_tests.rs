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

/// #1606: the line that tells a job from a command survives a command longer
/// than the preview, also after `finalized` bounds it again, and the count of
/// the lines left out is the true one.
#[test]
fn a_long_command_does_not_push_out_the_background_job_line() {
    use crate::action_summary::MAX_PREVIEW_LINES;
    let tool = crate::jobs::JobStartTool::new(std::env::temp_dir());
    let script: Vec<String> = (1..=20).map(|n| format!("step{n}")).collect();
    let input = json!({"command": format!("bash -c '{}'", script.join("\n"))});
    let s = tool.action_summary(&input).unwrap();
    let s = s.finalized(&crate::secrets::SecretSet::default());
    assert_eq!(s.preview.len(), MAX_PREVIEW_LINES);
    let first = "STARTS A BACKGROUND JOB: it keeps running after this turn";
    assert_eq!(s.preview[0], first);
    assert_eq!(s.preview[10], "> step10");
    assert!(s.preview[11].contains("(10 more lines"), "{:?}", s.preview);
    assert!(s.preview_truncated);
}
