use crate::process::RunReport;
use crate::render::{Block, Document, count, nanoseconds, or_missing, ratio};
use roracle::{
    BenchReport, CheckReport, ConditionState, Error, Failure, MeasuredReport, PairedConfig,
    Provenance, Recorded, RegressionReport, Status, Timings, Verdict, paired, scaling,
};
use serde_json::Value;

const SHOWN_FAILURES: usize = 20;

/// Any saved report, recognized by its fields.
#[derive(Debug)]
pub enum Saved {
    Check(CheckReport<Value, Value>),
    Run(RunReport),
    Bench(BenchReport<Value, Value>),
    Measured(MeasuredReport<Value, Value>),
}

fn invalid(error: impl std::fmt::Display) -> Error {
    Error(format!("not a roracle report: {error}"))
}

pub fn load(text: &str) -> Result<Recorded<Saved>, Error> {
    let recorded: Recorded<Value> = Recorded::from_json(text)?;
    let value = recorded.report;
    let has = |name: &str| value.get(name).is_some();
    let measured = value.pointer("/config/basis").is_some();
    let report = if has("preflight") && measured {
        Saved::Measured(serde_json::from_value(value).map_err(invalid)?)
    } else if has("preflight") {
        Saved::Bench(serde_json::from_value(value).map_err(invalid)?)
    } else if has("processes") {
        Saved::Run(serde_json::from_value(value).map_err(invalid)?)
    } else {
        Saved::Check(serde_json::from_value(value).map_err(invalid)?)
    };
    report.validate()?;
    Ok(Recorded::new(recorded.provenance, report))
}

impl Saved {
    fn check(&self) -> &CheckReport<Value, Value> {
        match self {
            Self::Check(check) => check,
            Self::Run(run) => &run.check,
            Self::Bench(bench) => &bench.preflight,
            Self::Measured(measured) => &measured.preflight,
        }
    }

    pub fn status(&self) -> Status {
        match self {
            Self::Check(check) => check.status,
            Self::Run(run) => run.status,
            Self::Bench(bench) => bench.status,
            Self::Measured(measured) => measured.status,
        }
    }

    fn failures(&self) -> Vec<Failure<'_, Value, Value>> {
        match self {
            Self::Check(check) => check.failures().collect(),
            Self::Run(run) => run.check.failures().collect(),
            Self::Bench(bench) => bench.failures().collect(),
            Self::Measured(measured) => measured.failures().collect(),
        }
    }

    pub fn timings(&self) -> Option<Timings> {
        match self {
            Self::Check(_) | Self::Run(_) => None,
            Self::Bench(bench) => Some(bench.timings()),
            Self::Measured(measured) => Some(measured.timings()),
        }
    }

    /// The stored status must follow from the stored comparisons.
    fn validate(&self) -> Result<(), Error> {
        let check = self.check();
        if check.cases.is_empty() || check.implementations.is_empty() {
            return Err(Error("the report has no cases or implementations".into()));
        }
        if check
            .cases
            .iter()
            .any(|case| case.comparisons.len() != check.implementations.len())
        {
            return Err(Error("a case does not cover every implementation".into()));
        }
        let faults = match self {
            Self::Run(run) => run
                .processes
                .iter()
                .any(|process| !process.faults.is_empty()),
            _ => false,
        };
        let clean = self.failures().is_empty() && !faults;
        if clean != (self.status() == Status::Matched)
            || check.failures().next().is_none() != (check.status == Status::Matched)
        {
            return Err(Error(
                "the status contradicts the recorded observations".into(),
            ));
        }
        Ok(())
    }
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Matched => "matched",
        Status::Mismatch => "mismatch",
        Status::Invalid => "invalid",
        Status::Unknown => "unknown",
        Status::Error => "error",
    }
}

/// Correctness first, then failures, conditions, times and regressions.
pub fn document(saved: &Recorded<Saved>, regression: Option<&RegressionReport>) -> Document {
    let report = &saved.report;
    let check = report.check();
    let mut blocks = vec![Block::Table {
        title: "Correctness".into(),
        columns: vec![
            "Status".into(),
            "Cases".into(),
            "Reference".into(),
            "Implementations".into(),
        ],
        rows: vec![vec![
            status_name(report.status()).into(),
            count(check.cases.len()),
            check.reference.clone(),
            check.implementations.join(", "),
        ]],
    }];
    failures(report, &mut blocks);
    conditions(report, &saved.provenance, &mut blocks);
    if let Some(timings) = report.timings() {
        times(&timings, &mut blocks);
    }
    if let Some(regression) = regression {
        regressions(regression, &mut blocks);
    }
    Document {
        title: format!("{}: {}", check.group, status_name(report.status())),
        blocks,
    }
}

fn failures(report: &Saved, blocks: &mut Vec<Block>) {
    let failures = report.failures();
    if !failures.is_empty() {
        blocks.push(Block::Table {
            title: "Failures".into(),
            columns: [
                "Status",
                "Phase",
                "Case",
                "Implementation",
                "Sample",
                "Iteration",
            ]
            .map(Into::into)
            .into(),
            rows: failures
                .iter()
                .take(SHOWN_FAILURES)
                .map(|failure| {
                    vec![
                        status_name(failure.status).into(),
                        failure.phase.into(),
                        failure.case.into(),
                        failure.implementation.into(),
                        or_missing(failure.sample, |sample| sample.to_string()),
                        or_missing(failure.iteration, |iteration| iteration.to_string()),
                    ]
                })
                .collect(),
        });
        for failure in failures.iter().take(SHOWN_FAILURES) {
            blocks.push(Block::Details {
                summary: format!("{} / {}", failure.case, failure.implementation),
                text: failure.describe(),
            });
        }
        if failures.len() > SHOWN_FAILURES {
            let hidden = failures.len() - SHOWN_FAILURES;
            blocks.push(Block::Text(format!(
                "{hidden} more failures are not shown."
            )));
        }
    }
    let Saved::Run(run) = report else { return };
    let faults = run.processes.iter().flat_map(|process| {
        process.faults.iter().map(|fault| {
            vec![
                process.id.clone(),
                serde_json::to_value(fault.kind)
                    .ok()
                    .and_then(|kind| kind.as_str().map(Into::into))
                    .unwrap_or_default(),
                or_missing(fault.case.clone(), |case| case),
                fault.message.clone(),
            ]
        })
    });
    let rows = faults.collect::<Vec<_>>();
    if !rows.is_empty() {
        blocks.push(Block::Table {
            title: "Process faults".into(),
            columns: ["Process", "Kind", "Case", "Message"]
                .map(Into::into)
                .into(),
            rows,
        });
    }
    for process in run.processes.iter().filter(|one| !one.stderr.is_empty()) {
        blocks.push(Block::Details {
            summary: format!("Standard error of {}", process.id),
            text: process.stderr.clone(),
        });
    }
}

fn conditions(report: &Saved, provenance: &Provenance, blocks: &mut Vec<Block>) {
    let mut rows = vec![vec![
        "comparator".into(),
        report.check().comparator.as_ref().map_or_else(
            || "exact equality".into(),
            |spec| format!("{} v{} {}", spec.id, spec.version, spec.config),
        ),
    ]];
    if let Some(timings) = report.timings() {
        rows.push(vec!["baseline".into(), timings.baseline]);
        rows.push(vec!["scope".into(), timings.scope]);
        rows.push(vec![
            "basis".into(),
            serde_json::json!(timings.basis).to_string(),
        ]);
    }
    let recorded = serde_json::to_value(provenance).expect("serializable provenance");
    for (name, value) in recorded.as_object().into_iter().flatten() {
        let value = value.as_str().map_or_else(|| value.to_string(), Into::into);
        rows.push(vec![name.clone(), value]);
    }
    blocks.push(Block::Table {
        title: "Conditions".into(),
        columns: vec!["Condition".into(), "Value".into()],
        rows,
    });
}

/// Decided on the unrounded value, so that "1.00x" still says which side was faster.
fn compared(speedup: f64) -> &'static str {
    if speedup > 1.0 {
        "faster"
    } else if speedup < 1.0 {
        "slower"
    } else {
        "equal"
    }
}

fn times(timings: &Timings, blocks: &mut Vec<Block>) {
    let valid = timings.status == Status::Matched;
    let mut rows = vec![];
    for case in &timings.cases {
        for target in &case.targets {
            let rounds = std::slice::from_ref(timings);
            let summary = paired(rounds, &case.id, &target.id, &PairedConfig::default())
                .ok()
                .filter(|_| valid && target.id != timings.baseline);
            let summary = summary.as_ref();
            let speedup = summary.and_then(|summary| summary.median_speedup);
            let interval = summary.and_then(|summary| summary.interval.clone());
            rows.push(vec![
                case.id.clone(),
                target.id.clone(),
                count(target.samples_ns.len()),
                or_missing(target.median_ns().filter(|_| valid), nanoseconds),
                or_missing(target.mad_ns().filter(|_| valid), nanoseconds),
                or_missing(speedup, ratio),
                or_missing(interval, |one| {
                    format!("{} to {}", ratio(one.low), ratio(one.high))
                }),
                or_missing(speedup, |speedup| compared(speedup).into()),
            ]);
        }
    }
    blocks.push(Block::Table {
        title: "Times per iteration".into(),
        columns: [
            "Case",
            "Implementation",
            "Samples",
            "Median",
            "MAD",
            "Paired speedup",
            "95% interval",
            "Against the baseline",
        ]
        .map(Into::into)
        .into(),
        rows,
    });
    if !valid {
        blocks.push(Block::Text(
            "The run failed, so its times and speedups are not shown.".into(),
        ));
    }
    let rows = scaling(timings).unwrap_or_default();
    if !rows.is_empty() {
        blocks.push(Block::Table {
            title: "Sizes".into(),
            columns: [
                "Implementation",
                "Case",
                "Size",
                "Median",
                "Throughput",
                "Growth from the last size",
            ]
            .map(Into::into)
            .into(),
            rows: rows
                .into_iter()
                .map(|row| {
                    vec![
                        row.target,
                        row.case,
                        format!("{} {}", row.workload.size, row.workload.size_unit),
                        nanoseconds(row.median_ns),
                        or_missing(row.amount_per_second, |rate| {
                            format!("{rate:.3e} {}/s", row.workload.amount_unit)
                        }),
                        or_missing(row.growth, |growth| {
                            format!(
                                "size {}, time {}",
                                ratio(growth.size_ratio),
                                ratio(growth.time_ratio)
                            )
                        }),
                    ]
                })
                .collect(),
        });
    }
}

pub fn regressions(report: &RegressionReport, blocks: &mut Vec<Block>) {
    let name = |value: Value| value.as_str().unwrap_or_default().to_string();
    blocks.push(Block::Table {
        title: format!("Regressions: {}", name(serde_json::json!(report.status))),
        columns: [
            "Case",
            "Implementation",
            "Verdict",
            "Before",
            "After",
            "Change",
            "Reason",
        ]
        .map(Into::into)
        .into(),
        rows: report
            .rows
            .iter()
            .map(|row| {
                let judged = !matches!(row.verdict, Verdict::Failed | Verdict::Incomparable);
                vec![
                    format!("{}/{}", row.group, row.case),
                    row.implementation.clone(),
                    name(serde_json::json!(row.verdict)),
                    or_missing(row.before_ns.filter(|_| judged), nanoseconds),
                    or_missing(row.after_ns.filter(|_| judged), nanoseconds),
                    or_missing(row.change, |change| format!("{:+.1}%", change * 100.0)),
                    row.reasons.join("; "),
                ]
            })
            .collect(),
    });
    if !report.slower_overall.is_empty() {
        blocks.push(Block::Text(format!(
            "Every implementation became slower in: {}",
            report.slower_overall.join(", ")
        )));
    }
    let unknown = report
        .conditions
        .iter()
        .flat_map(|(group, all)| all.iter().map(move |one| (group, one)))
        .filter(|(_, one)| one.state == ConditionState::Unrecorded)
        .map(|(group, one)| format!("{group}: {}", one.field))
        .collect::<Vec<_>>();
    if !unknown.is_empty() {
        blocks.push(Block::Text(format!(
            "Not recorded by either run: {}",
            unknown.join(", ")
        )));
    }
}
