//! Image references: the jail, the type and size checks, the inline spill and
//! the changed-file report (moved out of `src/provider/image.rs` so the crate's
//! source only goes down, #1251).

#[path = "support/test_dir.rs"]
mod test_dir;
use base64::{engine::general_purpose::STANDARD, Engine};
use test_dir::TestDir;
use tole_core::image::{data_url, resolve, ImageRef, MAX_IMAGE_BYTES};

// 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89,
];

fn tmp(name: &str) -> TestDir {
    TestDir::new(&format!("tole-image-{name}"))
}

#[test]
fn resolves_a_jailed_path_and_roundtrips_to_a_data_url() {
    let ws = tmp("ok");
    std::fs::write(ws.join("a.png"), PNG).unwrap();
    let r = resolve("a.png", &[ws.to_path_buf()], None).unwrap();
    assert_eq!(r.mime, "image/png");
    assert_eq!(r.bytes, PNG.len() as u64);
    assert_eq!(ImageRef::from_value(&r.to_value()), Some(r.clone()));
    let url = data_url(&r, &[ws.to_path_buf()]).unwrap();
    assert!(url.starts_with("data:image/png;base64,"), "{url}");
}

#[test]
fn refuses_a_path_outside_the_jail() {
    let ws = tmp("jail");
    let outside = tmp("jail-out");
    std::fs::write(outside.join("x.png"), PNG).unwrap();
    let e = resolve(
        outside.join("x.png").to_str().unwrap(),
        &[ws.to_path_buf()],
        None,
    )
    .unwrap_err();
    assert!(e.0.contains("outside the workspace jail"), "{e}");
    // `..` escape and a symlink escape are both caught by canonicalize.
    let e = resolve("../x.png", &[ws.to_path_buf()], None).unwrap_err();
    assert!(e.0.contains("outside") || e.0.contains("No such"), "{e}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("x.png"), ws.join("l.png")).unwrap();
        let e = resolve("l.png", &[ws.to_path_buf()], None).unwrap_err();
        assert!(e.0.contains("outside the workspace jail"), "{e}");
    }
}

#[test]
fn refuses_non_images_and_oversize() {
    let ws = tmp("bad");
    std::fs::write(ws.join("t.png"), b"just text").unwrap();
    let e = resolve("t.png", &[ws.to_path_buf()], None).unwrap_err();
    assert!(e.0.contains("not a png/jpeg/gif/webp"), "{e}");
    let big = vec![0u8; MAX_IMAGE_BYTES as usize + 1];
    std::fs::write(ws.join("b.png"), big).unwrap();
    assert!(resolve("b.png", &[ws.to_path_buf()], None)
        .unwrap_err()
        .0
        .contains("cap"));
}

#[test]
fn inline_data_url_is_spilled_and_referenced() {
    let ws = tmp("inl");
    let spill = ws.join("spill");
    let spec = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
    let r = resolve(&spec, &[], Some(&spill)).unwrap();
    assert!(r
        .path
        .starts_with(spill.canonicalize().unwrap().to_str().unwrap()));
    assert!(data_url(&r, std::slice::from_ref(&spill))
        .unwrap()
        .starts_with("data:image/png"));
    assert!(resolve(&spec, &[], None).is_err(), "no spill dir → refused");
    assert!(resolve("data:image/png;base64,!!!", &[], Some(&spill)).is_err());
}

#[test]
fn a_swapped_file_is_reported_not_sent() {
    let ws = tmp("swap");
    std::fs::write(ws.join("a.png"), PNG).unwrap();
    let r = resolve("a.png", &[ws.to_path_buf()], None).unwrap();
    let mut other = PNG.to_vec();
    other.push(0);
    std::fs::write(ws.join("a.png"), other).unwrap();
    assert!(data_url(&r, &[ws.to_path_buf()])
        .unwrap_err()
        .0
        .contains("changed"));
}
