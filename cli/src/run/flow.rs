//! The control flow of a run as a state machine: the next batch of calls, the outcomes of a batch, the reports and the
//! end. No I/O: it starts no thread or process and reads no file, clock, environment or stream.

use crate::run::Steps;
use crate::run::harness::{Outcome, Verdict};
use crate::run::record::Status;

/// A report applied: the label of its call, the round, the result and the report.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub label: String,
    pub round: u32,
    pub verdict: Verdict,
    pub report: String,
}

/// A call to make: the index of its step, its label, its round and whether it is the step's on-fail.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub step: usize,
    pub label: String,
    pub round: u32,
    pub on_fail: bool,
}

/// How the run ended: its status and its error text, `None` when it succeeded.
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    pub status: Status,
    pub error: Option<String>,
}

/// What comes next: a batch of calls, or the end.
#[derive(Debug, PartialEq)]
pub enum Next<'f> {
    Batch(&'f [Pending]),
    End(&'f End),
}

/// The flow of a run over its steps. For a step it reads only the labels of its runs, the label of its on-fail and
/// `tries`.
pub struct Flow<'s> {
    steps: &'s Steps,
    /// The step running, its round and how many times its on-fail ran.
    step: usize,
    round: u32,
    fixes: i64,
    batch: Vec<Pending>,
    end: Option<End>,
    reports: Vec<Report>,
}

/// `<label>: <report>` of each report given, joined by a blank line.
fn error_of(list: &[&Report]) -> String {
    list.iter()
        .map(|r| format!("{}: {}", r.label, r.report))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The error of a call that gave no result or threw, `None` for one that answered.
fn stop_of(label: &str, outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::Answered { .. } => None,
        Outcome::NoResult => Some(format!("{label} returned no result")),
        Outcome::Threw(reason) => Some(format!("{label} threw: {reason}")),
    }
}

impl<'s> Flow<'s> {
    /// The flow at its start: every run of the first step in round 1; the end `succeeded` when there is no step.
    pub fn new(steps: &'s Steps) -> Self {
        let mut flow = Flow {
            steps,
            step: 0,
            round: 1,
            fixes: 0,
            batch: Vec::new(),
            end: None,
            reports: Vec::new(),
        };
        flow.start_step(0);
        flow
    }

    /// What comes next.
    pub fn next(&self) -> Next<'_> {
        match &self.end {
            Some(end) => Next::End(end),
            None => Next::Batch(&self.batch),
        }
    }

    /// The reports applied so far, in order.
    pub fn reports(&self) -> &[Report] {
        &self.reports
    }

    /// Takes the outcome of every call of the batch, in the order of the batch; a call with no outcome given counts as
    /// no result. Nothing happens once the run ended.
    pub fn give(&mut self, outcomes: Vec<Outcome>) {
        if self.end.is_some() {
            return;
        }
        let batch = std::mem::take(&mut self.batch);
        let mut outcomes = outcomes.into_iter();
        let given: Vec<(Pending, Outcome)> = batch
            .into_iter()
            .map(|p| {
                let o = outcomes.next().unwrap_or(Outcome::NoResult);
                (p, o)
            })
            .collect();
        match given.first() {
            Some((p, _)) if p.on_fail => {
                let Some((p, o)) = given.into_iter().next() else {
                    return;
                };
                self.give_fix(p, o);
            }
            _ => self.give_runs(given),
        }
    }

    /// Starts step `index` at round 1, or ends the run `succeeded` after the last step.
    fn start_step(&mut self, index: usize) {
        self.step = index;
        self.round = 1;
        self.fixes = 0;
        if index >= self.steps.steps.len() {
            self.finish(Status::Succeeded, None);
            return;
        }
        self.batch = self.runs_of(index, 1);
    }

    /// Every run of step `index` at `round`.
    fn runs_of(&self, index: usize, round: u32) -> Vec<Pending> {
        self.steps.steps[index]
            .runs
            .iter()
            .map(|r| Pending {
                step: index,
                label: r.label.clone(),
                round,
                on_fail: false,
            })
            .collect()
    }

    fn finish(&mut self, status: Status, error: Option<String>) {
        self.batch.clear();
        self.end = Some(End { status, error });
    }

    /// Applies a result as a report.
    fn record(&mut self, label: String, round: u32, verdict: Verdict, report: String) -> usize {
        self.reports.push(Report {
            label,
            round,
            verdict,
            report,
        });
        self.reports.len() - 1
    }

    /// The outcomes of every run of the step: the results recorded in order, then the first call with no result or a
    /// throw ends the run; else a blocked run blocks it, a failed run runs the on-fail or fails it, and no failed run
    /// starts the next step.
    fn give_runs(&mut self, given: Vec<(Pending, Outcome)>) {
        let mut stop = None;
        let mut ran = Vec::new();
        for (p, o) in given {
            if let Some(e) = stop_of(&p.label, &o) {
                stop.get_or_insert(e);
                continue;
            }
            if let Outcome::Answered { verdict, report } = o {
                ran.push(self.record(p.label, p.round, verdict, report));
            }
        }
        if let Some(e) = stop {
            self.finish(Status::Failed, Some(e));
            return;
        }
        let with = |v: Verdict| -> Vec<&Report> {
            ran.iter()
                .map(|&i| &self.reports[i])
                .filter(|r| r.verdict == v)
                .collect()
        };
        let blocked = with(Verdict::Blocked);
        if !blocked.is_empty() {
            let e = error_of(&blocked);
            self.finish(Status::Blocked, Some(e));
            return;
        }
        let failed = with(Verdict::Fail);
        if failed.is_empty() {
            self.start_step(self.step + 1);
            return;
        }
        let step = &self.steps.steps[self.step];
        match &step.on_fail {
            Some(fix) if self.fixes < step.tries.unwrap_or(0) => {
                self.fixes += 1;
                self.batch = vec![Pending {
                    step: self.step,
                    label: fix.label.clone(),
                    round: self.round,
                    on_fail: true,
                }];
            }
            _ => {
                let e = error_of(&failed);
                self.finish(Status::Failed, Some(e));
            }
        }
    }

    /// The outcome of the on-fail: `pass` runs the step again as the next round, `blocked` and `fail` end the run.
    fn give_fix(&mut self, p: Pending, o: Outcome) {
        if let Some(e) = stop_of(&p.label, &o) {
            self.finish(Status::Failed, Some(e));
            return;
        }
        let Outcome::Answered { verdict, report } = o else {
            return;
        };
        let i = self.record(p.label, p.round, verdict, report);
        let e = error_of(&[&self.reports[i]]);
        match verdict {
            Verdict::Pass => {
                self.round += 1;
                self.batch = self.runs_of(self.step, self.round);
            }
            Verdict::Blocked => self.finish(Status::Blocked, Some(e)),
            Verdict::Fail => self.finish(Status::Failed, Some(e)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests;
