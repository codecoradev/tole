//! Unit tests of `session::assemble::resolve_workspace_root`.

use super::resolve_workspace_root;

#[test]
fn workspace_valid_dir_canonicalized() {
    let dir = crate::test_dir::TestDir::new("tole-ws");
    let ws = dir.to_path_buf().into_os_string().into_string().unwrap();
    let resolved = resolve_workspace_root(Some(&ws)).unwrap();
    assert_eq!(resolved, dir.canonicalize().unwrap());
}

#[test]
fn workspace_missing_dir_rejected() {
    let err = resolve_workspace_root(Some(&"/nonexistent/tole/ws".to_string()));
    assert!(err.is_err());
}

#[test]
fn workspace_file_rejected() {
    let d = crate::test_dir::TestDir::new("tole-ws-file");
    let f = d.join("file");
    std::fs::write(&f, "x").unwrap();
    let ws = f.into_os_string().into_string().unwrap();
    let err = resolve_workspace_root(Some(&ws));
    assert!(err.is_err());
}

#[test]
fn workspace_none_falls_back_to_cwd() {
    let resolved = resolve_workspace_root(None).unwrap();
    assert_eq!(resolved, std::env::current_dir().unwrap());
}
