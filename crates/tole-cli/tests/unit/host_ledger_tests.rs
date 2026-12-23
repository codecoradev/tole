//! The ledger of the sequential engine, byte for byte (#1078, #902). The
//! golden file was written by the code before owner notes and the parallel
//! engine existed; a discussion that uses neither must still write it.

use super::*;

const GOLDEN: &str = include_str!("../golden/discuss/sequential.jsonl");

/// Three rounds that meet every kind of record a discussion without helpers
/// writes: a small round with a timed-out call and its retry, a digested
/// round, a round whose digest is refused, a report.
#[test]
fn the_sequential_ledger_is_what_it_was_before_notes_and_the_parallel_engine() {
    let long = |w: &str| text(&format!("{w} {}", "argues at length ".repeat(90)), 200);
    let unmet = || text(r#"[{"met": false, "evidence": []}]"#, 50);
    let (_, make) = script(&[
        (
            "coder",
            vec![
                times_out(None),
                text("coder says <<<sqlite>>>", 100),
                long("coder"),
                long("coder"),
            ],
        ),
        (
            "ops",
            vec![text("ops agrees", 100), long("ops"), long("ops")],
        ),
        (
            "scribe",
            vec![good_scribe(&["hosting"]), text("not json", 300)],
        ),
        ("checker", vec![unmet(), unmet(), checker_met(1)]),
    ]);
    let (lg, dir) = log("ledger-golden");
    let d = driver(lg, make, 1_000_000);
    d.start(contract(100_000, None)).unwrap();
    assert_eq!(d.run().unwrap().gate, Gate::Report);
    let got = std::fs::read_to_string(dir.join("pick-db.jsonl")).unwrap();
    if let Some(p) = std::env::var_os("TOLE_WRITE_LEDGER_GOLDEN") {
        std::fs::write(p, &got).unwrap();
    }
    assert_eq!(got, GOLDEN);
}
