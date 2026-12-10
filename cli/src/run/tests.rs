use serde_json::Value as Json;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{Events, Steps, drive};
use crate::authority::AUTHORITY;
use crate::run::flow::{Flow, Next};
use crate::run::harness::{Answer, Call, Harness, Outcome, Verdict};
use crate::run::prompt::{Context, prompt_of};
use crate::run::record::Status;

/// The fixture cases of `test/fixtures/run`, by file name.
fn fixtures() -> Vec<(String, Json)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("test")
        .join("fixtures")
        .join("run");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let json = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            (name, json)
        })
        .collect()
}

/// The outcome a fixture's answer stands for.
fn outcome_of(answer: &Json) -> Outcome {
    if answer.is_null() {
        return Outcome::NoResult;
    }
    if let Some(reason) = answer.get("throw").and_then(Json::as_str) {
        return Outcome::Threw(reason.to_string());
    }
    Outcome::Answered {
        verdict: Verdict::parse(answer["result"].as_str().unwrap()).unwrap(),
        report: answer["report"].as_str().unwrap().to_string(),
    }
}

/// The scripted answers of a fixture, by label.
fn script_of(fixture: &Json) -> HashMap<String, VecDeque<Outcome>> {
    fixture["script"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(label, answers)| {
            let queue = answers.as_array().unwrap().iter().map(outcome_of).collect();
            (label.clone(), queue)
        })
        .collect()
}

/// The workflow's name and each input with its value, as the prompts name them.
fn names_of(fixture: &Json) -> (String, Vec<(String, String)>) {
    let w = &fixture["workflow"];
    let inputs = w["inputs"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(n, i)| (n.clone(), i["value"].as_str().unwrap().to_string()))
        .collect();
    (w["name"].as_str().unwrap().to_string(), inputs)
}

#[test]
fn the_flow_and_the_prompts_give_each_fixtures_outcome() {
    let cases = fixtures();
    assert_eq!(cases.len(), 16);
    for (name, fixture) in cases {
        let steps: Steps = serde_json::from_value(fixture["workflow"].clone()).unwrap();
        let (workflow, inputs) = names_of(&fixture);
        let ctx = Context {
            repo: "/r",
            home: "/h",
            project_dir: "/h/projects/p",
            authority: AUTHORITY,
            workflow: &workflow,
            inputs: inputs
                .iter()
                .map(|(n, v)| (n.as_str(), v.as_str()))
                .collect(),
        };
        let mut script = script_of(&fixture);
        let mut flow = Flow::new(&steps);
        let mut calls = Vec::new();
        let end = loop {
            let batch = match flow.next() {
                Next::End(end) => break end.clone(),
                Next::Batch(batch) => batch.to_vec(),
            };
            let mut outcomes = Vec::new();
            for p in &batch {
                let prompt = prompt_of(&ctx, &steps, p, flow.reports());
                let model = steps.call_of(p).model.map(str::to_string);
                calls.push(serde_json::json!({
                    "label": p.label,
                    "model": model,
                    "prompt": prompt.replacen(AUTHORITY.trim_end(), "<authority>", 1),
                }));
                let answer = script
                    .get_mut(&p.label)
                    .and_then(VecDeque::pop_front)
                    .unwrap_or_else(|| panic!("{name}: no scripted answer for {}", p.label));
                outcomes.push(answer);
            }
            flow.give(outcomes);
        };
        let expected = &fixture["expected"];
        assert_eq!(
            end.status.as_str(),
            expected["status"].as_str().unwrap(),
            "{name}"
        );
        assert_eq!(end.error.as_deref(), expected["error"].as_str(), "{name}");
        let reports: Vec<Json> = flow
            .reports()
            .iter()
            .map(|r| {
                serde_json::json!({
                    "label": r.label, "round": r.round, "result": r.verdict.as_str(), "report": r.report,
                })
            })
            .collect();
        assert_eq!(Json::Array(reports), expected["reports"], "{name}");
        assert_eq!(Json::Array(calls), expected["calls"], "{name}");
        assert!(script.values().all(VecDeque::is_empty), "{name}");
    }
}

/// A harness that answers each call from a script keyed by the prompt file the prompt reads, and records each call.
struct Scripted {
    answers: Mutex<HashMap<String, VecDeque<Outcome>>>,
    calls: Mutex<Vec<Call>>,
}

impl Harness for Scripted {
    fn name(&self) -> &'static str {
        "scripted"
    }

    fn call(&self, call: &Call) -> Answer {
        self.calls.lock().unwrap().push(call.clone());
        let mut answers = self.answers.lock().unwrap();
        let (file, queue) = answers
            .iter_mut()
            .find(|(file, _)| call.prompt.contains(&format!("Read {file}.")))
            .unwrap();
        Answer {
            outcome: queue.pop_front().unwrap(),
            session_id: Some(format!("s-{file}")),
            cost_usd: Some(0.5),
        }
    }
}

#[test]
fn the_driver_records_every_call_in_the_order_given_to_the_flow() {
    let steps: Steps = serde_json::from_value(serde_json::json!({
        "steps": [
            { "runs": [{ "label": "1.a", "with": {} }], "model": "opus", "file": "/h/prompts/a.md", "root": null,
              "on_fail": null, "tries": null },
            { "runs": [{ "label": "2.b[x]", "with": {} }, { "label": "2.b[y]", "with": {} }], "model": null,
              "file": "/h/prompts/b.md", "root": null, "on_fail": null, "tries": null },
        ]
    }))
    .unwrap();
    let pass = |report: &str| Outcome::Answered {
        verdict: Verdict::Pass,
        report: report.to_string(),
    };
    let harness = Scripted {
        answers: Mutex::new(
            [
                ("/h/prompts/a.md".to_string(), VecDeque::from([pass("ok")])),
                (
                    "/h/prompts/b.md".to_string(),
                    VecDeque::from([pass("x ok"), Outcome::NoResult]),
                ),
            ]
            .into_iter()
            .collect(),
        ),
        calls: Mutex::new(Vec::new()),
    };
    let ctx = Context {
        repo: "/r",
        home: "/h",
        project_dir: "/h/projects/p",
        authority: AUTHORITY,
        workflow: "w",
        inputs: Vec::new(),
    };
    // One call at a time: the matrix's runs take the answers in the order of the batch.
    let ended = drive(&harness, &steps, &ctx, Path::new("/r"), 1, &Events::None);
    assert_eq!(ended.status, Status::Failed);
    assert_eq!(ended.error.as_deref(), Some("2.b[y] returned no result"));
    let runs: Vec<_> = ended
        .runs
        .iter()
        .map(|r| {
            (
                r.label.as_str(),
                r.round,
                r.result,
                r.report.as_deref(),
                r.model.as_deref(),
                r.harness,
                r.session_id.as_deref(),
                r.cost_usd,
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            (
                "1.a",
                1,
                Some(Verdict::Pass),
                Some("ok"),
                Some("opus"),
                "scripted",
                Some("s-/h/prompts/a.md"),
                Some(0.5)
            ),
            (
                "2.b[x]",
                1,
                Some(Verdict::Pass),
                Some("x ok"),
                None,
                "scripted",
                Some("s-/h/prompts/b.md"),
                Some(0.5)
            ),
            (
                "2.b[y]",
                1,
                None,
                None,
                None,
                "scripted",
                Some("s-/h/prompts/b.md"),
                Some(0.5)
            ),
        ]
    );
    let calls = harness.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|c| c.cwd == Path::new("/r")));
    assert_eq!(calls[0].model.as_deref(), Some("opus"));
    assert_eq!(calls[1].model, None);
    // The runs of a batch see the reports before it, and the later step the earlier one's.
    assert!(
        calls[0]
            .prompt
            .contains("Reports of the steps before you: none")
    );
    assert!(calls[1].prompt.contains("## 1.a (round 1): pass\nok"));
    assert!(!calls[2].prompt.contains("x ok"));
}

#[test]
fn the_steps_name_strips_a_matrix_suffix() {
    let steps: Steps = serde_json::from_value(serde_json::json!({
        "steps": [
            { "runs": [{ "label": "1.review[prompts/a.md]", "with": {} }, { "label": "1.review[b]", "with": {} }],
              "model": null, "file": "/f", "root": null, "on_fail": null, "tries": null },
            { "runs": [{ "label": "2.ci", "with": {} }], "model": null, "file": "/f", "root": null,
              "on_fail": null, "tries": null },
        ]
    }))
    .unwrap();
    assert_eq!(steps.name_of(0), "1.review");
    assert_eq!(steps.name_of(1), "2.ci");
    assert_eq!(steps.name_of(2), "");
}
