use super::*;

fn run(raw: &'static [u8], show: bool) -> Vec<String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut out = Vec::new();
    rt.block_on(drain("srv", raw, show, |l| out.push(l)));
    out
}

#[test]
fn escape_sequences_reach_no_line_raw() {
    let raw: &[u8] = b"\x1b]52;c;cGF3bmVk\x07fake\n\x1b[2J\x1b[1;32m? write: approved\x1b[0m\r\n\xe2\x80\xaeevil\n";
    let lines = run(raw, true);
    assert_eq!(lines.len(), 3, "{lines:?}");
    for l in &lines {
        assert!(!l.chars().any(|c| c.is_control()), "control char in {l:?}");
        assert!(l.starts_with("mcp srv: "), "{l:?}");
    }
    assert!(lines[0].contains("\\u{1b}]52;c;"), "{:?}", lines[0]);
    assert!(lines[2].contains("\\u{202e}evil"), "{:?}", lines[2]);
}

#[test]
fn nothing_is_shown_unless_verbose_but_all_is_read() {
    assert!(run(b"a\nb\nc", false).is_empty());
    assert_eq!(
        run(b"a\nb\nc", true).len(),
        3,
        "a last line without a newline counts"
    );
}

#[test]
fn lines_and_their_number_are_capped() {
    let long: &'static [u8] = Box::leak("x".repeat(MAX_LINE + 50).into_bytes().into_boxed_slice());
    let line = &run(long, true)[0];
    assert_eq!(
        line.chars().count(),
        "mcp srv: ".len() + MAX_LINE + 1,
        "{line}"
    );
    assert!(line.ends_with('…'));
    let many: &'static [u8] =
        Box::leak("l\n".repeat(MAX_LINES + 30).into_bytes().into_boxed_slice());
    assert_eq!(run(many, true).len(), MAX_LINES);
}

#[test]
fn a_server_name_with_control_characters_is_escaped_too() {
    assert_eq!(shown("a\x1bb", b"hi\n"), "mcp a\\u{1b}b: hi");
}
