//! Tests of the offline trace replay (issue #107), moved from
//! `src/provider/replay.rs` so the crate's source stays under its size
//! guard: they use the public API only.

use serde_json::json;
use std::io::Write;
use tole_core::entry::Entry;
use tole_core::mock::MockProvider;
use tole_core::openai::{OpenAiConfig, OpenAiProvider};
use tole_core::provider::replay::*;
use tole_core::provider::{Provider, ProviderError, ProviderOutput};

const SAMPLE: &str = concat!(
    r#"{"v":1,"kind":"header","id":"s-test","storageVersion":1,"created_at":1,"cwd":""}"#,
    "\n",
    r#"{"kind":"entry","seq":1,"id":"e_1","type":"message","timestamp":1,"payload":{"role":"user","text":"Do the echo mission"}}"#,
    "\n",
    r#"{"kind":"state","seq":2,"pc":"planning","snapshot":false}"#,
    "\n",
    r#"{"kind":"entry","seq":5,"id":"intent_4","type":"intent","timestamp":2,"payload":{"input":{"command":"echo step-1"},"replay":"guarded","tool":"run_command"}}"#,
    "\n",
    r#"{"kind":"entry","seq":8,"id":"e_8","parentId":"intent_4","type":"tool_result","timestamp":3,"payload":{"ok":true,"output":{"status":0,"stderr":"","stdout":"step-1\n"}}}"#,
    "\n",
    r#"{"kind":"entry","seq":22,"id":"e_22","type":"message","timestamp":4,"payload":{"role":"assistant","text":"CHAIN-OK"}}"#,
    "\n",
);

/// Writes SAMPLE into a unique tempdir and returns (path, dir).
fn sample_file(tag: &str) -> (std::path::PathBuf, crate::test_dir::TestDir) {
    let dir = crate::test_dir::TestDir::new(&format!("tole-replay-{tag}"));
    let p = dir.join("s-test.jsonl");
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(SAMPLE.as_bytes()).unwrap();
    (p, dir)
}

fn parsed(tag: &str) -> MissionTrace {
    let (p, dir) = sample_file(tag);
    let t = MissionTrace::parse(&p, "echo_chain", "test-model").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    t
}

#[test]
fn parse_extracts_prompt_calls_and_final() {
    let (p, dir) = sample_file("parse");
    let t = MissionTrace::parse(&p, "echo_chain", "test-model").unwrap();
    assert_eq!(t.session_id, "s-test");
    assert_eq!(t.mission, "echo_chain");
    assert_eq!(t.model, "test-model");
    assert_eq!(t.prompt, "Do the echo mission");
    assert_eq!(t.recorded_calls.len(), 1);
    assert_eq!(t.recorded_calls[0].tool, "run_command");
    assert_eq!(t.recorded_calls[0].input["command"], "echo step-1");
    assert_eq!(t.recorded_calls[0].output["stdout"], "step-1\n");
    assert!(!t.recorded_calls[0].is_error);
    assert_eq!(t.recorded_final_text, "CHAIN-OK");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_rejects_trace_without_user_message() {
    let dir = crate::test_dir::TestDir::new("tole-replay-empty");
    let p = dir.join("s-bad.jsonl");
    std::fs::write(&p, "{\"kind\":\"header\",\"id\":\"s-bad\"}\n").unwrap();
    assert!(MissionTrace::parse(&p, "m", "mm").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_handles_batched_array_lines() {
    // One physical line = one commit, which JsonlStorage may write as
    // a JSON ARRAY of records (durable_metrics in run.py already
    // handles this shape — the Rust parser must too).
    let dir = crate::test_dir::TestDir::new("tole-replay-arr");
    let p = dir.join("s-arr.jsonl");
    let batched = format!(
        "[{},{}]",
        r#"{"kind":"entry","seq":1,"id":"e_1","type":"message","timestamp":1,"payload":{"role":"user","text":"array mission"}}"#,
        r#"{"kind":"state","seq":2,"pc":"planning","snapshot":false}"#,
    );
    let second = r#"{"kind":"entry","seq":22,"id":"e_22","type":"message","timestamp":4,"payload":{"role":"assistant","text":"DONE"}}"#;
    std::fs::write(&p, format!("{batched}\n{second}\n")).unwrap();
    let t = MissionTrace::parse(&p, "echo_chain", "test-model").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(t.prompt, "array mission");
    assert_eq!(t.recorded_final_text, "DONE");
}

/// Records every transcript it is handed so tests can assert the
/// synthetic wire shape the replay walker builds.
struct CaptureProvider {
    script: std::collections::VecDeque<ProviderOutput>,
    transcripts: Vec<Vec<Entry>>,
}

impl CaptureProvider {
    fn scripted(steps: Vec<ProviderOutput>) -> Self {
        Self {
            script: steps.into_iter().collect(),
            transcripts: Vec::new(),
        }
    }
}

impl Provider for CaptureProvider {
    fn complete(&mut self, transcript: &[Entry]) -> Result<ProviderOutput, ProviderError> {
        self.transcripts.push(transcript.to_vec());
        self.script
            .pop_front()
            .ok_or_else(|| ProviderError("script exhausted".into()))
    }
}

#[test]
fn synthetic_pairs_render_like_production_on_the_wire() {
    let t = parsed("wire");
    let mut provider = CaptureProvider::scripted(vec![
        ProviderOutput::ToolCall {
            tool: "run_command".into(),
            input: json!({"command": "echo step-1"}),
        },
        ProviderOutput::Final {
            text: "CHAIN-OK".into(),
        },
    ]);
    let walk = t.replay(&mut provider);
    assert!(walk.error.is_none(), "{:?}", walk.error);
    assert_eq!(walk.final_text.as_deref(), Some("CHAIN-OK"));
    assert_eq!(walk.steps, 2);
    // Last handed transcript = prefix + one synthetic intent/result pair.
    let last = provider.transcripts.last().unwrap();
    assert_eq!(last.len(), 3);
    assert_eq!(last[0].kind, "message");
    assert_eq!(last[1].kind, "intent");
    assert_eq!(last[1].payload["tool"], "run_command");
    assert_eq!(last[2].kind, "tool_result");
    assert_eq!(last[2].parent_id.as_deref(), Some(last[1].id.as_str()));
    assert_eq!(last[2].payload["output"]["stdout"], "step-1\n");
    // The rendered wire body matches what production would send for
    // the same shape (assistant tool_call + answering tool message).
    let prov = OpenAiProvider::new(OpenAiConfig::new("http://x", "m", "k"));
    let body = prov.request_body(last);
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(msgs[0]["content"], "Do the echo mission");
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["tool_calls"][0]["function"]["name"], "run_command");
    assert_eq!(
        msgs[1]["tool_calls"][0]["function"]["arguments"],
        json!({"command": "echo step-1"}).to_string()
    );
    assert_eq!(msgs[2]["role"], "tool");
    assert_eq!(msgs[2]["tool_call_id"], last[1].id.as_str());
    assert!(msgs[2]["content"].as_str().unwrap().contains("step-1"));
}

#[test]
fn realized_path_scores_perfect_and_degraded_scores_lower() {
    let t = parsed("score");
    let mut faithful = MockProvider::scripted(vec![
        ProviderOutput::ToolCall {
            tool: "run_command".into(),
            input: json!({"command": "echo step-1"}),
        },
        ProviderOutput::Final {
            text: "CHAIN-OK".into(),
        },
    ]);
    let good = t.score_candidate(&mut faithful);
    assert!((good.score - 1.0).abs() < 1e-9);
    assert!(good.final_ok);
    assert!((good.path_agreement - 1.0).abs() < 1e-9);

    // Degraded candidate: answers immediately without the recorded
    // tool path. Final still "right", path agreement zero.
    let mut lazy = MockProvider::scripted(vec![ProviderOutput::Final {
        text: "CHAIN-OK".into(),
    }]);
    let poor = t.score_candidate(&mut lazy);
    assert!((poor.path_agreement - 0.0).abs() < 1e-9);
    assert!(poor.final_ok);
    assert!(poor.score < good.score);
}

#[test]
fn divergence_is_surfaced_not_hidden() {
    let t = parsed("diverge");
    let mut wild = MockProvider::scripted(vec![ProviderOutput::ToolCall {
        tool: "write_file".into(),
        input: json!({"path": "x", "text": "y"}),
    }]);
    let s = t.score_candidate(&mut wild);
    assert!(
        s.walk.error.as_deref().unwrap().contains("path divergence"),
        "{:?}",
        s.walk.error
    );
    assert!(!s.final_ok);
    assert!((s.score - 0.0).abs() < 1e-9);
}

#[test]
fn exact_input_match_wins_over_oldest_same_tool_fallback() {
    // Two recorded run_command calls with different inputs.
    let dir = crate::test_dir::TestDir::new("tole-replay-two");
    let p = dir.join("s-two.jsonl");
    let two = concat!(
        r#"{"kind":"entry","seq":1,"id":"e_1","type":"message","timestamp":1,"payload":{"role":"user","text":"chain"}}"#,
        "\n",
        r#"{"kind":"entry","seq":5,"id":"i1","type":"intent","timestamp":2,"payload":{"input":{"command":"echo step-1"},"replay":"guarded","tool":"run_command"}}"#,
        "\n",
        r#"{"kind":"entry","seq":8,"id":"r1","parentId":"i1","type":"tool_result","timestamp":3,"payload":{"ok":true,"output":{"stdout":"step-1\n"}}}"#,
        "\n",
        r#"{"kind":"entry","seq":14,"id":"i2","type":"intent","timestamp":4,"payload":{"input":{"command":"echo step-2"},"replay":"guarded","tool":"run_command"}}"#,
        "\n",
        r#"{"kind":"entry","seq":17,"id":"r2","parentId":"i2","type":"tool_result","timestamp":5,"payload":{"ok":true,"output":{"stdout":"step-2\n"}}}"#,
        "\n",
    );
    std::fs::write(&p, two).unwrap();
    let t = MissionTrace::parse(&p, "echo_chain", "test-model").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(t.recorded_calls.len(), 2);
    // Candidate calls step-2 FIRST: the exact (tool, input) match must
    // bind it to the step-2 outcome, not the oldest step-1 one.
    let mut provider = CaptureProvider::scripted(vec![
        ProviderOutput::ToolCall {
            tool: "run_command".into(),
            input: json!({"command": "echo step-2"}),
        },
        ProviderOutput::Final {
            text: "CHAIN-OK".into(),
        },
    ]);
    let walk = t.replay(&mut provider);
    assert!(walk.error.is_none(), "{:?}", walk.error);
    let last = provider.transcripts.last().unwrap();
    // The settlement fed back for step-2 carries step-2's stdout.
    assert_eq!(last[2].payload["output"]["stdout"], "step-2\n");
}
