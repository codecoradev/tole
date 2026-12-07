//! The serve image upload store (#558): quotas, refused uploads and the
//! recorded-image read (moved out of `src/serve_support/images.rs` so the
//! crate's source only goes down, #1251).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tole_cli::serve_images::{
    read_recorded, Quotas, UploadStore, DEFAULT_SESSION_QUOTA, DEFAULT_TOTAL_QUOTA,
    SESSION_QUOTA_ENV, TOTAL_QUOTA_ENV,
};
use tole_core::entry::{EntryType, NewEntry};
use tole_core::image::ImageRef;
use tole_core::storage::{Commit, JsonlStorage, Storage};

mod common;
use common::TestDir;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89,
];

fn tmp(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-serve-img-{tag}"))
}

fn store(root: &Path, per_session: u64, total: u64) -> UploadStore {
    UploadStore::new(root.join("serve"), Quotas { per_session, total })
}

#[test]
fn quotas_parse_bytes_and_fall_back_to_the_defaults() {
    let q = Quotas::from_values(None, None);
    assert_eq!(q.per_session, DEFAULT_SESSION_QUOTA);
    assert_eq!(q.total, DEFAULT_TOTAL_QUOTA);
    let q = Quotas::from_values(Some(" 100 "), Some("junk"));
    assert_eq!(q.per_session, 100);
    assert_eq!(q.total, DEFAULT_TOTAL_QUOTA);
}

#[test]
fn store_refuses_non_images_empty_and_over_quota() {
    let d = tmp("refuse");
    let s = store(&d, PNG.len() as u64 + 10, 3 * PNG.len() as u64);
    assert_eq!(s.store("s1", b"plain text").unwrap_err().status(), 415);
    assert_eq!(s.store("s1", b"").unwrap_err().status(), 400);
    s.store("s1", PNG).unwrap();
    let mut other = PNG.to_vec();
    other.extend_from_slice(b"more");
    let e = s.store("s1", &other).unwrap_err();
    assert_eq!(e.status(), 507, "{e:?}");
    assert!(e.message().contains(SESSION_QUOTA_ENV), "{e:?}");
    s.store("s2", &other).unwrap();
    let e = s.store("s3", &other).unwrap_err();
    assert_eq!(e.status(), 507, "{e:?}");
    assert!(e.message().contains(TOTAL_QUOTA_ENV), "{e:?}");
    // No temp file is left behind by a refused upload.
    assert!(std::fs::read_dir(d.join("serve/s1"))
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with('.')));
    let _ = std::fs::remove_dir_all(d);
}

fn log_with(dir: &Path, refs: &[ImageRef]) -> PathBuf {
    let mut st = JsonlStorage::create(dir, "s", None).unwrap();
    let images: Vec<Value> = refs.iter().map(ImageRef::to_value).collect();
    st.commit(Commit::new().entry(NewEntry::root(
        EntryType::new(EntryType::MESSAGE),
        json!({"role": "user", "text": "look", "images": images}),
    )))
    .unwrap();
    dir.join("s.jsonl")
}

#[test]
fn read_serves_only_recorded_images_and_reports_mismatches() {
    let d = tmp("read");
    let s = store(&d, 1 << 20, 1 << 20);
    let r = s.store("s1", PNG).unwrap();
    let roots = vec![d.join("serve")];
    let log = log_with(&d, std::slice::from_ref(&r));
    let (mime, data) = read_recorded(&log, &r.fnv1a64, &roots).unwrap();
    assert_eq!((mime.as_str(), data.as_slice()), ("image/png", PNG));
    // Uploaded but not recorded, or a junk hash: 404.
    let mut other = PNG.to_vec();
    other.push(1);
    let unrecorded = s.store("s1", &other).unwrap();
    assert_eq!(
        read_recorded(&log, &unrecorded.fnv1a64, &roots)
            .unwrap_err()
            .status(),
        404
    );
    assert_eq!(
        read_recorded(&log, "../x", &roots).unwrap_err().status(),
        404
    );
    // Outside the jail: 403, never served.
    assert_eq!(
        read_recorded(&log, &r.fnv1a64, &[d.join("elsewhere")])
            .unwrap_err()
            .status(),
        403
    );
    // Swapped bytes: 409.
    std::fs::write(&r.path, &other).unwrap();
    let e = read_recorded(&log, &r.fnv1a64, &roots).unwrap_err();
    assert_eq!(e.status(), 409, "{e:?}");
    assert!(e.message().contains("changed"), "{e:?}");
    // Gone: 404.
    std::fs::remove_file(&r.path).unwrap();
    assert_eq!(
        read_recorded(&log, &r.fnv1a64, &roots)
            .unwrap_err()
            .status(),
        404
    );
    let _ = std::fs::remove_dir_all(d);
}
