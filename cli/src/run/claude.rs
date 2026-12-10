//! The Claude Code harness: one call is one `claude -p` process, started in the repository with the prompt on stdin.
//! The one module that starts `claude`.

use serde_json::Value as Json;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::run::harness::{Answer, Call, Harness, Outcome, Verdict};

/// The schema of a call's structured output: a result and a report.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"result":{"type":"string","enum":["pass","fail","blocked"]},"report":{"type":"string"}},"required":["result","report"]}"#;

/// Claude Code started headless.
pub struct ClaudeCode;

/// The arguments of `claude` for a call with the model `model`: no other argument is passed.
pub fn args_of(model: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = ["-p", "--output-format", "json", "--json-schema", SCHEMA]
        .iter()
        .map(|a| (*a).to_string())
        .collect();
    if let Some(m) = model {
        args.push("--model".to_string());
        args.push(m.to_string());
    }
    args
}

/// The first line of `text` that holds more than whitespace, without its trailing whitespace.
fn first_line(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim_end)
        .find(|l| !l.trim().is_empty())
}

/// The outcome of a call that ran: `code` is its exit code, `None` when a signal stopped it; `stdout` and `stderr` what
/// it printed. Whatever the exit code, when stdout is a JSON object, the session ID is its `session_id` when a string
/// and the cost its `total_cost_usd` when a number.
pub fn answer_of(code: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Answer {
    let json: Option<Json> = serde_json::from_slice(stdout).ok().filter(Json::is_object);
    let field = |k: &str| json.as_ref().and_then(|j| j.get(k));
    let session_id = field("session_id")
        .and_then(Json::as_str)
        .map(str::to_string);
    let cost_usd = field("total_cost_usd").and_then(Json::as_f64);
    let outcome = match code {
        None => Outcome::Threw("claude was stopped by a signal".to_string()),
        Some(0) => outcome_of(json.as_ref()),
        Some(n) => {
            let stderr = String::from_utf8_lossy(stderr);
            let reason = first_line(&stderr).map(str::to_string).or_else(|| {
                field("result")
                    .and_then(Json::as_str)
                    .and_then(first_line)
                    .map(str::to_string)
            });
            Outcome::Threw(match reason {
                Some(line) => format!("claude exited {n}: {line}"),
                None => format!("claude exited {n}"),
            })
        }
    };
    Answer {
        outcome,
        session_id,
        cost_usd,
    }
}

/// The outcome of a call that exited 0, whose stdout is `json` when a JSON object: no result when it is not one, when
/// its `is_error` is `true`, or when its `structured_output` is not an object whose `result` is `pass`, `fail` or
/// `blocked` and whose `report` is a string.
fn outcome_of(json: Option<&Json>) -> Outcome {
    let Some(json) = json else {
        return Outcome::NoResult;
    };
    if json.get("is_error") == Some(&Json::Bool(true)) {
        return Outcome::NoResult;
    }
    let output = json.get("structured_output").filter(|o| o.is_object());
    let verdict = output
        .and_then(|o| o.get("result"))
        .and_then(Json::as_str)
        .and_then(Verdict::parse);
    let report = output.and_then(|o| o.get("report")).and_then(Json::as_str);
    match (verdict, report) {
        (Some(verdict), Some(report)) => Outcome::Answered {
            verdict,
            report: report.to_string(),
        },
        _ => Outcome::NoResult,
    }
}

impl Harness for ClaudeCode {
    fn name(&self) -> &'static str {
        "claude-code"
    }

    /// Starts `claude` in the call's directory with the environment inherited, writes the prompt to its stdin and
    /// closes it, reading stdout and stderr meanwhile, and waits for it with no timeout.
    fn call(&self, call: &Call) -> Answer {
        let started = Command::new("claude")
            .args(args_of(call.model.as_deref()))
            .current_dir(&call.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(e) => {
                return Answer {
                    outcome: Outcome::Threw(format!(
                        "cannot run claude: {e}; theway run needs claude on the PATH"
                    )),
                    session_id: None,
                    cost_usd: None,
                };
            }
        };
        let stdin = child.stdin.take();
        let prompt = call.prompt.as_bytes();
        let ended = std::thread::scope(|s| {
            s.spawn(move || {
                // A process that exits before it reads the whole prompt closes the pipe: its exit tells why.
                if let Some(mut w) = stdin {
                    let _ = w.write_all(prompt);
                }
            });
            child.wait_with_output()
        });
        match ended {
            Ok(out) => answer_of(out.status.code(), &out.stdout, &out.stderr),
            Err(e) => Answer {
                outcome: Outcome::Threw(format!("cannot run claude: {e}")),
                session_id: None,
                cost_usd: None,
            },
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;
