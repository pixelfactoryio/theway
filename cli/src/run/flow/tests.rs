use super::{End, Flow, Next, Pending};
use crate::run::Steps;
use crate::run::harness::{Outcome, Verdict};
use crate::run::record::Status;

fn steps(labels: &[&[&str]]) -> Steps {
    let steps: Vec<serde_json::Value> = labels
        .iter()
        .map(|runs| {
            serde_json::json!({
                "runs": runs.iter().map(|l| serde_json::json!({ "label": l, "with": {} })).collect::<Vec<_>>(),
                "model": null, "file": "/f", "root": null, "on_fail": null, "tries": null,
            })
        })
        .collect();
    serde_json::from_value(serde_json::json!({ "steps": steps })).unwrap()
}

fn pass() -> Outcome {
    Outcome::Answered {
        verdict: Verdict::Pass,
        report: "ok".to_string(),
    }
}

#[test]
fn a_run_with_no_step_succeeds_at_once() {
    let s = steps(&[]);
    let flow = Flow::new(&s);
    assert_eq!(
        flow.next(),
        Next::End(&End {
            status: Status::Succeeded,
            error: None
        })
    );
}

#[test]
fn a_batch_is_every_run_of_a_step_in_order() {
    let s = steps(&[&["1.a[x]", "1.a[y]"], &["2.b"]]);
    let mut flow = Flow::new(&s);
    let pending = |step: usize, label: &str| Pending {
        step,
        label: label.to_string(),
        round: 1,
        on_fail: false,
    };
    assert_eq!(
        flow.next(),
        Next::Batch(&[pending(0, "1.a[x]"), pending(0, "1.a[y]")])
    );
    flow.give(vec![pass(), pass()]);
    assert_eq!(flow.next(), Next::Batch(&[pending(1, "2.b")]));
    assert_eq!(flow.reports().len(), 2);
}

#[test]
fn an_outcome_not_given_counts_as_no_result_and_nothing_follows_the_end() {
    let s = steps(&[&["1.a[x]", "1.a[y]"]]);
    let mut flow = Flow::new(&s);
    flow.give(vec![pass()]);
    let end = End {
        status: Status::Failed,
        error: Some("1.a[y] returned no result".to_string()),
    };
    assert_eq!(flow.next(), Next::End(&end));
    flow.give(vec![pass(), pass()]);
    assert_eq!(flow.next(), Next::End(&end));
    assert_eq!(flow.reports().len(), 1);
}
