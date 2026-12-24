//! Unit tests of `serve_support::images`, moved out of the module unchanged (size guard).

use super::*;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89,
];

use crate::test_dir::TestDir;
fn tmp(tag: &str) -> TestDir {
    TestDir::new(&format!("tole-serve-img-{tag}"))
}

fn store(root: &Path, per_session: u64, total: u64) -> UploadStore {
    UploadStore::new(root.join("serve"), Quotas { per_session, total })
}

#[test]
fn store_sniffs_dedupes_and_lookup_is_session_scoped() {
    let d = tmp("store");
    let s = store(&d, 1 << 20, 1 << 20);
    let r = s.store("s1", PNG).unwrap();
    assert_eq!(r.mime, "image/png");
    assert_eq!(r.fnv1a64, fnv1a64(PNG));
    assert_eq!(upload_json(&r)["id"], json!(r.fnv1a64));
    assert!(
        upload_json(&r).get("path").is_none(),
        "no server path leaks"
    );
    // Same bytes again: the same reference, no second file.
    assert_eq!(s.store("s1", PNG).unwrap(), r);
    assert_eq!(std::fs::read_dir(d.join("serve/s1")).unwrap().count(), 1);
    assert_eq!(s.lookup("s1", &r.fnv1a64).unwrap(), r);
    assert_eq!(s.lookup("s2", &r.fnv1a64).unwrap_err().status(), 404);
    assert_eq!(s.lookup("s1", "../../etc").unwrap_err().status(), 400);
    assert_eq!(s.store("../x", PNG).unwrap_err().status(), 400);
    let _ = std::fs::remove_dir_all(d);
}
