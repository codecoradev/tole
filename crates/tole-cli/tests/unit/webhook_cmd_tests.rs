use super::*;
use crate::webhook_out::probe::Probed;

fn p(outcome: Outcome) -> Probed {
    Probed {
        id: "test:0123456789abcdef".into(),
        outcome,
    }
}

#[test]
fn the_report_says_what_happened_and_nothing_else() {
    let r = report("gateway", &p(Outcome::Status(204)));
    assert!(
        r.contains("delivered, HTTP 204") && r.contains("test:0123456789abcdef"),
        "{r}"
    );
    let r = report("gateway", &p(Outcome::Status(403)));
    assert!(r.contains("HTTP 403, not 2xx"), "{r}");
    let r = report("gateway", &p(Outcome::Failed("timeout")));
    assert!(r.contains("not delivered: timeout"), "{r}");
    for line in [
        report("gateway", &p(Outcome::Status(200))),
        report("gateway", &p(Outcome::Failed("dns"))),
    ] {
        assert!(
            !line.contains("http://") && !line.contains("https://"),
            "{line}"
        );
    }
}

#[test]
fn a_typed_name_cannot_inject_control_characters_into_an_error() {
    assert_eq!(printable("a\nb\u{1b}[2Jc"), "a?b?[2Jc");
    assert_eq!(printable(&"x".repeat(100)).len(), 40);
}
