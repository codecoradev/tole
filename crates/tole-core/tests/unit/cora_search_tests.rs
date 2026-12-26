//! Unit tests of `integrations::cora_search`, moved out of the module unchanged
//! (size guard).

use super::*;

#[test]
fn classified_readonly() {
    let t = CoraSearchTool::new();
    assert_eq!(t.risk(), Risk::ReadOnly);
}

#[test]
fn rejects_empty_query() {
    let t = CoraSearchTool::new();
    let err = t.execute(json!({"query": "   "})).unwrap_err();
    assert!(err.contains("empty"));
}

#[test]
fn rejects_missing_query_field() {
    let t = CoraSearchTool::new();
    assert!(t.execute(json!({"q": "x"})).is_err());
}

#[cfg(unix)] // `sleep`/`true` fixtures are unix-only (CodeCora scan 2026-09-18)
mod timeout_tests {
    use super::super::*;

    #[test]
    fn subprocess_is_killed_on_timeout() {
        // `sleep 30` would outlive the 150ms budget; the wrapper must kill
        // it and return an error instead of hanging the turn loop.
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let start = std::time::Instant::now();
        let res = run_with_timeout(&mut cmd, Duration::from_millis(150));
        assert!(res.is_err(), "expected timeout error");
        assert!(res.unwrap_err().contains("timed out"));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "kill took too long"
        );
    }

    #[test]
    fn fast_subcommand_completes_normally() {
        let mut cmd = Command::new("true");
        let res = run_with_timeout(&mut cmd, Duration::from_secs(5));
        assert!(res.is_ok());
        assert!(res.unwrap().status.success());
    }
}
