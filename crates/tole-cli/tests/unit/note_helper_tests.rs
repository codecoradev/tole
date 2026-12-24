//! `tole discuss resume --note` (#1078) on a discussion whose participants run
//! as helpers with tools (#1039), and on calls a dead host left behind.

use super::*;
use crate::delegate::{Delegator, Setup};
use crate::discuss::note;
use crate::discussion_host::{DelegateIndependent, Independent};
use tole_core::discussion_log::Reserve;

/// A host that can start helpers; each is `/bin/true`.
fn helpers(root: &Path, cfg: &str) -> Arc<Delegator> {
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

const CONFIG: &str = "[delegation]\ngoal_budget = 1000000\napprovals = \"owner\"\n\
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
