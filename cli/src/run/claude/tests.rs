use super::{SCHEMA, answer_of, args_of};
use crate::run::harness::{Answer, Outcome, Verdict};

const PASS: &str = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":3195,"result":"done","session_id":"107866d3-aaaa","total_cost_usd":0.0132611,"structured_output":{"result":"pass","report":"probe one"}}"#;

fn outcome(code: Option<i32>, stdout: &str, stderr: &str) -> Outcome {
    answer_of(code, stdout.as_bytes(), stderr.as_bytes()).outcome
}

#[test]
fn the_arguments_are_the_schema_and_the_model_when_one_is_named() {
    assert_eq!(
        args_of(None),
        ["-p", "--output-format", "json", "--json-schema", SCHEMA]
    );
    assert_eq!(
        args_of(Some("opus")),
        [
            "-p",
            "--output-format",
            "json",
            "--json-schema",
            SCHEMA,
            "--model",
            "opus"
        ]
    );
    assert_eq!(
        SCHEMA,
        r#"{"type":"object","properties":{"result":{"type":"string","enum":["pass","fail","blocked"]},"report":{"type":"string"}},"required":["result","report"]}"#
    );
    let parsed: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    assert!(parsed.is_object());
}

#[test]
fn exit_0_with_a_structured_output_gives_its_result_report_session_and_cost() {
    assert_eq!(
        answer_of(Some(0), PASS.as_bytes(), b""),
        Answer {
            outcome: Outcome::Answered {
                verdict: Verdict::Pass,
                report: "probe one".to_string()
            },
            session_id: Some("107866d3-aaaa".to_string()),
            cost_usd: Some(0.0132611),
        }
    );
    for (result, verdict) in [("fail", Verdict::Fail), ("blocked", Verdict::Blocked)] {
        let stdout = format!(
            r#"{{"is_error":false,"structured_output":{{"result":"{result}","report":"r"}}}}"#
        );
        assert_eq!(
            outcome(Some(0), &stdout, ""),
            Outcome::Answered {
                verdict,
                report: "r".to_string()
            }
        );
    }
    // A trailing newline and extra keys change nothing; an empty report is a report.
    assert_eq!(
        outcome(
            Some(0),
            "{\"structured_output\":{\"result\":\"pass\",\"report\":\"\",\"x\":1}}\n",
            "a warning"
        ),
        Outcome::Answered {
            verdict: Verdict::Pass,
            report: String::new()
        }
    );
}

#[test]
fn exit_0_with_stdout_that_is_not_a_json_object_gives_no_result() {
    for stdout in ["", "not json", "[1,2]", "\"pass\"", "null", "{"] {
        let a = answer_of(Some(0), stdout.as_bytes(), b"");
        assert_eq!(a.outcome, Outcome::NoResult, "{stdout}");
        assert_eq!((a.session_id, a.cost_usd), (None, None));
    }
}

#[test]
fn exit_0_with_is_error_true_gives_no_result() {
    let stdout = r#"{"is_error":true,"session_id":"s","total_cost_usd":0.5,"structured_output":{"result":"pass","report":"r"}}"#;
    assert_eq!(
        answer_of(Some(0), stdout.as_bytes(), b""),
        Answer {
            outcome: Outcome::NoResult,
            session_id: Some("s".to_string()),
            cost_usd: Some(0.5),
        }
    );
}

#[test]
fn exit_0_with_no_valid_structured_output_gives_no_result() {
    for stdout in [
        r#"{"is_error":false,"result":"I decline"}"#,
        r#"{"structured_output":null}"#,
        r#"{"structured_output":"pass"}"#,
        r#"{"structured_output":{"result":"passed","report":"r"}}"#,
        r#"{"structured_output":{"result":"PASS","report":"r"}}"#,
        r#"{"structured_output":{"result":"pass"}}"#,
        r#"{"structured_output":{"result":"pass","report":3}}"#,
        r#"{"structured_output":{"report":"r"}}"#,
    ] {
        assert_eq!(outcome(Some(0), stdout, ""), Outcome::NoResult, "{stdout}");
    }
}

#[test]
fn a_non_zero_exit_is_a_throw_with_the_first_stderr_line() {
    // An unknown model: stdout still a JSON object, with no structured output.
    let stdout = r#"{"type":"result","is_error":true,"session_id":"abc","total_cost_usd":0}"#;
    let stderr = "\n  \n[claude-code:unrecognized_model] {\"model\":\"not-a-model-xyz\",\"query_source\":\"sdk\"}  \nmore\n";
    assert_eq!(
        answer_of(Some(1), stdout.as_bytes(), stderr.as_bytes()),
        Answer {
            outcome: Outcome::Threw(
                "claude exited 1: [claude-code:unrecognized_model] {\"model\":\"not-a-model-xyz\",\"query_source\":\"sdk\"}"
                    .to_string()
            ),
            session_id: Some("abc".to_string()),
            cost_usd: Some(0.0),
        }
    );
    // A schema that is not JSON: stdout empty.
    assert_eq!(
        outcome(
            Some(1),
            "",
            "Error: --json-schema is not valid JSON: Unexpected token\n"
        ),
        Outcome::Threw(
            "claude exited 1: Error: --json-schema is not valid JSON: Unexpected token".to_string()
        )
    );
    // Stderr wins over stdout's result, and a structured output is not read.
    assert_eq!(
        outcome(Some(2), PASS, "boom\r\n"),
        Outcome::Threw("claude exited 2: boom".to_string())
    );
}

#[test]
fn a_non_zero_exit_with_no_stderr_line_takes_the_first_line_of_stdouts_result() {
    let stdout = r#"{"type":"result","is_error":true,"result":"Not logged in · Please run /login\nsecond line","session_id":"s"}"#;
    assert_eq!(
        answer_of(Some(1), stdout.as_bytes(), b"  \n"),
        Answer {
            outcome: Outcome::Threw(
                "claude exited 1: Not logged in · Please run /login".to_string()
            ),
            session_id: Some("s".to_string()),
            cost_usd: None,
        }
    );
    for stdout in [
        r#"{"result":""}"#,
        r#"{"result":3}"#,
        r#"{"is_error":true}"#,
        "not json",
        "",
    ] {
        assert_eq!(
            outcome(Some(127), stdout, ""),
            Outcome::Threw("claude exited 127".to_string()),
            "{stdout}"
        );
    }
}

#[test]
fn a_process_stopped_by_a_signal_is_a_throw() {
    assert_eq!(
        outcome(None, PASS, "killed"),
        Outcome::Threw("claude was stopped by a signal".to_string())
    );
}

#[test]
fn the_session_and_cost_are_read_only_when_of_their_type() {
    let a = answer_of(
        Some(0),
        br#"{"session_id":7,"total_cost_usd":"0.1","structured_output":{"result":"pass","report":"r"}}"#,
        b"",
    );
    assert_eq!((a.session_id, a.cost_usd), (None, None));
}
