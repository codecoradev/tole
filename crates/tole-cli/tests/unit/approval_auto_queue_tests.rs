//! #995: the claims and transitions of the queue: one winner per entry, one
//! announcement, and a grant that only the judged call can spend, once.

use super::*;

#[test]
fn an_entry_is_claimed_once_when_it_is_due() {
    let r = Rig::new(mode());
    let id = r.ask(&edit("docs/a.md"));
    r.age(&id, 590);
    assert!(r.queue.claim_due().is_empty(), "not yet");
    r.age(&id, 11);
    assert_eq!(r.queue.claim_due().len(), 1);
    assert!(r.queue.claim_due().is_empty(), "the judge runs once");
    // An entry the timer reached too late for a judge is left to the expiry.
    let late = r.ask(&edit("notes.txt"));
    r.age(&late, 880);
    assert!(r.queue.claim_due().is_empty());
    assert_eq!(r.never(&late), Some("too_late"));
}

#[test]
fn an_automatic_allow_is_spent_once_by_the_same_call_only() {
    let r = Rig::new(mode());
    let seen = r.events();
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    // Without the commit claim nothing can be applied.
    assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Lost);
    assert!(r.queue.claim_commit(&job.id));
    assert!(!r.queue.claim_commit(&job.id), "claimed once");
    let early = r.queue.decide(&job.id, false);
    assert!(matches!(early, DecisionOutcome::Deciding));
    assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Applied);
    let auto = Some(DecidedBy::Auto);
    assert_eq!(*seen.lock().unwrap(), [("approved".to_string(), auto)]);
    // A late decision of a person says who was first.
    assert!(matches!(
        r.queue.decide(&job.id, true),
        DecisionOutcome::Decided {
            transitioned: false,
            decided_by: Some(DecidedBy::Auto),
            ..
        }
    ));
    assert_eq!(r.decide(&edit("notes.txt")), Verdict::Deny, "another call");
    assert_eq!(r.decide(&input), Verdict::Allow);
    assert_eq!(r.decide(&input), Verdict::Deny, "once");
    let again = r.queue.list(None).last().unwrap().id.clone();
    assert_eq!(r.never(&again), Some("already_judged"));
}

#[cfg(unix)]
#[test]
fn a_target_that_moved_before_the_replay_voids_the_grant() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    assert!(r.queue.claim_commit(&job.id));
    r.queue.finish_auto(&job.id, Ok(()));
    let file = r.dir.join("docs/a.md");
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(r.dir.join("src.rs"), &file).unwrap();
    assert_eq!(r.decide(&input), Verdict::Deny);
    // Gone for good, also when the file is put back.
    std::fs::remove_file(&file).unwrap();
    std::fs::write(&file, "teh text\n").unwrap();
    assert_eq!(r.decide(&input), Verdict::Deny);
}

#[test]
fn the_switch_drops_waiting_judges_and_unspent_grants() {
    let r = Rig::new(mode());
    let (one, two) = (edit("docs/a.md"), edit("notes.txt"));
    let granted = claimed(&r, &one);
    assert!(r.queue.claim_commit(&granted.id));
    r.queue.finish_auto(&granted.id, Ok(()));
    let flying = claimed(&r, &two);
    assert!(r.queue.claim_commit(&flying.id));
    let waiting = r.ask(&edit("docs/guide/b.md"));
    assert!(r.queue.switch_auto_off());
    assert_eq!(r.queue.finish_auto(&flying.id, Ok(())), Finished::Lost);
    assert_eq!(r.decide(&one), Verdict::Deny, "the grant is gone");
    for id in [&flying.id, &waiting] {
        assert_eq!(r.status(id), ApprovalStatus::Pending);
        assert_eq!(r.never(id), Some("switched_off"));
    }
    // A person still decides, and their grant works.
    r.queue.decide(&flying.id, true);
    assert_eq!(r.decide(&two), Verdict::Allow);
}

/// A person, the judge and the hard expiry at the same instant: one transition,
/// one announcement, and a grant only when the entry says approved and no person's
/// deny came after the judge's allow.
#[test]
fn concurrent_deciders_have_exactly_one_winner() {
    use std::sync::atomic::AtomicUsize;
    for round in 0..60 {
        let r = Rig::new(mode());
        let seen = r.events();
        let input = edit("docs/a.md");
        let job = claimed(&r, &input);
        let start = std::sync::Barrier::new(12);
        let (wins, late) = (AtomicUsize::new(0), AtomicBool::new(false));
        std::thread::scope(|s| {
            for n in 0..12 {
                let (r, job, start, wins, late) = (&r, &job, &start, &wins, &late);
                s.spawn(move || {
                    start.wait();
                    let won = match n % 3 {
                        0 => {
                            r.queue.claim_commit(&job.id)
                                && r.queue.finish_auto(&job.id, Ok(())) == Finished::Applied
                        }
                        1 => match r.queue.decide(&job.id, n % 2 == 0) {
                            DecisionOutcome::Decided {
                                transitioned,
                                decided_by,
                                deny_marks,
                                ..
                            } => {
                                let auto = decided_by == Some(DecidedBy::Auto);
                                late.fetch_or(auto && !deny_marks.is_empty(), Ordering::SeqCst);
                                transitioned
                            }
                            _ => false,
                        },
                        // On every third round the hard expiry joins in.
                        _ if round % 3 == 0 && n == 2 => {
                            r.age(&job.id, 300);
                            r.queue.expire_due();
                            false
                        }
                        _ => {
                            r.queue.expire_due();
                            false
                        }
                    };
                    wins.fetch_add(usize::from(won), Ordering::SeqCst);
                });
            }
        });
        let expired = seen.lock().unwrap().iter().any(|e| e.0 == "expired");
        let wins = wins.load(Ordering::SeqCst) + usize::from(expired);
        assert_eq!(wins, 1, "round {round}");
        let told = seen.lock().unwrap().clone();
        assert_eq!(told.len(), 1, "announced once: {told:?}");
        let expect = if told[0].0 == "approved" && !late.load(Ordering::SeqCst) {
            Verdict::Allow
        } else {
            Verdict::Deny
        };
        assert_eq!(r.decide(&input), expect, "{told:?}");
    }
}

#[test]
fn a_clock_jump_or_a_passed_expiry_ends_denied() {
    let r = Rig::new(mode());
    let told = r.events();
    let last = || told.lock().unwrap().last().cloned();
    let expired = Some(("expired".to_string(), Some(DecidedBy::Timeout)));
    // The wall clock jumped ahead: the entry's times mean nothing.
    r.ask(&edit("docs/a.md"));
    r.queue.entries.lock().unwrap()[0].created_at_ms -= 700_000;
    assert!(r.queue.claim_due().is_empty());
    assert_eq!(last(), expired);
    // The monotonic clock alone passed the expiry (the wall clock went back).
    let id = r.ask(&edit("notes.txt"));
    r.age(&id, 901);
    let find = |id: &str| {
        let mut list = r.queue.entries.lock().unwrap();
        list.iter_mut().find(|e| e.id == id).unwrap().created_at_ms += 901_000;
    };
    find(&id);
    assert!(r.queue.claim_due().is_empty());
    assert_eq!(r.status(&id), ApprovalStatus::Expired);
    // The answer that arrives after the expiry changes nothing.
    let input = edit("docs/guide/b.md");
    let job = claimed(&r, &input);
    r.age(&job.id, 300);
    assert!(!r.queue.claim_commit(&job.id));
    assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Lost);
    assert_eq!(r.decide(&input), Verdict::Deny);
    assert_eq!(told.lock().unwrap().len(), 3);
}

/// The claim protects an entry for the grace only.
#[test]
fn an_abandoned_commit_does_not_keep_an_entry_open() {
    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    r.age(&job.id, 295);
    assert!(r.queue.claim_commit(&job.id));
    r.age(&job.id, 10);
    assert_eq!(r.queue.expire_due(), 0, "within the grace");
    {
        let mut list = r.queue.entries.lock().unwrap();
        let a = list[0].auto.as_mut().unwrap();
        a.committing = Some(Instant::now() - COMMIT_GRACE);
    }
    assert_eq!(r.queue.expire_due(), 1);
    assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Lost);
}

#[test]
fn both_caps_refuse_further_judge_calls() {
    let r = Rig::new(mode_with(|p| p.max_per_session = 1));
    assert!(claimed(&r, &edit("docs/a.md")).within_budget);
    assert!(!claimed(&r, &edit("notes.txt")).within_budget);
    let m = mode_with(|p| p.max_per_hour = 2);
    assert!(m.charge("a") && m.charge("b"));
    assert!(!m.charge("c"), "the hourly cap is across sessions");
}

#[test]
fn a_decided_entry_stays_listed_for_an_hour_and_the_list_is_bounded() {
    let r = Rig::new(mode());
    let refuse = |path: &str| {
        let job = claimed(&r, &edit(path));
        assert!(r.queue.claim_commit(&job.id));
        r.queue.finish_auto(&job.id, Err(AutoReason::Refused));
        job.id
    };
    let id = refuse("docs/a.md");
    r.age(&id, 2000);
    assert_eq!(r.status(&id), ApprovalStatus::Denied);
    let row = approval_json(&r.queue.list(None)[0]);
    assert_eq!(row["decidedBy"], "auto");
    assert_eq!(row["autoReason"], "judge_refused");
    assert!(row.get("autoResolvesAtMs").is_none());
    {
        let mut list = r.queue.entries.lock().unwrap();
        list[0].auto.as_mut().unwrap().decided = Some(Instant::now() - RETENTION);
    }
    assert!(r.queue.list(None).is_empty());
    refuse("notes.txt");
    let mut many = vec![r.queue.list(None).remove(0); MAX_RETAINED + 5];
    trim_retained(&mut many);
    assert_eq!(many.len(), MAX_RETAINED);
}

/// A person's decision in a process with auto mode says so, and a waiting
/// candidate names the time of its review.
#[test]
fn rows_say_when_and_by_what_an_entry_is_decided() {
    let r = Rig::new(mode());
    let id = r.ask(&edit("docs/a.md"));
    let row = approval_json(&r.queue.list(None)[0]);
    let created = row["createdAtMs"].as_u64().unwrap();
    assert_eq!(row["autoResolvesAtMs"], created + 600_000);
    assert_eq!(row["expiresAtMs"], created + 900_000);
    r.queue.decide(&id, false);
    let row = approval_json(&r.queue.list(None)[0]);
    assert_eq!(row["decidedBy"], "human");
    assert!(row.get("autoResolvesAtMs").is_none() && row.get("autoReason").is_none());
}

/// Without auto mode an entry, its row and its event carry nothing new, and
/// nothing is ever claimed.
#[test]
fn without_auto_mode_nothing_changes() {
    let q = ApprovalQueue::shared();
    let a = QueueApprover::new(vec![], Arc::clone(&q), "s1", PathBuf::from("/x"));
    let input = edit("docs/a.md");
    a.decide(&request(Path::new("/"), "edit_file", &input));
    let e = q.list(None).remove(0);
    assert!(e.auto.is_none());
    let row = approval_json(&e);
    let mut keys: Vec<&String> = row.as_object().unwrap().keys().collect();
    keys.sort_unstable();
    let today = "createdAtMs description expiresInSeconds id sessionId status summary tool";
    assert_eq!(keys, today.split(' ').collect::<Vec<_>>());
    let info = crate::approvals::ApprovalInfo::from(&e);
    assert_eq!((info.auto_at_ms, info.decided_by), (None, None));
    assert!(q.claim_due().is_empty());
    assert!(!q.switch_auto_off());
}

/// An automatic allow of a call that a person allowed too, under another entry, leaves
/// the person's grant: withdrawing the judge's takes nothing from them.
#[test]
fn an_automatic_allow_does_not_replace_a_persons_grant() {
    for by_switch in [false, true] {
        let r = Rig::new(mode());
        let input = edit("docs/a.md");
        let job = claimed(&r, &input);
        let twin = r.ask(&input);
        assert!(r.queue.claim_commit(&job.id));
        r.queue.decide(&twin, true);
        assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Applied);
        if by_switch {
            r.queue.switch_auto_off();
        } else {
            r.queue.revoke_auto(&job.id);
        }
        assert_eq!(r.decide(&input), Verdict::Allow, "switch: {by_switch}");
        assert_eq!(r.decide(&input), Verdict::Deny, "one grant, spent once");
    }
}

/// The other order: a person's allow takes the place of the judge's unspent grant.
#[test]
fn a_persons_allow_replaces_an_automatic_grant() {
    let r = Rig::new(mode());
    let input = edit("docs/a.md");
    let job = claimed(&r, &input);
    let twin = r.ask(&input);
    assert!(r.queue.claim_commit(&job.id));
    r.queue.finish_auto(&job.id, Ok(()));
    r.queue.decide(&twin, true);
    r.queue.revoke_auto(&job.id);
    assert_eq!(r.decide(&input), Verdict::Allow);
}

/// A row never announces a review that will not come: not after the care was tightened
/// while the judge ran, nor after a claim that outlived the grace.
#[test]
fn a_dropped_verdict_is_no_longer_announced() {
    let r = Rig::new(mode());
    let row = |r: &Rig| approval_json(&r.queue.list(None)[0]);
    let job = claimed(&r, &edit("docs/a.md"));
    assert!(r.queue.claim_commit(&job.id));
    r.queue.entries.lock().unwrap()[0]
        .auto
        .as_mut()
        .unwrap()
        .committing = Some(Instant::now() - COMMIT_GRACE);
    assert_eq!(r.queue.finish_auto(&job.id, Ok(())), Finished::Lost);
    assert_eq!(r.never(&job.id), Some("verdict_dropped"));
    assert!(row(&r).get("autoResolvesAtMs").is_none());

    let r = Rig::new(mode());
    let job = claimed(&r, &edit("docs/a.md"));
    r.care
        .narrow(crate::approvals::care::Care::AskFirst)
        .unwrap();
    assert!(r.queue.claim_due().is_empty());
    assert_eq!(r.never(&job.id), Some("switched_off"));
    assert!(row(&r).get("autoResolvesAtMs").is_none());
    assert_eq!(r.status(&job.id), ApprovalStatus::Pending);
}

/// The list keeps the newest decisions, whatever the order of the entries.
#[test]
fn the_oldest_decisions_leave_the_list_first() {
    let r = Rig::new(mode());
    let id = r.ask(&edit("docs/a.md"));
    r.queue.decide(&id, false);
    let one = r.queue.list(None).remove(0);
    let mut many: Vec<_> = (0..MAX_RETAINED as u64 + 2)
        .map(|n| {
            let mut e = one.clone();
            e.seq = n;
            // The first entries were decided last.
            let back = Duration::from_millis(n);
            e.auto.as_mut().unwrap().decided = Some(Instant::now() - back);
            e
        })
        .collect();
    many.push(r.queue.list(None).remove(0));
    many.last_mut().unwrap().status = ApprovalStatus::Pending;
    many.last_mut().unwrap().auto.as_mut().unwrap().decided = None;
    trim_retained(&mut many);
    assert_eq!(many.len(), MAX_RETAINED + 1);
    assert_eq!(
        (many[0].seq, many[MAX_RETAINED - 1].seq),
        (0, MAX_RETAINED as u64 - 1)
    );
    assert_eq!(many.last().unwrap().status, ApprovalStatus::Pending);
}
