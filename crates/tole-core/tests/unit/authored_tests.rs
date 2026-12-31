use super::*;

/// An entry without a birth time never covers anything (inode reuse could
/// otherwise match a foreign file), whatever the file system says now.
#[test]
fn an_entry_without_a_birth_time_never_covers() {
    let dir = crate::test_dir::TestDir::new("authored-nobirth");
    let (f, ledger) = (dir.join("f"), Ledger::default());
    std::fs::write(&f, "x").unwrap();
    let unborn = Id {
        born: None,
        ..identity(&f).unwrap()
    };
    ledger.map().insert(f.clone(), unborn);
    assert!(!ledger.covers(&f));
    assert!(ledger.map().is_empty(), "the unusable entry is pruned");
    ledger.map().insert(f.clone(), unborn);
    #[cfg(feature = "shell-tools")]
    {
        let argv = ["rm".to_owned(), "-rf".to_owned(), f.display().to_string()];
        assert!(rm_targets(&argv, &dir, &ledger).is_none());
    }
}
