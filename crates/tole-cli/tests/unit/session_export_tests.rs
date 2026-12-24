use super::*;
use serde_json::json;

fn entry(seq: u64, kind: &str, payload: Value) -> Entry {
    Entry {
        seq,
        id: format!("e_{seq}"),
        parent_id: None,
        kind: EntryType::from_string(kind),
        timestamp: 1_700_000_000_000 + seq,
        payload,
    }
}

fn sample() -> Vec<Entry> {
    vec![
        entry(
            1,
            "message",
            json!({"role":"user","text":"hi <b>there</b>"}),
        ),
        entry(
            2,
            "intent",
            json!({"tool":"read_file","input":{"path":"a.txt"}}),
        ),
        entry(3, "tool_result", json!({"ok":true,"output":"line1\nline2"})),
        entry(4, "error", json!({"ok":false,"error":"boom & bust"})),
        entry(
            5,
            "message",
            json!({"role":"assistant","text":"first answer"}),
        ),
        entry(6, "message", json!({"role":"user","text":"more"})),
        entry(
            7,
            "message",
            json!({"role":"assistant","text":"the last answer"}),
        ),
        entry(8, "state", json!({"pc":"Final"})),
    ]
}

use crate::test_dir::TestDir;
fn ws(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-export-{tag}"))
}

#[test]
fn last_answer_is_the_newest_nonempty_assistant_message() {
    assert_eq!(last_answer(&sample()).as_deref(), Some("the last answer"));
    assert_eq!(last_answer(&[]), None);
    let only_user = vec![entry(1, "message", json!({"role":"user","text":"q"}))];
    assert_eq!(last_answer(&only_user), None);
    // An empty assistant message (a tool-only step) is skipped.
    let mut v = sample();
    v.push(entry(9, "message", json!({"role":"assistant","text":"  "})));
    assert_eq!(last_answer(&v).as_deref(), Some("the last answer"));
    // A tool result that merely mentions the role is not an answer.
    let tr = vec![entry(
        1,
        "tool_result",
        json!({"role":"assistant","text":"x"}),
    )];
    assert_eq!(last_answer(&tr), None);
}

#[test]
fn html_escapes_everything_and_carries_no_script() {
    let evil = "<script>alert(1)</script> \"onload=\"x\" '&'";
    let entries = vec![
        entry(1, "message", json!({"role":"user","text":evil})),
        entry(2, "message", json!({"role":"assistant","text":evil})),
        entry(3, "intent", json!({"tool":evil,"input":{"k":evil}})),
        entry(4, "tool_result", json!({"ok":true,"output":evil})),
        entry(5, "error", json!({"ok":false,"error":evil})),
        entry(6, evil, json!({"x":evil})),
        entry(
            7,
            "message",
            json!({"role":evil,"text":"t","images":[{"path":evil}]}),
        ),
    ];
    let page = render_html(evil, &entries);
    assert!(
            page.contains(
                "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">"
            ),
            "CSP meta"
        );
    assert!(!page.to_lowercase().contains("<script"), "no script tag");
    assert!(!page.contains("<b>"));
    assert!(
        !page.contains("onload=\"x"),
        "attribute-breaking quote escaped"
    );
    assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(page.contains("&quot;onload=&quot;x&quot;"));
    // Nothing external: no src/href/url(), no @import.
    for bad in [" src=", "href=", "url(", "@import", "<link", "<iframe"] {
        assert!(!page.contains(bad), "{bad}");
    }
    assert!(page.contains("prefers-color-scheme:dark"));
    // The only tags are the fixed ones: count '<' that are not entities.
    let opened = page.matches('<').count();
    let closed = page.matches('>').count();
    assert_eq!(opened, closed);
}

#[test]
fn html_shows_the_whole_transcript() {
    let page = render_html("s-1", &sample());
    for want in [
        "tole session s-1",
        "hi &lt;b&gt;there&lt;/b&gt;",
        "tool call: read_file",
        "line1\nline2",
        "boom &amp; bust",
        "the last answer",
        "#8 state",
    ] {
        assert!(page.contains(want), "{want}");
    }
}

#[test]
fn jsonl_is_the_entries_exactly_as_stored() {
    let entries = sample();
    let text = render_jsonl(&entries).unwrap();
    assert!(text.ends_with('\n'));
    let back: Vec<Entry> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(back, entries);
    assert_eq!(text.lines().count(), entries.len());
}

#[test]
fn export_writes_default_and_explicit_paths_inside_the_workspace() {
    let w = ws("ok");
    let p = export(&sample(), "s-1", &w, None).unwrap();
    assert_eq!(p, w.join(".tole/exports/s-1.html"));
    assert!(std::fs::read_to_string(&p)
        .unwrap()
        .contains("<!doctype html>"));
    let j = export(&sample(), "s-1", &w, Some("out.JSONL")).unwrap();
    assert_eq!(j, w.join("out.JSONL"));
    assert_eq!(
        std::fs::read_to_string(&j).unwrap(),
        render_jsonl(&sample()).unwrap()
    );
    let abs = w.join("abs.html");
    let a = export(&sample(), "s-1", &w, Some(abs.to_str().unwrap())).unwrap();
    assert_eq!(a, abs);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn an_existing_file_is_never_overwritten() {
    let w = ws("exists");
    std::fs::write(w.join("keep.html"), "precious").unwrap();
    let e = export(&sample(), "s-1", &w, Some("keep.html")).unwrap_err();
    assert!(
        e.contains("already exists") && e.contains("pick another path"),
        "{e}"
    );
    assert_eq!(
        std::fs::read_to_string(w.join("keep.html")).unwrap(),
        "precious"
    );
    // The default path too, on the second run.
    export(&sample(), "s-1", &w, None).unwrap();
    let e = export(&sample(), "s-1", &w, None).unwrap_err();
    assert!(e.contains("already exists"), "{e}");
}

#[test]
fn paths_outside_the_workspace_are_refused() {
    let base = ws("jail");
    let w = base.join("work");
    std::fs::create_dir(&w).unwrap();
    let outside = ws("jail-out");
    for bad in [
        "../x.html".to_string(),
        "sub/../../x.html".to_string(),
        outside.join("x.html").to_string_lossy().into_owned(),
        "/etc/x.html".to_string(),
    ] {
        let e = export(&sample(), "s-1", &w, Some(&bad)).unwrap_err();
        assert!(
            e.contains("outside the workspace jail") || e.contains("No such file"),
            "{bad}: {e}"
        );
    }
    assert!(!outside.join("x.html").exists());
    assert!(!base.join("x.html").exists());
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_lead_the_export_out_or_be_followed() {
    use std::os::unix::fs::symlink;
    let w = ws("sym");
    let outside = ws("sym-out");
    // A directory symlink pointing away.
    symlink(&outside, w.join("link")).unwrap();
    let e = export(&sample(), "s-1", &w, Some("link/x.html")).unwrap_err();
    assert!(e.contains("outside the workspace jail"), "{e}");
    // A file symlink at the target, to an outside path and a dangling one.
    symlink(outside.join("victim.html"), w.join("f.html")).unwrap();
    let e = export(&sample(), "s-1", &w, Some("f.html")).unwrap_err();
    assert!(e.contains("already exists"), "{e}");
    assert!(
        !outside.join("victim.html").exists(),
        "symlink not followed"
    );
    std::fs::write(outside.join("real.html"), "real").unwrap();
    symlink(outside.join("real.html"), w.join("g.html")).unwrap();
    assert!(export(&sample(), "s-1", &w, Some("g.html")).is_err());
    assert_eq!(
        std::fs::read_to_string(outside.join("real.html")).unwrap(),
        "real"
    );
    // `.tole` itself a symlink out: the default path must not build
    // directories elsewhere.
    let w2 = ws("sym2");
    symlink(&outside, w2.join(".tole")).unwrap();
    let e = export(&sample(), "s-1", &w2, None).unwrap_err();
    assert!(e.contains("outside the workspace jail"), "{e}");
    assert!(!outside.join("exports").exists());
}

#[test]
fn unknown_extensions_and_missing_dirs_are_refused() {
    let w = ws("ext");
    for bad in ["out.txt", "out", "out.md", "out.html.exe"] {
        let e = export(&sample(), "s-1", &w, Some(bad)).unwrap_err();
        assert!(
            e.contains("unsupported extension") && e.contains(".html, .jsonl"),
            "{e}"
        );
        assert!(!w.join(bad).exists());
    }
    let e = export(&sample(), "s-1", &w, Some("nodir/x.html")).unwrap_err();
    assert!(e.contains("nodir"), "{e}");
    assert!(!w.join("nodir").exists(), "only the default dir is created");
    assert!(export(&sample(), "s-1", &w, Some("..")).is_err());
}
