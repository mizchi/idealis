use crate::comparator::judge;
use crate::diagnose::{assert_matched, case_failures};
use crate::{CheckReport, Error, Failure, Observation, OracleGroup, Status, Workload};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BenchConfig {
    pub baseline: String,
    pub scope: String,
    pub samples: u32,
    pub warmup: u32,
    pub iterations: u32,
    pub max_evaluations: u64,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            baseline: String::new(),
            scope: "function call and output construction".into(),
            samples: 20,
            warmup: 3,
            iterations: 1,
            max_evaluations: 1_000_000,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Statistics {
    pub mean_ns: f64,
    pub median_ns: f64,
    pub min_ns: f64,
    pub max_ns: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    pub id: String,
    /// Total elapsed nanoseconds for each sample's fixed iterations.
    pub samples_ns: Vec<u64>,
    /// Per-invocation statistics, including only fully completed samples.
    pub statistics: Option<Statistics>,
    /// Baseline median divided by this implementation's median. Only set on a complete matched run.
    pub speedup: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BenchCase {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workload: Option<Workload>,
    pub order: Vec<Vec<String>>,
    pub measurements: Vec<Measurement>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct BenchFailure<O> {
    pub phase: String,
    pub case: String,
    pub implementation: String,
    pub sample: Option<u32>,
    pub iteration: u32,
    pub status: Status,
    pub actual: Observation<O>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BenchReport<I, O> {
    pub preflight: CheckReport<I, O>,
    pub config: BenchConfig,
    pub status: Status,
    pub evaluations: u64,
    pub planned_evaluations: u64,
    pub cases: Vec<BenchCase>,
    pub failure: Option<BenchFailure<O>>,
}

impl<I, O> BenchReport<I, O> {
    /// Every preflight failure, or the one failure that stopped the measurement.
    pub fn failures(&self) -> impl Iterator<Item = Failure<'_, I, O>> {
        run_failures(&self.preflight, self.failure.as_ref())
    }
}

impl<I: Debug, O: Debug> BenchReport<I, O> {
    #[track_caller]
    pub fn assert_matched(&self) {
        assert_matched(&self.preflight.group, self.status, self.failures());
    }
}

impl<I: Clone, O: Clone + PartialEq> OracleGroup<'_, I, O> {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn bench(&mut self, config: BenchConfig) -> Result<BenchReport<I, O>, Error> {
        let start = std::time::Instant::now();
        self.bench_with_clock(config, || {
            u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
        })
    }

    /// The caller supplies a monotonic nanosecond clock. Comparisons and output destruction are outside it.
    pub fn bench_with_clock(
        &mut self,
        config: BenchConfig,
        mut clock: impl FnMut() -> u64,
    ) -> Result<BenchReport<I, O>, Error> {
        self.validate(true)?;
        if config.samples == 0
            || config.iterations == 0
            || config.scope.trim().is_empty()
            || !self
                .targets
                .iter()
                .any(|target| target.id == config.baseline)
        {
            return Err(Error(
                "bench needs positive samples/iterations, a scope and a registered target baseline"
                    .into(),
            ));
        }
        let count = self.cases.len() as u64;
        let targets = self.targets.len() as u64;
        let planned_evaluations = u64::from(config.samples)
            .checked_mul(u64::from(config.iterations))
            .and_then(|calls| calls.checked_add(u64::from(config.warmup)))
            .and_then(|calls| calls.checked_add(1))
            .and_then(|calls| calls.checked_mul(targets))
            .and_then(|calls| calls.checked_add(1))
            .and_then(|calls| calls.checked_mul(count))
            .ok_or_else(|| Error("evaluation count overflow".into()))?;
        if planned_evaluations > config.max_evaluations {
            return Err(Error(format!(
                "planned {planned_evaluations} evaluations exceed max_evaluations"
            )));
        }
        let preflight = self.check()?;
        let mut report = BenchReport {
            status: preflight.status,
            evaluations: count * (targets + 1),
            planned_evaluations,
            cases: self
                .cases
                .iter()
                .map(|case| BenchCase {
                    id: case.id.clone(),
                    workload: self.workloads.get(&case.id).cloned(),
                    order: vec![],
                    measurements: self
                        .targets
                        .iter()
                        .map(|target| Measurement {
                            id: target.id.clone(),
                            samples_ns: vec![],
                            statistics: None,
                            speedup: None,
                        })
                        .collect(),
                })
                .collect(),
            config,
            preflight,
            failure: None,
        };
        if report.status != Status::Matched {
            return Ok(report);
        }
        let mut previous_tick = None;
        'cases: for (case_index, case) in self.cases.iter().enumerate() {
            let reference = &report.preflight.cases[case_index].reference;
            for iteration in 0..report.config.warmup {
                for target in &mut self.targets {
                    let actual = target.run.observe(&case.input);
                    report.evaluations += 1;
                    let status = judge(self.comparator.as_ref(), reference, &actual);
                    if status != Status::Matched {
                        report.failure = Some(BenchFailure {
                            phase: "warmup".into(),
                            case: case.id.clone(),
                            implementation: target.id.clone(),
                            sample: None,
                            iteration,
                            status,
                            actual,
                        });
                        report.status = status;
                        break 'cases;
                    }
                }
            }
            for sample in 0..report.config.samples {
                let order = sample_order(self.targets.len(), sample);
                report.cases[case_index].order.push(
                    order
                        .iter()
                        .map(|index| self.targets[*index].id.clone())
                        .collect(),
                );
                for target_index in order {
                    let target = &mut self.targets[target_index];
                    let mut elapsed = 0_u64;
                    for iteration in 0..report.config.iterations {
                        let start = clock();
                        let actual = std::hint::black_box(
                            target.run.observe(std::hint::black_box(&case.input)),
                        );
                        let end = clock();
                        report.evaluations += 1;
                        let status = judge(self.comparator.as_ref(), reference, &actual);
                        if status != Status::Matched {
                            report.failure = Some(BenchFailure {
                                phase: "sample".into(),
                                case: case.id.clone(),
                                implementation: target.id.clone(),
                                sample: Some(sample),
                                iteration,
                                status,
                                actual,
                            });
                            report.status = status;
                            break 'cases;
                        }
                        let duration = end
                            .checked_sub(start)
                            .filter(|duration| *duration > 0)
                            .filter(|_| previous_tick.is_none_or(|previous| start >= previous));
                        previous_tick = Some(end);
                        let total = duration.and_then(|duration| elapsed.checked_add(duration));
                        let Some(total) = total else {
                            report.status = Status::Unknown;
                            report.failure = Some(BenchFailure { phase: "clock".into(), case: case.id.clone(), implementation: target.id.clone(), sample: Some(sample), iteration, status: Status::Unknown, actual: Observation::Unknown { reason: "clock must advance monotonically without zero intervals or overflow".into() } });
                            break 'cases;
                        };
                        elapsed = total;
                    }
                    report.cases[case_index].measurements[target_index]
                        .samples_ns
                        .push(elapsed);
                }
            }
        }
        for case in &mut report.cases {
            for measurement in &mut case.measurements {
                let iterations = f64::from(report.config.iterations);
                measurement.statistics = summarize(
                    measurement
                        .samples_ns
                        .iter()
                        .map(|sample| *sample as f64 / iterations)
                        .collect(),
                );
            }
            if report.status == Status::Matched {
                let baseline = case
                    .measurements
                    .iter()
                    .find(|measurement| measurement.id == report.config.baseline)
                    .and_then(|measurement| measurement.statistics.clone());
                for measurement in &mut case.measurements {
                    measurement.speedup =
                        median_ratio(baseline.as_ref(), measurement.statistics.as_ref());
                }
            }
        }
        Ok(report)
    }
}

pub(crate) fn run_failures<'a, I, O>(
    preflight: &'a CheckReport<I, O>,
    failure: Option<&'a BenchFailure<O>>,
) -> impl Iterator<Item = Failure<'a, I, O>> {
    let stopped = failure.and_then(|failure| {
        let case = preflight
            .cases
            .iter()
            .find(|case| case.case.id == failure.case)?;
        Some(Failure {
            phase: &failure.phase,
            case: &failure.case,
            input: &case.case.input,
            implementation: &failure.implementation,
            sample: failure.sample,
            iteration: Some(failure.iteration),
            status: failure.status,
            expected: &case.reference,
            actual: &failure.actual,
        })
    });
    case_failures("preflight", &preflight.cases).chain(stopped)
}

/// Rotate the first target every two samples and reverse every other sample.
pub(crate) fn sample_order(targets: usize, sample: u32) -> Vec<usize> {
    let offset = (sample as usize / 2) % targets;
    let mut order = (0..targets)
        .map(|index| (offset + index) % targets)
        .collect::<Vec<_>>();
    if sample % 2 == 1 {
        order.reverse();
    }
    order
}

pub(crate) fn summarize(mut values: Vec<f64>) -> Option<Statistics> {
    values.sort_by(f64::total_cmp);
    let (min_ns, max_ns) = (*values.first()?, *values.last()?);
    let middle = values.len() / 2;
    Some(Statistics {
        mean_ns: values.iter().sum::<f64>() / values.len() as f64,
        median_ns: if values.len().is_multiple_of(2) {
            (values[middle - 1] + values[middle]) / 2.0
        } else {
            values[middle]
        },
        min_ns,
        max_ns,
    })
}

pub(crate) fn median_ratio(
    baseline: Option<&Statistics>,
    target: Option<&Statistics>,
) -> Option<f64> {
    Some(baseline?.median_ns / target?.median_ns)
}
