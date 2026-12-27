//! `tole discuss resume --note` (#1078) on a discussion whose participants run
//! as helpers with tools (#1039), and on calls a dead host left behind.

use super::*;
use crate::delegate::{Delegator, Setup};
use crate::discuss::note;
use crate::discussion_host::{DelegateIndependent, Independent};
use tole_core::discussion_log::Reserve;

/// A host that can start helpers; each is `/bin/true`.
pub(in crate::discuss) fn helpers(root: &Path, cfg: &str) -> Arc<Delegator> {
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let setup = Setup {
        cfg: crate::config::parse(cfg, Path::new("user.toml")).unwrap(),
        data_dir: Some(data),
        thresholds: Some(tole_core::resource_guard::Thresholds {
            min_free_memory_mb: 0,
            child_memory_mb: 0,
            max_load_per_cpu: 1e9,
            min_free_disk_mb: 0,
            min_free_pids_percent: 0,
            spawn_interval_secs: 0,
            machine_max_live: 1024,
            child_nice: 0,
        }),
        ..Setup::default()
    };
    let bin = "/bin/true".into();
    let d = Delegator::for_session(bin, root.to_path_buf(), false, vec![], setup, &|_| None);
    Arc::new(d.unwrap())
}

pub(in crate::discuss) const CONFIG: &str =
    "[delegation]\ngoal_budget = 1000000\napprovals = \"owner\"\n\
    [profiles.coder]\n[profiles.ops]\n";

/// The ledger `id` of a discussion that allows a tool, not yet begun.
fn ledger(dir: &Path, work: &Path, id: &str, a: StartArgs) -> DiscussionLog {
    let c = contract(&a, work, 1, &SecretSet::default()).unwrap();
    let l = DiscussionLog::at(dir, id).unwrap();
    l.start(Contract { id: id.into(), ..c }, 1).unwrap();
    l
}

fn reserve(l: &DiscussionLog, who: &str) -> String {
    match l
        .reserve(1, &format!("participant-{who}"), 20_000, 2)
        .unwrap()
    {
        Reserve::Go(call) => call,
        Reserve::Stop(g) => panic!("{g:?}"),
    }
}

/// The last round, nobody has spoken, but a turn is already there or on its
/// way: the note is refused, and nothing is written.
#[test]
fn a_last_round_with_an_older_turn_on_its_way_takes_no_note() {
    let (dir, cfg) = (
        tmp("note-late"),
        crate::config::parse(CONFIG, Path::new("user.toml")).unwrap(),
    );
    let host = helpers(&dir, CONFIG);
    let (_, make) = factory(100, agreeable());
    let e = Env {
        delegator: Some(Arc::clone(&host)),
        ..env(&dir, &cfg, make)
    };
    let one = StartArgs {
        max_rounds: Some(1),
        ..tool_args()
    };
    let refused = |id: &str| {
        let path = dir.join(format!("{id}.jsonl"));
        let before = std::fs::read(&path).unwrap();
        for err in [
            note::plan(id, "a", &e).err(),
            note::prepare(id, "a", &e).err(),
        ] {
            let err = err.expect(id);
            assert!(err.contains("is in its last round (1 of 1)"), "{err}");
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
    };
    // Answered, then the host died before the turn was written.
    let l = ledger(&dir, &dir, "answered", one.clone());
    let call = reserve(&l, "ops");
    note::plan("answered", "a", &e).expect("nobody is at work yet");
    l.settle(&call, 50, 2).unwrap();
    refused("answered");

    // A helper was started, then the host died before its handle was written.
    let l = ledger(&dir, &dir, "started", one);
    let call = reserve(&l, "ops");
    note::plan("started", "a", &e).expect("no helper yet");
    let runner = DelegateIndependent(host);
    let key = format!("started-{call}");
    runner.start("ops", "the old text", 20_000, &key).unwrap();
    assert!(runner.find(&key).unwrap().is_some());
    refused("started");
}

/// Helpers read the background files themselves, so a round of them reserves
/// their turns and the claim-checker's call, not the excerpts.
#[test]
fn the_floor_of_helpers_leaves_out_the_excerpts_they_do_not_get() {
    let (dir, work) = (tmp("note-floor"), tmp("note-floor-work"));
    let names = ["a.md", "b.md", "c.md", "d.md"];
    for n in names {
        std::fs::write(work.join(n), "\u{e9}".repeat(12_000)).unwrap();
    }
    let cfg = crate::config::parse(CONFIG, Path::new("user.toml")).unwrap();
    let (_, make) = factory(100, agreeable());
    let e = Env {
        delegator: Some(helpers(&dir, CONFIG)),
        ..env_in(&dir, &work, &cfg, make)
    };
    let a = StartArgs {
        files: names.map(String::from).to_vec(),
        budget_tokens: 45_000,
        ..tool_args()
    };
    let floor = |id: &str, note: &str| -> u64 {
        let p = note::plan(id, note, &e).unwrap();
        let n = p.split("reserves at least ").nth(1).unwrap();
        n.split(' ').next().unwrap().parse().unwrap()
    };
    let l = ledger(&dir, &work, "tooled", a);
    let open = floor("tooled", "a");
    assert!((41_000..42_000).contains(&open), "{open}");
    // Closed with 45 000 tokens left: a round fits, so it is continued.
    l.stop(3).unwrap();
    l.close("stopped", 4).unwrap();
    assert!(floor("tooled", "a") < 42_000);
    assert_eq!(note::prepare("tooled", "a", &e).unwrap().id, "tooled-n2");
    // What a helper is asked can be more than the least: six long notes.
    for i in 0..6 {
        let l = DiscussionLog::at(&dir, "tooled-n2").unwrap();
        let _ = l.note(&format!("{i}{}", "\u{4e2d}".repeat(11_990)), 5);
    }
    let last = format!("{}{}", 4, "\u{4e2d}".repeat(11_990));
    let long = floor("tooled-n2", &last);
    assert!(long > 3 * 40_000, "{long}");
}

/// What an inline voice is asked holds its persona, so the floor does too: a
/// round that cannot be paid does not use up the one continuation.
#[test]
fn the_floor_counts_the_personas_the_turns_are_asked_with() {
    let dir = tmp("note-persona");
    std::fs::write(dir.join("long.md"), "p".repeat(20_000)).unwrap();
    let src = "[profiles.coder]\nsystem_prompt_file = \"long.md\"\n\
               [profiles.ops]\nsystem_prompt_file = \"long.md\"\n";
    let cfg = crate::config::parse(src, Path::new("user.toml")).unwrap();
    let (calls, make) = factory(100, agreeable());
    let e = Env {
        paths: (Some(&dir), None),
        ..env(&dir, &cfg, make)
    };
    let closed = |id: &str, budget: u64| {
        let l = ledger(&dir, &dir, id, args(budget));
        l.stop(3).unwrap();
        l.close("stopped", 4).unwrap();
    };
    closed("poor", 10_000);
    let err = note::prepare("poor", "a", &e).err().expect("refused");
    assert!(err.contains("has 10000 left, less than the"), "{err}");
    assert!(!dir.join("poor-n2.jsonl").exists() && calls.lock().unwrap().is_empty());

    // The floor is what the round reserves, but for what the checker reads.
    closed("rich", 100_000);
    let plan = note::plan("rich", "a", &e).unwrap();
    let floor: u64 = plan.split("reserves at least ").nth(1).unwrap()[..5]
        .parse()
        .unwrap();
    note::resume("rich", "a", &e).unwrap();
    let st = DiscussionLog::at(&dir, "rich-n2").unwrap().state().unwrap();
    let asked: u64 = st.reservations.values().map(|r| r.tokens).sum();
    assert!((floor..floor + 200).contains(&asked), "{floor} {asked}");

    // A continuation's budget is its own, not the one the chain began with.
    let spent = st.tokens_used;
    note::resume("rich-n2", "b", &e).unwrap();
    let own = 100_000 - spent;
    let plan = note::plan("rich-n3", "c", &e).unwrap();
    let want = format!("of this discussion's budget of {own} tokens are left");
    assert!(plan.contains(&want), "{plan}");
}

/// A closed discussion's notes were cleaned by the rules of their day. Today's
/// may mask more: the continuation takes them masked, and the dry run and the
/// real one say the same.
#[test]
fn a_carried_note_is_cleaned_again_with_todays_rules() {
    let (dir, cfg) = (tmp("note-carried"), config());
    let l = ledger(&dir, &dir, "old", args(100_000));
    let path = dir.join("old.jsonl");
    let raw = format!("log in with --password hunter2pass or {SECRET}");
    let line =
        serde_json::json!({"seq": 2, "t": 2, "event": "owner_note", "round": 1, "text": raw});
    let was = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{was}{line}\n")).unwrap();
    assert_eq!(
        l.state().unwrap().notes[0].text,
        raw,
        "an old ledger replays"
    );
    l.stop(3).unwrap();
    l.close("stopped", 4).unwrap();

    let (seen, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    note::plan("old", "and be quick", &e).unwrap();
    note::resume("old", "and be quick", &e).unwrap();
    assert!(!seen.lock().unwrap().is_empty());
    let new = std::fs::read_to_string(dir.join("old-n2.jsonl")).unwrap();
    assert!(
        !new.contains("hunter2pass") && !new.contains(SECRET),
        "{new}"
    );
    let st = DiscussionLog::at(&dir, "old-n2").unwrap().state().unwrap();
    assert!(st.notes[0].text.starts_with("log in with --password "));
    assert_eq!(st.notes[1].text, "and be quick");

    // The same for what a discussion that ended before its first round was told.
    let from = tole_core::discussion::Continues {
        id: "old".into(),
        outcome: Gate::Report,
        summary: raw,
    };
    let l = DiscussionLog::at(&dir, "told").unwrap();
    let c = Contract {
        id: "told".into(),
        ..st.contract.unwrap()
    };
    l.start_continuation(c, from, vec!["a".into()], 1).unwrap();
    l.stop(3).unwrap();
    l.close("stopped", 4).unwrap();
    let told = note::prepare("told", "b", &e).unwrap().id;
    let new = std::fs::read_to_string(dir.join(format!("{told}.jsonl"))).unwrap();
    assert!(new.contains("log in with --password "), "{new}");
    assert!(
        !new.contains("hunter2pass") && !new.contains(SECRET),
        "{new}"
    );
}

/// The neutralized fence marker uncovers a secret: it is masked, not refused,
/// on an open and on a closed discussion.
#[test]
fn a_secret_behind_a_fence_marker_is_masked_and_recorded() {
    let (dir, cfg) = (tmp("note-fence"), config());
    let (_, make) = factory(100, agreeable());
    let e = env(&dir, &cfg, make);
    let typed = "run it with --password <<<hunter2pass";
    let l = ledger(&dir, &dir, "fenced", args(100_000));
    for (id, file) in [("fenced", "fenced"), ("fenced", "fenced-n2")] {
        note::plan(id, typed, &e).unwrap();
        drop(note::prepare(id, typed, &e).unwrap());
        let text = std::fs::read_to_string(dir.join(format!("{file}.jsonl"))).unwrap();
        assert!(text.contains("run it with --password"), "{text}");
        assert!(
            !text.contains("hunter2pass") && !text.contains("<<<"),
            "{text}"
        );
        if file == "fenced" {
            l.stop(3).unwrap();
            l.close("stopped", 4).unwrap();
        }
    }
}
