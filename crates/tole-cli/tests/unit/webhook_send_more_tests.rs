use super::*;

#[test]
fn classification_is_a_closed_table() {
    let resp = |s, ra: Option<&str>| {
        Ok(Reply {
            status: s,
            retry_after: ra.map(str::to_string),
        })
    };
    assert_eq!(classify(&resp(200, None)), Verdict::Done);
    assert_eq!(classify(&resp(299, None)), Verdict::Done);
    assert_eq!(classify(&resp(404, None)), Verdict::Dead("http_404".into()));
    assert_eq!(classify(&resp(199, None)), Verdict::Dead("http_199".into()));
    assert_eq!(classify(&resp(301, None)), Verdict::Dead("http_301".into()));
    for s in [408, 429, 500, 502, 599] {
        assert!(
            matches!(classify(&resp(s, None)), Verdict::Retry { .. }),
            "{s}"
        );
    }
    // Retry-After: seconds only, on 429 and 503 only.
    assert_eq!(
        classify(&resp(429, Some("30"))),
        Verdict::Retry {
            code: "http_429".into(),
            retry_after: Some(30)
        }
    );
    assert_eq!(
        classify(&resp(503, Some("99999"))),
        Verdict::Retry {
            code: "http_503".into(),
            retry_after: Some(MAX_RETRY_AFTER_SECS)
        }
    );
    for ra in [
        Some("Wed, 21 Oct 2026 07:28:00 GMT"),
        Some("-5"),
        Some("x"),
        None,
    ] {
        assert_eq!(
            classify(&resp(429, ra)),
            Verdict::Retry {
                code: "http_429".into(),
                retry_after: None
            },
            "{ra:?}"
        );
    }
    assert_eq!(
        classify(&resp(500, Some("30"))),
        Verdict::Retry {
            code: "http_500".into(),
            retry_after: None
        },
        "only 429 and 503 honour it"
    );
}

/// A key resolver that must never be asked.
struct PanicKeys;

impl Keys for PanicKeys {
    fn key(&self, _: &Destination) -> Result<Vec<u8>, &'static str> {
        panic!("the key was read for a line that is not valid");
    }
}

#[test]
fn the_key_is_not_read_for_a_forged_line() {
    for (n, bad) in [
        "not json".to_string(),
        body("other", "a", NOW),
        body("g", "a", NOW).replace(r#""v":1"#, r#""v":2"#),
        body("g", "a", NOW - CRON_DEADLINE_SECS - 1),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rig::new(&format!("nokeyread{n}"));
        r.outbox()
            .append(&[Line::Enqueue {
                dest: "g".into(),
                id: "a".into(),
                at: NOW,
                deadline: NOW + CRON_DEADLINE_SECS,
                body: bad,
            }])
            .unwrap();
        let s = drain_pass(
            &r.outbox(),
            &dests(&["g"]),
            &r.fake,
            &PanicKeys,
            &|| r.clock.get(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(s.dead, 1, "case {n}");
    }
}

#[test]
fn a_forged_attempt_count_cannot_overflow_or_reset_the_backoff() {
    let r = Rig::new("n-max");
    r.enqueue("g", "a");
    r.outbox()
        .append(&[Line::Attempt {
            dest: "g".into(),
            id: "a".into(),
            n: u32::MAX,
            at: NOW,
            outcome: "x".into(),
            next_at: 0,
        }])
        .unwrap();
    r.fake.will(status(500));
    // Does not panic; the count stays at the maximum instead of wrapping.
    let s = r.pass(&dests(&["g"]), Some(KEY));
    assert_eq!(s.retried, 1);
    assert_eq!(r.fold().get("g", "a").unwrap().attempts, u32::MAX);
}

#[test]
fn a_result_and_its_terminal_line_are_adjacent() {
    // One write: no other drainer can see the event unleased and due between
    // the attempt and the done line.
    let r = Rig::new("adjacent");
    r.enqueue("g", "a");
    r.fake.will(status(200));
    r.pass(&dests(&["g"]), Some(KEY));
    let text = String::from_utf8(r.outbox().read_all().unwrap()).unwrap();
    let kinds: Vec<&str> = text
        .lines()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            match v["k"].as_str().unwrap() {
                "enqueue" => "enqueue",
                "lease" => "lease",
                "attempt" => "attempt",
                "done" => "done",
                _ => "other",
            }
        })
        .collect();
    assert_eq!(kinds, ["enqueue", "lease", "attempt", "done"]);
}

/// A poster that plays the second drainer: while the send is in flight it
/// tries to lease the same event.
struct RacingPoster<'a> {
    outbox: Outbox,
    leased_meanwhile: &'a Cell<usize>,
}

impl Poster for RacingPoster<'_> {
    fn post(&self, _: &Request<'_>) -> Result<Reply, PostError> {
        let l = self.outbox.lease_due(NOW, &|_| Some(15), 10).unwrap();
        self.leased_meanwhile.set(l.leased.len());
        status(200)
    }
}

#[test]
fn a_second_drainer_cannot_lease_an_event_while_it_is_being_sent() {
    let r = Rig::new("race");
    r.enqueue("g", "a");
    let seen = Cell::new(99);
    let p = RacingPoster {
        outbox: r.outbox(),
        leased_meanwhile: &seen,
    };
    let s = drain_pass(
        &r.outbox(),
        &dests(&["g"]),
        &p,
        &FixedKey(Some(KEY)),
        &|| NOW,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(s.sent, 1);
    assert_eq!(seen.get(), 0, "the lease holds during the send");
    // And once done, it is not due again.
    assert!(r
        .outbox()
        .lease_due(NOW + 1, &|_| Some(15), 10)
        .unwrap()
        .leased
        .is_empty());
}

#[test]
fn a_send_that_could_outlive_its_lease_is_not_started() {
    let r = Rig::new("lease-margin");
    r.enqueue("g", "a");
    // Leased at NOW with 15 s (10 s timeout + 5); by NOW+6 a 10 s send would
    // end past the lease.
    let t = Cell::new(NOW);
    let calls = Cell::new(0);
    let clock = || {
        calls.set(calls.get() + 1);
        // The first read leases; the next reads are "later".
        if calls.get() == 1 {
            NOW
        } else {
            t.get() + 6
        }
    };
    let s = drain_pass(
        &r.outbox(),
        &dests(&["g"]),
        &r.fake,
        &FixedKey(Some(KEY)),
        &clock,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(s, PassStats::default());
    assert!(r.fake.seen.borrow().is_empty());
}

#[test]
fn debug_of_a_reply_shows_no_receiver_text() {
    let reply = Reply {
        status: 429,
        retry_after: Some("RECEIVER-TEXT".into()),
    };
    assert!(!format!("{reply:?}").contains("RECEIVER-TEXT"));
}
