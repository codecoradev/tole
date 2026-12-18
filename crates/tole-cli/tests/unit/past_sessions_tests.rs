use super::*;
use std::time::{Duration, SystemTime};
use tole_core::entry::{EntryType, NewEntry};
use tole_core::storage::Commit;

fn make(dir: &Path, id: &str, cwd: &str, name: Option<&str>, secs: u64, text: &str) {
    let mut s = JsonlStorage::create_named(dir, id, Some(cwd.to_string()), None, name).unwrap();
    s.commit(Commit::new().entry(NewEntry::root(
        EntryType::new(EntryType::MESSAGE),
        json!({"role": "user", "text": text}),
    )))
    .unwrap();
    drop(s);
    set_mtime(&dir.join(format!("{id}.jsonl")), secs);
}

fn set_mtime(p: &Path, secs: u64) {
    let f = std::fs::OpenOptions::new().write(true).open(p).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn ids(v: &Value) -> Vec<String> {
    v["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect()
}

fn setup(
    name: &str,
) -> (
    crate::test_dir::TestDir,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let base = crate::test_dir::TestDir::new(name);
    let ws = base.join("ws");
    let dir = ws.join(".tole/sessions");
    std::fs::create_dir_all(&dir).unwrap();
    let ws = ws.canonicalize().unwrap();
    (base, ws.clone(), ws.join(".tole/sessions"))
}

fn q(ws: &Path, dir: &Path, jailed: bool, query: &str, l: Limits) -> (u16, Value) {
    list(ws, dir, jailed, query, l, &|id| {
        (id == "s-live").then_some(true)
    })
}

#[test]
fn lists_newest_first_with_paging_metadata_only_and_live_flags() {
    let (_b, ws, dir) = setup("tole-past-shape");
    let cwd = ws.to_str().unwrap();
    make(&dir, "s-old", cwd, None, 1_000, "SECRET-PROMPT-OLD");
    make(
        &dir,
        "s-live",
        cwd,
        Some("my work"),
        3_000,
        "SECRET-PROMPT-LIVE",
    );
    make(&dir, "s-mid", cwd, None, 2_000, "SECRET-PROMPT-MID");
    let (c, v) = q(&ws, &dir, true, "", LIMITS);
    assert_eq!(c, 200);
    assert_eq!(ids(&v), ["s-live", "s-mid", "s-old"]);
    let first = &v["sessions"][0];
    assert_eq!(first["name"], "my work");
    assert_eq!(first["folder"], cwd);
    assert_eq!(first["lastActivity"], 3_000_000);
    assert_eq!(first["turns"], 1);
    assert_eq!(first["live"], true);
    assert_eq!(first["busy"], true);
    assert_eq!(v["sessions"][1]["live"], false);
    assert!(v["nextCursor"].is_null());
    let text = v.to_string();
    assert!(
        !text.contains("SECRET-PROMPT"),
        "no transcript text: {text}"
    );

    // paging by 1 follows the cursor through every session once
    let (mut got, mut cur) = (Vec::new(), String::new());
    loop {
        let (c, v) = q(&ws, &dir, true, &format!("limit=1&cursor={cur}"), LIMITS);
        assert_eq!(c, 200);
        got.extend(ids(&v));
        match v["nextCursor"].as_str() {
            Some(n) => cur = n.to_string(),
            None => break,
        }
    }
    assert_eq!(got, ["s-live", "s-mid", "s-old"]);
}

#[test]
fn equal_mtimes_page_without_loss_or_repeat() {
    let (_b, ws, dir) = setup("tole-past-ties");
    let cwd = ws.to_str().unwrap();
    for id in ["s-a", "s-b", "s-c", "s-d"] {
        make(&dir, id, cwd, None, 5_000, "x");
    }
    let (mut got, mut cur) = (Vec::new(), String::new());
    loop {
        let (_, v) = q(&ws, &dir, true, &format!("limit=3&cursor={cur}"), LIMITS);
        got.extend(ids(&v));
        match v["nextCursor"].as_str() {
            Some(n) => cur = n.to_string(),
            None => break,
        }
    }
    assert_eq!(got, ["s-a", "s-b", "s-c", "s-d"]);
}

#[test]
fn a_bad_limit_or_cursor_is_400_and_a_big_limit_is_clamped() {
    let (_b, ws, dir) = setup("tole-past-400");
    for bad in [
        "cursor=zzz",
        "cursor=12",
        "cursor=12.",
        "cursor=12.../etc",
        "cursor=12.a/b",
        "cursor=-1.s-a",
        "cursor=.s-a",
        "limit=0",
        "limit=abc",
        "limit=-1",
    ] {
        assert_eq!(q(&ws, &dir, true, bad, LIMITS).0, 400, "{bad}");
    }
    assert_eq!(q(&ws, &dir, true, "limit=999999", LIMITS).0, 200);
    assert_eq!(q(&ws, &dir, true, "cursor=1.s-ok", LIMITS).0, 200);
}

#[test]
fn sessions_of_other_folders_in_a_shared_dir_are_never_listed() {
    let (b, ws, dir) = setup("tole-past-jail");
    let outside = b.join("elsewhere");
    std::fs::create_dir_all(&outside).unwrap();
    make(&dir, "s-in", ws.to_str().unwrap(), None, 2, "x");
    make(
        &dir,
        "s-sub",
        ws.join("sub").to_str().unwrap(),
        None,
        3,
        "x",
    );
    make(
        &dir,
        "s-out",
        outside.to_str().unwrap(),
        Some("leak"),
        4,
        "x",
    );
    make(&dir, "s-none", "", None, 5, "x");
    let (_, v) = q(&ws, &dir, false, "", LIMITS);
    assert_eq!(ids(&v), ["s-sub", "s-in"], "{v}");
    assert!(!v.to_string().contains("elsewhere"));
    // in the workspace's own directory a header without a cwd is listed,
    // with the workspace as its folder
    let (_, v) = q(&ws, &dir, true, "", LIMITS);
    let none = v["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "s-none")
        .unwrap();
    assert_eq!(none["folder"], ws.to_str().unwrap());
}

#[test]
fn unreadable_oversized_and_foreign_files_are_skipped_not_fatal() {
    let (_b, ws, dir) = setup("tole-past-skip");
    let cwd = ws.to_str().unwrap();
    make(&dir, "s-good", cwd, None, 10, "x");
    std::fs::write(dir.join("s-torn.jsonl"), b"{\"v\":1,\"kind\":\"hea").unwrap();
    std::fs::write(dir.join("s-bin.jsonl"), [0xff, 0xfe, 0, 1]).unwrap();
    std::fs::write(dir.join("not a session.jsonl"), b"x").unwrap();
    std::fs::write(dir.join("notes.txt"), b"x").unwrap();
    std::fs::create_dir(dir.join("s-dir.jsonl")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", dir.join("s-link.jsonl")).unwrap();
    let (c, v) = q(&ws, &dir, true, "", LIMITS);
    assert_eq!(c, 200);
    assert_eq!(ids(&v), ["s-good"], "{v}");
    assert!(v["skipped"].as_u64().unwrap() >= 2);

    // oversized: skipped, never replayed
    let tiny = Limits {
        max_file_bytes: 10,
        ..LIMITS
    };
    let (_, v) = q(&ws, &dir, true, "", tiny);
    assert!(ids(&v).is_empty());
    // a missing directory is an empty list
    let (c, v) = q(&ws, &ws.join("nope"), true, "", LIMITS);
    assert_eq!((c, ids(&v).len()), (200, 0));
}

#[test]
fn the_scan_and_the_opens_are_bounded() {
    let (_b, ws, dir) = setup("tole-past-bounds");
    let cwd = ws.to_str().unwrap();
    for i in 0..12 {
        make(&dir, &format!("s-{i:02}"), cwd, None, 100 + i, "x");
    }
    // opens: 5 per request, but the cursor still reaches everything
    let l = Limits {
        max_opens: 5,
        ..LIMITS
    };
    let (_, v) = q(&ws, &dir, true, "limit=100", l);
    assert_eq!(ids(&v).len(), 5);
    let cur = v["nextCursor"].as_str().unwrap().to_string();
    let (_, v2) = q(&ws, &dir, true, &format!("limit=100&cursor={cur}"), l);
    assert_eq!(ids(&v2).len(), 5);
    // bytes: a budget of one file's size opens one file per request
    let one = std::fs::metadata(dir.join("s-00.jsonl")).unwrap().len();
    let l = Limits {
        max_bytes: one + 1,
        ..LIMITS
    };
    let (_, v) = q(&ws, &dir, true, "limit=100", l);
    assert_eq!(ids(&v).len(), 1);
    assert!(v["nextCursor"].is_string());
    // scan: only the first max_scan directory entries are considered
    let l = Limits {
        max_scan: 4,
        ..LIMITS
    };
    let (_, v) = q(&ws, &dir, true, "limit=100", l);
    assert!(ids(&v).len() <= 4);
    assert_eq!(v["scanTruncated"], true);
}
