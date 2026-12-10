use indexmap::IndexMap;

use super::{Event, RunDocument, RunEntry, Status, WorkflowOf};
use crate::run::harness::Verdict;

fn answered() -> RunEntry {
    RunEntry {
        label: "1.branch".to_string(),
        round: 1,
        result: Some(Verdict::Pass),
        report: Some("done".to_string()),
        harness: "claude-code",
        model: Some("sonnet".to_string()),
        session_id: Some("107866d3".to_string()),
        duration_ms: 3195,
        cost_usd: Some(0.0132611),
    }
}

fn unanswered() -> RunEntry {
    RunEntry {
        label: "2.implement".to_string(),
        round: 1,
        result: None,
        report: None,
        harness: "claude-code",
        model: None,
        session_id: None,
        duration_ms: 812,
        cost_usd: None,
    }
}

#[test]
fn the_run_document_holds_its_keys_in_order() {
    let inputs: IndexMap<String, String> = [
        ("change".to_string(), "add-foo".to_string()),
        ("commit".to_string(), "yes".to_string()),
    ]
    .into_iter()
    .collect();
    let runs = [answered(), unanswered()];
    let doc = RunDocument {
        workflow: WorkflowOf {
            name: "agents",
            file: "/h/workflows/agents.yaml",
            uses: Some("acme/tools/agents@v1"),
        },
        commit: Some("41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790"),
        inputs: &inputs,
        status: Status::Failed,
        error: Some("2.implement returned no result"),
        runs: &runs,
    };
    assert_eq!(
        serde_json::to_string(&doc).unwrap(),
        concat!(
            r#"{"workflow":{"name":"agents","file":"/h/workflows/agents.yaml","uses":"acme/tools/agents@v1"},"#,
            r#""commit":"41d0a7c9e25b8f1364a0d7e9b2c5f8a1d3e6b790","inputs":{"change":"add-foo","commit":"yes"},"#,
            r#""status":"failed","error":"2.implement returned no result","runs":["#,
            r#"{"label":"1.branch","round":1,"result":"pass","report":"done","harness":"claude-code","model":"sonnet","session_id":"107866d3","duration_ms":3195,"cost_usd":0.0132611},"#,
            r#"{"label":"2.implement","round":1,"result":null,"report":null,"harness":"claude-code","model":null,"session_id":null,"duration_ms":812,"cost_usd":null}]}"#,
        )
    );
    assert!(doc.text().ends_with("}\n"));
}

#[test]
fn a_document_with_no_commit_no_uses_and_no_error_writes_null() {
    let inputs = IndexMap::new();
    let doc = RunDocument {
        workflow: WorkflowOf {
            name: "w",
            file: "/h/workflows/w.yaml",
            uses: None,
        },
        commit: None,
        inputs: &inputs,
        status: Status::Succeeded,
        error: None,
        runs: &[],
    };
    assert_eq!(
        serde_json::to_string(&doc).unwrap(),
        r#"{"workflow":{"name":"w","file":"/h/workflows/w.yaml","uses":null},"commit":null,"inputs":{},"status":"succeeded","error":null,"runs":[]}"#
    );
}

#[test]
fn each_event_is_one_line_with_event_first() {
    let entry = answered();
    assert_eq!(
        Event::Step {
            index: 2,
            label: "3.review",
            round: 2
        }
        .line(),
        "{\"event\":\"step\",\"index\":2,\"label\":\"3.review\",\"round\":2}\n"
    );
    assert_eq!(
        Event::Call {
            label: "1.branch",
            round: 1,
            model: Some("sonnet")
        }
        .line(),
        "{\"event\":\"call\",\"label\":\"1.branch\",\"round\":1,\"model\":\"sonnet\"}\n"
    );
    assert_eq!(
        Event::Call {
            label: "1.branch",
            round: 1,
            model: None
        }
        .line(),
        "{\"event\":\"call\",\"label\":\"1.branch\",\"round\":1,\"model\":null}\n"
    );
    assert_eq!(
        Event::Report(&entry).line(),
        concat!(
            r#"{"event":"report","label":"1.branch","round":1,"result":"pass","report":"done","harness":"claude-code","#,
            r#""model":"sonnet","session_id":"107866d3","duration_ms":3195,"cost_usd":0.0132611}"#,
            "\n"
        )
    );
    assert_eq!(
        Event::End {
            status: Status::Blocked,
            error: Some("a: b\n\nc: d")
        }
        .line(),
        "{\"event\":\"end\",\"status\":\"blocked\",\"error\":\"a: b\\n\\nc: d\"}\n"
    );
    assert_eq!(
        Event::End {
            status: Status::Succeeded,
            error: None
        }
        .line(),
        "{\"event\":\"end\",\"status\":\"succeeded\",\"error\":null}\n"
    );
}

#[test]
fn a_status_writes_its_name() {
    for s in [Status::Succeeded, Status::Blocked, Status::Failed] {
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            format!("\"{}\"", s.as_str())
        );
    }
}
