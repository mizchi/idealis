use crate::bench::{median_ratio, run_failures, sample_order, summarize};
use crate::comparator::judge;
use crate::diagnose::assert_matched;
use crate::group::{Callback, Implementation};
use crate::{
    BenchFailure, CheckReport, Comparator, Error, Failure, Observation, OracleGroup, Span,
    Statistics, Status, Workload, covered_ns,
};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

/// Which outputs of the repeated kernel the returned observation stands for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum CheckedOutput {
    Every,
    First,
    Last,
}

/// What a measured function returns for one call.
#[derive(Clone, Debug)]
pub struct Measured<O> {
    pub observation: Observation<O>,
    /// Total time of all iterations, not an average.
    pub elapsed_ns: u64,
    /// Iterations that were really executed. It may differ from the requested number.
    pub iterations: u64,
    pub checked: CheckedOutput,
    /// Named intervals inside the call. Leave out what could not be measured.
    pub spans: Vec<Span>,
}

impl<O> Measured<O> {
    pub fn new(
        observation: Observation<O>,
        elapsed_ns: u64,
        iterations: u64,
        checked: CheckedOutput,
    ) -> Self {
        Self {
            observation,
            elapsed_ns,
            iterations,
            checked,
            spans: vec![],
        }
    }
}

/// The duration that calibration and statistics use.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum TimingBasis {
    /// The whole call on the host clock, including the cost of crossing the boundary.
    Call,
    /// The time that the implementation reports. Every target must be a `measured_function`.
    Kernel,
    /// The spans with this name, such as `device`. A sample without it is a failure, not a zero.
    Span(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeasuredConfig {
    pub baseline: String,
    pub scope: String,
    pub basis: TimingBasis,
    pub samples: u32,
    /// Calls with one iteration for each target before calibration.
    pub warmup: u32,
    /// Calibration raises the iterations until one call takes this long.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub target_sample_ns: u64,
    /// Calibration stops here even if the target time is not reached.
    pub max_iterations: u32,
    /// Limit on iterations over all cases, including the reference, preflight, warmup and calibration.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub max_evaluations: u64,
}

impl Default for MeasuredConfig {
    fn default() -> Self {
        Self {
            baseline: String::new(),
            scope: "kernel iterations".into(),
            basis: TimingBasis::Kernel,
            samples: 20,
            warmup: 1,
            target_sample_ns: 2_000_000,
            max_iterations: 1 << 20,
            max_evaluations: 1_000_000_000,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeasuredSample {
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub iterations: u64,
    /// Host clock time of the call. For a plain function, the sum over its iterations.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub call_ns: u64,
    /// Time reported by the implementation. `None` for a plain function.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub kernel_ns: Option<u64>,
    pub checked: CheckedOutput,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "typescript", ts(as = "Option<Vec<Span>>", optional))]
    pub spans: Vec<Span>,
}

impl MeasuredSample {
    fn basis_ns(&self, basis: &TimingBasis) -> Option<u64> {
        match basis {
            TimingBasis::Call => Some(self.call_ns),
            TimingBasis::Kernel => self.kernel_ns,
            TimingBasis::Span(name) => {
                let named = || self.spans.iter().filter(|span| span.name == *name);
                let clock = &named().next()?.clock;
                if named().any(|span| span.clock != *clock) {
                    return None;
                }
                covered_ns(named(), clock)
            }
        }
    }

    pub(crate) fn per_iteration_ns(&self, basis: &TimingBasis) -> Option<f64> {
        Some(self.basis_ns(basis)? as f64 / self.iterations as f64)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeasuredTarget {
    pub id: String,
    /// Iterations requested for each sample. Zero until calibration finishes.
    pub iterations: u32,
    pub calibration: Vec<MeasuredSample>,
    pub samples: Vec<MeasuredSample>,
    /// Per-iteration statistics on the configured basis.
    pub statistics: Option<Statistics>,
    /// Baseline median divided by this target's median. Only set on a complete matched run.
    pub speedup: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeasuredCase {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub workload: Option<Workload>,
    pub order: Vec<Vec<String>>,
    pub measurements: Vec<MeasuredTarget>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct MeasuredReport<I, O> {
    pub preflight: CheckReport<I, O>,
    pub config: MeasuredConfig,
    pub status: Status,
    /// Executed iterations, as reported by the implementations.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub evaluations: u64,
    pub cases: Vec<MeasuredCase>,
    pub failure: Option<BenchFailure<O>>,
}

impl<I, O> MeasuredReport<I, O> {
    pub fn failures(&self) -> impl Iterator<Item = Failure<'_, I, O>> {
        run_failures(&self.preflight, self.failure.as_ref())
    }
}

impl<I: Debug, O: Debug> MeasuredReport<I, O> {
    #[track_caller]
    pub fn assert_matched(&self) {
        assert_matched(&self.preflight.group, self.status, self.failures());
    }
}

/// Where a call belongs, to label its failure.
#[derive(Clone, Copy)]
struct Step<'a> {
    phase: &'a str,
    case: &'a str,
    sample: Option<u32>,
}

struct Meter<C> {
    clock: C,
    previous: u64,
    evaluations: u64,
    max_evaluations: u64,
}

impl<C: FnMut() -> u64> Meter<C> {
    /// `None` when the clock went back since the last reading.
    fn time<R>(&mut self, run: impl FnOnce() -> R) -> (R, Option<u64>) {
        let start = (self.clock)();
        let result = std::hint::black_box(run());
        let end = (self.clock)();
        let elapsed = end.checked_sub(start).filter(|_| start >= self.previous);
        self.previous = end;
        (result, elapsed)
    }

    /// `None` when the total passes the budget.
    fn count(&mut self, iterations: u64) -> Option<()> {
        self.evaluations = self.evaluations.saturating_add(iterations);
        (self.evaluations <= self.max_evaluations).then_some(())
    }

    fn call<I, O: PartialEq>(
        &mut self,
        target: &mut Implementation<'_, I, O>,
        (input, reference): (&I, &Observation<O>),
        comparator: Option<&Comparator<'_, O>>,
        requested: u32,
        step: Step<'_>,
    ) -> Result<MeasuredSample, BenchFailure<O>> {
        let id = &target.id;
        let failed = |phase: &str, iteration, status, actual| BenchFailure {
            phase: phase.into(),
            case: step.case.into(),
            implementation: id.clone(),
            sample: step.sample,
            iteration,
            status,
            actual,
        };
        let unmeasured = |phase, iteration, reason: &str| {
            let actual = Observation::Unknown {
                reason: reason.into(),
            };
            failed(phase, iteration, Status::Unknown, actual)
        };
        const BUDGET: &str = "iterations exceed max_evaluations";
        const CLOCK: &str = "clock must advance monotonically without overflow";
        if self
            .evaluations
            .checked_add(requested.into())
            .is_none_or(|total| total > self.max_evaluations)
        {
            return Err(unmeasured("budget", 0, BUDGET));
        }
        match &mut target.run {
            Callback::Plain(run) => {
                let mut call_ns = 0_u64;
                for iteration in 0..requested {
                    let (actual, elapsed) = self.time(|| run(std::hint::black_box(input)));
                    self.evaluations += 1;
                    let status = judge(comparator, reference, &actual);
                    if status != Status::Matched {
                        return Err(failed(step.phase, iteration, status, actual));
                    }
                    call_ns = elapsed
                        .and_then(|elapsed| call_ns.checked_add(elapsed))
                        .ok_or_else(|| unmeasured("clock", iteration, CLOCK))?;
                }
                Ok(MeasuredSample {
                    iterations: requested.into(),
                    call_ns,
                    kernel_ns: None,
                    checked: CheckedOutput::Every,
                    spans: vec![],
                })
            }
            Callback::Measured(run) => {
                let (measured, elapsed) = self.time(|| run(std::hint::black_box(input), requested));
                let within_budget = self.count(measured.iterations);
                let status = judge(comparator, reference, &measured.observation);
                if status != Status::Matched {
                    let iteration = match measured.checked {
                        CheckedOutput::Last => measured.iterations.saturating_sub(1),
                        CheckedOutput::Every | CheckedOutput::First => 0,
                    };
                    let iteration = u32::try_from(iteration).unwrap_or(u32::MAX);
                    return Err(failed(step.phase, iteration, status, measured.observation));
                }
                if measured.iterations == 0 {
                    return Err(unmeasured("iterations", 0, "no iteration was executed"));
                }
                within_budget.ok_or_else(|| unmeasured("budget", 0, BUDGET))?;
                Ok(MeasuredSample {
                    iterations: measured.iterations,
                    call_ns: elapsed.ok_or_else(|| unmeasured("clock", 0, CLOCK))?,
                    kernel_ns: Some(measured.elapsed_ns),
                    checked: measured.checked,
                    spans: measured.spans,
                })
            }
        }
    }
}

/// The next request, aimed 20% above the target time and at most ten times the last one.
fn next_iterations(current: u32, elapsed_ns: u64, config: &MeasuredConfig) -> u32 {
    let limit = u128::from(current) * 10;
    let aimed = match elapsed_ns {
        0 => limit,
        elapsed => (u128::from(current) * u128::from(config.target_sample_ns) * 6)
            .div_ceil(u128::from(elapsed) * 5),
    };
    let next = aimed.clamp(u128::from(current) + 1, limit);
    u32::try_from(next)
        .unwrap_or(u32::MAX)
        .min(config.max_iterations)
}

impl<I: Clone, O: Clone + PartialEq> OracleGroup<'_, I, O> {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn bench_measured(
        &mut self,
        config: MeasuredConfig,
    ) -> Result<MeasuredReport<I, O>, Error> {
        let start = std::time::Instant::now();
        self.bench_measured_with_clock(config, || {
            u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
        })
    }

    /// Calibrate the iterations of each target, then compare the time per iteration.
    /// `clock` is a monotonic nanosecond clock for whole calls, read on either basis.
    pub fn bench_measured_with_clock(
        &mut self,
        config: MeasuredConfig,
        clock: impl FnMut() -> u64,
    ) -> Result<MeasuredReport<I, O>, Error> {
        self.validate_measured(&config)?;
        let preflight = self.check()?;
        let mut meter = Meter {
            clock,
            previous: 0,
            evaluations: self.cases.len() as u64 * (self.targets.len() as u64 + 1),
            max_evaluations: config.max_evaluations,
        };
        let mut cases = self
            .cases
            .iter()
            .map(|case| MeasuredCase {
                id: case.id.clone(),
                workload: self.workloads.get(&case.id).cloned(),
                order: vec![],
                measurements: self
                    .target_ids()
                    .into_iter()
                    .map(|id| MeasuredTarget {
                        id,
                        iterations: 0,
                        calibration: vec![],
                        samples: vec![],
                        statistics: None,
                        speedup: None,
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        let mut failure = None;
        if preflight.status == Status::Matched {
            for (index, case) in cases.iter_mut().enumerate() {
                let reference = &preflight.cases[index].reference;
                if let Err(found) = self.measure_case(index, reference, case, &config, &mut meter) {
                    failure = Some(found);
                    break;
                }
            }
        }
        let status = failure
            .as_ref()
            .map_or(preflight.status, |failure| failure.status);
        for case in &mut cases {
            for target in &mut case.measurements {
                target.statistics = summarize(
                    target
                        .samples
                        .iter()
                        .filter_map(|sample| sample.per_iteration_ns(&config.basis))
                        .collect(),
                );
            }
            if status == Status::Matched {
                let baseline = case
                    .measurements
                    .iter()
                    .find(|target| target.id == config.baseline)
                    .and_then(|target| target.statistics.clone());
                for target in &mut case.measurements {
                    target.speedup = median_ratio(baseline.as_ref(), target.statistics.as_ref());
                }
            }
        }
        Ok(MeasuredReport {
            preflight,
            status,
            evaluations: meter.evaluations,
            cases,
            failure,
            config,
        })
    }

    fn validate_measured(&self, config: &MeasuredConfig) -> Result<(), Error> {
        self.validate(true)?;
        if config.samples == 0
            || config.max_iterations == 0
            || config.target_sample_ns == 0
            || config.scope.trim().is_empty()
            || !self
                .targets
                .iter()
                .any(|target| target.id == config.baseline)
        {
            return Err(Error(
                "bench needs positive samples, target time and max_iterations, a scope and a registered target baseline"
                    .into(),
            ));
        }
        if config.basis != TimingBasis::Call
            && let Some(plain) = self
                .targets
                .iter()
                .find(|target| matches!(target.run, Callback::Plain(_)))
        {
            return Err(Error(format!(
                "{:?} reports no kernel time; register it with measured_function or use the call basis",
                plain.id
            )));
        }
        // The least possible run: preflight, warmup, one calibration call and the samples.
        let calls = 2 + u64::from(config.warmup) + u64::from(config.samples);
        let minimum = calls
            .checked_mul(self.targets.len() as u64)
            .and_then(|calls| calls.checked_add(1))
            .and_then(|calls| calls.checked_mul(self.cases.len() as u64))
            .ok_or_else(|| Error("evaluation count overflow".into()))?;
        if minimum > config.max_evaluations {
            return Err(Error(format!(
                "at least {minimum} evaluations exceed max_evaluations"
            )));
        }
        Ok(())
    }

    fn measure_case(
        &mut self,
        index: usize,
        reference: &Observation<O>,
        report: &mut MeasuredCase,
        config: &MeasuredConfig,
        meter: &mut Meter<impl FnMut() -> u64>,
    ) -> Result<(), BenchFailure<O>> {
        let case = &self.cases[index];
        let comparator = self.comparator.as_ref();
        let subject = (&case.input, reference);
        let step = |phase, sample| Step {
            phase,
            case: &case.id,
            sample,
        };
        let no_time = |implementation: &str, sample, elapsed: Option<u64>| BenchFailure {
            phase: "clock".into(),
            case: case.id.clone(),
            implementation: implementation.into(),
            sample,
            iteration: 0,
            status: Status::Unknown,
            actual: Observation::Unknown {
                reason: match elapsed {
                    Some(_) => "the whole sample took 0 ns".into(),
                    None => format!(
                        "no valid time for the basis {}",
                        serde_json::json!(config.basis)
                    ),
                },
            },
        };
        for _ in 0..config.warmup {
            for target in &mut self.targets {
                meter.call(target, subject, comparator, 1, step("warmup", None))?;
            }
        }
        for (target, measurement) in self.targets.iter_mut().zip(&mut report.measurements) {
            let mut requested = 1;
            loop {
                let sample = meter.call(
                    target,
                    subject,
                    comparator,
                    requested,
                    step("calibration", None),
                )?;
                let basis_ns = sample.basis_ns(&config.basis);
                measurement.calibration.push(sample);
                let Some(elapsed) = basis_ns else {
                    return Err(no_time(&target.id, None, None));
                };
                if elapsed >= config.target_sample_ns {
                    break;
                }
                if requested == config.max_iterations {
                    if elapsed == 0 {
                        return Err(no_time(&target.id, None, Some(0)));
                    }
                    break;
                }
                requested = next_iterations(requested, elapsed, config);
            }
            measurement.iterations = requested;
        }
        for sample in 0..config.samples {
            let order = sample_order(self.targets.len(), sample);
            report.order.push(
                order
                    .iter()
                    .map(|target| self.targets[*target].id.clone())
                    .collect(),
            );
            for target in order {
                let measurement = &mut report.measurements[target];
                let target = &mut self.targets[target];
                let measured = meter.call(
                    target,
                    subject,
                    comparator,
                    measurement.iterations,
                    step("sample", Some(sample)),
                )?;
                let elapsed = measured.basis_ns(&config.basis);
                if elapsed.is_none_or(|elapsed| elapsed == 0) {
                    return Err(no_time(&target.id, Some(sample), elapsed));
                }
                measurement.samples.push(measured);
            }
        }
        Ok(())
    }
}
