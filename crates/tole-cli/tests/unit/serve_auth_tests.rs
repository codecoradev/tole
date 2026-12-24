use super::*;

fn ip(n: u8) -> IpAddr {
    IpAddr::from([10, 0, 0, n])
}

fn basic_header(user: &str, pass: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{pass}")))
}

fn basic_auth(token: Option<&str>) -> Authenticator {
    let hash = PasswordHash::create(b"correct horse", MIN_ITERATIONS).unwrap();
    let creds = BasicCredentials::new("owner", PasswordHash::parse(&hash).unwrap()).unwrap();
    Authenticator::new(token.map(str::to_string), Some(creds))
}

#[test]
fn only_a_verified_header_is_remembered_and_the_memory_is_bounded() {
    let a = basic_auth(None);
    let bad = basic_header("owner", "wrong password");
    assert!(!a.check(Some(&bad)));
    assert_eq!(a.lock_verified().len(), 0, "a failure is never remembered");
    let good = basic_header("owner", "correct horse");
    assert!(a.check(Some(&good)));
    assert!(a.check(Some(&good)));
    assert_eq!(a.lock_verified().len(), 1);
    for n in 0..VERIFIED_MAX + 5 {
        a.lock_verified()
            .insert([n as u8; 32], Instant::now() + VERIFIED_TTL);
    }
    // A new valid header (another spelling of the scheme) inserts into a
    // full memory, which is cleared first.
    let other = good.replacen("Basic", "bAsIc", 1);
    assert!(a.check(Some(&other)));
    assert!(a.lock_verified().len() <= VERIFIED_MAX);
}

#[test]
fn resolving_the_credentials_never_echoes_the_hash() {
    let hash = PasswordHash::create(b"correct horse", MIN_ITERATIONS).unwrap();
    let dir = crate::test_dir::TestDir::new("tole-basic-resolve");
    let file = dir.join("hash");
    std::fs::write(&file, format!("{hash}\n")).unwrap();
    let s = |v: &str| Some(v.to_string());
    let ok = resolve_basic(s("owner"), Some(&file), None, None).unwrap();
    assert!(ok.verify(b"owner:correct horse"));
    assert!(!ok.verify(b"owner:wrong horse!"));
    assert_eq!(
        tole_core::secrets::process_secrets().redact(&format!("h={hash}")),
        "h=«TOLE_SERVE_BASIC_HASH»",
        "the hash is a secret held by role"
    );
    // Env carries it too; the file wins; the flag user wins over the env.
    assert!(resolve_basic(None, None, s("owner"), s(&hash)).is_ok());
    let e = resolve_basic(None, None, None, s(&hash)).err().unwrap();
    assert!(e.contains("needs a user"), "{e}");
    let e = resolve_basic(s("owner"), None, None, None).err().unwrap();
    assert!(e.contains("needs a password hash"), "{e}");
    let junk = "$pbkdf2-sha256$i=10000$not-a-real-hash-0742$x";
    let e = resolve_basic(s("owner"), None, None, s(junk))
        .err()
        .unwrap();
    assert!(e.contains("malformed") && !e.contains(junk), "{e}");
    let e = resolve_basic(s("owner"), Some(&dir.join("missing")), None, None)
        .err()
        .unwrap();
    assert!(e.contains("does not exist"), "{e}");
}

#[test]
fn the_limiter_refuses_after_the_cap_and_recovers_after_the_window() {
    let l = AuthLimiter::new();
    let t0 = 1_000;
    for _ in 0..MAX_AUTH_FAILURES - 1 {
        l.record_failure_at(ip(1), t0);
    }
    assert!(!l.is_limited_at(ip(1), t0), "one below the cap");
    l.record_failure_at(ip(1), t0);
    assert!(l.is_limited_at(ip(1), t0));
    assert!(
        l.is_limited_at(ip(1), t0 + AUTH_WINDOW_SECS),
        "still inside"
    );
    assert!(
        !l.is_limited_at(ip(1), t0 + AUTH_WINDOW_SECS + 1),
        "window rolled over"
    );
    // Other IPs are unaffected.
    assert!(!l.is_limited_at(ip(2), t0));
    // A new failure after the window starts a fresh count.
    l.record_failure_at(ip(1), t0 + AUTH_WINDOW_SECS + 5);
    assert!(!l.is_limited_at(ip(1), t0 + AUTH_WINDOW_SECS + 5));
}

#[test]
fn stale_entries_are_swept_so_memory_stays_bounded() {
    let l = AuthLimiter::new();
    for n in 0..50u8 {
        l.record_failure_at(ip(n), 0);
    }
    assert_eq!(l.tracked(), 50);
    l.record_failure_at(ip(200), AUTH_WINDOW_SECS * 4 + 1);
    assert_eq!(l.tracked(), 1, "expired windows are dropped");
}
