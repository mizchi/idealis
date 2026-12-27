use crate::{
    BenchReport, CheckReport, ComparatorSpec, Error, MeasuredReport, Status, TimingBasis, Workload,
};
use serde::{Deserialize, Serialize};
use std::io::Write;

/// The times of one bench report without its observations.
/// Rounds, regression checks and scaling read this common form.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Timings {
    pub version: u32,
    pub group: String,
    pub status: Status,
    pub baseline: String,
    pub scope: String,
    pub basis: TimingBasis,
    pub comparator: Option<ComparatorSpec>,
    pub cases: Vec<TimedCase>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimedCase {
    pub id: String,
    /// A fingerprint of the input's JSON, to detect a different input under the same ID.
    /// It is not a cryptographic hash.
    pub input: String,
    pub workload: Option<Workload>,
    /// The order of the targets in each sample.
    pub order: Vec<Vec<String>>,
    pub targets: Vec<TimedTarget>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimedTarget {
    pub id: String,
    /// Time per iteration of each completed sample.
    pub samples_ns: Vec<f64>,
}

impl TimedTarget {
    pub fn median_ns(&self) -> Option<f64> {
        median(&self.samples_ns)
    }

    /// Median absolute deviation of the samples.
    pub fn mad_ns(&self) -> Option<f64> {
        median_absolute_deviation(&self.samples_ns)
    }
}

impl TimedCase {
    pub(crate) fn target(&self, id: &str) -> Option<&TimedTarget> {
        self.targets.iter().find(|target| target.id == id)
    }
}

/// 128-bit FNV-1a over the serialized bytes, without keeping them.
fn fingerprint(input: &impl Serialize) -> String {
    struct Fnv(u128);
    impl Write for Fnv {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            for byte in bytes {
                self.0 = (self.0 ^ u128::from(*byte)).wrapping_mul(0x0100_0000_0000_0000_0000_013b);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hash = Fnv(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d);
    match serde_json::to_writer(&mut hash, input) {
        Ok(()) => format!("{:032x}", hash.0),
        Err(error) => format!("not serializable: {error}"),
    }
}

fn collect<I: Serialize, O>(
    preflight: &CheckReport<I, O>,
    status: Status,
    (baseline, scope, basis): (&str, &str, TimingBasis),
    cases: impl Iterator<Item = (Option<Workload>, Vec<Vec<String>>, Vec<TimedTarget>)>,
) -> Timings {
    Timings {
        version: 1,
        group: preflight.group.clone(),
        status,
        baseline: baseline.into(),
        scope: scope.into(),
        basis,
        comparator: preflight.comparator.clone(),
        cases: preflight
            .cases
            .iter()
            .zip(cases)
            .map(|(checked, (workload, order, targets))| TimedCase {
                id: checked.case.id.clone(),
                input: fingerprint(&checked.case.input),
                workload,
                order,
                targets,
            })
            .collect(),
    }
}

impl<I: Serialize, O> BenchReport<I, O> {
    pub fn timings(&self) -> Timings {
        let iterations = f64::from(self.config.iterations);
        collect(
            &self.preflight,
            self.status,
            (&self.config.baseline, &self.config.scope, TimingBasis::Call),
            self.cases.iter().map(|case| {
                let targets = case.measurements.iter().map(|target| TimedTarget {
                    id: target.id.clone(),
                    samples_ns: target
                        .samples_ns
                        .iter()
                        .map(|sample| *sample as f64 / iterations)
                        .collect(),
                });
                (case.workload.clone(), case.order.clone(), targets.collect())
            }),
        )
    }
}

impl<I: Serialize, O> MeasuredReport<I, O> {
    pub fn timings(&self) -> Timings {
        let basis = &self.config.basis;
        collect(
            &self.preflight,
            self.status,
            (&self.config.baseline, &self.config.scope, basis.clone()),
            self.cases.iter().map(|case| {
                let targets = case.measurements.iter().map(|target| TimedTarget {
                    id: target.id.clone(),
                    samples_ns: target
                        .samples
                        .iter()
                        .filter_map(|sample| sample.per_iteration_ns(basis))
                        .collect(),
                });
                (case.workload.clone(), case.order.clone(), targets.collect())
            }),
        )
    }
}

pub(crate) fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    let upper = *sorted.get(middle)?;
    Some(if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + upper) / 2.0
    } else {
        upper
    })
}

/// The median of the absolute deviations from the median, without a normality factor.
pub(crate) fn median_absolute_deviation(values: &[f64]) -> Option<f64> {
    let center = median(values)?;
    let deviations = values
        .iter()
        .map(|value| (value - center).abs())
        .collect::<Vec<_>>();
    median(&deviations)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedConfig {
    /// Confidence level of the interval, between 0 and 1.
    pub confidence: f64,
    pub resamples: u32,
    pub seed: u64,
    /// No interval is reported below this number of pairs.
    pub min_pairs: u32,
}

impl Default for PairedConfig {
    fn default() -> Self {
        Self {
            confidence: 0.95,
            resamples: 5000,
            seed: 1,
            min_pairs: 10,
        }
    }
}

/// One sample in which both the baseline and the target were timed.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub round: usize,
    pub sample: usize,
    pub baseline_first: bool,
    pub baseline_ns: f64,
    pub target_ns: f64,
    pub speedup: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExcludedRound {
    pub round: usize,
    pub reason: String,
}

/// A percentile bootstrap interval of the median paired speedup.
/// Each resample draws rounds with replacement, then pairs inside each drawn round.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub low: f64,
    pub high: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PairedSummary {
    pub group: String,
    pub case: String,
    pub baseline: String,
    pub target: String,
    pub config: PairedConfig,
    pub pairs: Vec<Pair>,
    pub excluded_rounds: Vec<ExcludedRound>,
    /// Samples of included rounds without a positive time for both sides.
    pub excluded_pairs: u64,
    pub median_speedup: Option<f64>,
    pub mad: Option<f64>,
    /// Medians split by which side ran first, to show an order effect.
    pub baseline_first_median: Option<f64>,
    pub target_first_median: Option<f64>,
    /// `None` when there are fewer than `min_pairs` pairs.
    pub interval: Option<Interval>,
}

/// Summarize the ratio of the baseline to `target` within each sample of each round.
/// Rounds that failed or ran under other conditions than the first matched round are excluded.
pub fn paired(
    rounds: &[Timings],
    case: &str,
    target: &str,
    config: &PairedConfig,
) -> Result<PairedSummary, Error> {
    if !(config.confidence > 0.0 && config.confidence < 1.0) || config.resamples == 0 {
        return Err(Error(
            "a paired summary needs a confidence between 0 and 1 and positive resamples".into(),
        ));
    }
    let Some(first) = rounds.first() else {
        return Err(Error("a paired summary needs at least one round".into()));
    };
    let standard = rounds
        .iter()
        .find(|round| round.status == Status::Matched)
        .unwrap_or(first);
    let find = |round: &Timings| round.cases.iter().position(|one| one.id == case);
    let input = |round: &Timings| find(round).map(|index| round.cases[index].input.clone());
    if find(standard).is_none_or(|index| standard.cases[index].target(target).is_none()) {
        return Err(Error(format!("no target {target:?} in case {case:?}")));
    }
    let mut summary = PairedSummary {
        group: standard.group.clone(),
        case: case.into(),
        baseline: standard.baseline.clone(),
        target: target.into(),
        config: config.clone(),
        pairs: vec![],
        excluded_rounds: vec![],
        excluded_pairs: 0,
        median_speedup: None,
        mad: None,
        baseline_first_median: None,
        target_first_median: None,
        interval: None,
    };
    for (number, round) in rounds.iter().enumerate() {
        let reason = if round.status != Status::Matched {
            Some("the round did not match the reference")
        } else if (&round.group, &round.baseline) != (&standard.group, &standard.baseline) {
            Some("the group or the baseline differs")
        } else if (&round.scope, &round.basis, &round.comparator)
            != (&standard.scope, &standard.basis, &standard.comparator)
        {
            Some("the timing scope or the comparator differs")
        } else if input(round) != input(standard) {
            Some("the input differs")
        } else {
            None
        };
        if let Some(reason) = reason {
            summary.excluded_rounds.push(ExcludedRound {
                round: number,
                reason: reason.into(),
            });
            continue;
        }
        let case = &round.cases[find(round).expect("equal inputs imply the case")];
        let samples = |id| case.target(id).map_or(&[][..], |target| &target.samples_ns);
        let (baseline, measured) = (samples(&round.baseline), samples(target));
        for sample in 0..baseline.len().max(measured.len()) {
            let position = |id: &str| {
                let order = case.order.get(sample)?;
                order.iter().position(|one| one == id)
            };
            let times = baseline.get(sample).zip(measured.get(sample));
            match times.zip(position(&round.baseline).zip(position(target))) {
                Some(((baseline_ns, target_ns), (baseline_at, target_at)))
                    if *baseline_ns > 0.0 && *target_ns > 0.0 =>
                {
                    summary.pairs.push(Pair {
                        round: number,
                        sample,
                        baseline_first: baseline_at < target_at,
                        baseline_ns: *baseline_ns,
                        target_ns: *target_ns,
                        speedup: baseline_ns / target_ns,
                    });
                }
                _ => summary.excluded_pairs += 1,
            }
        }
    }
    let speedups = |keep: &dyn Fn(&Pair) -> bool| {
        let kept = summary.pairs.iter().filter(|pair| keep(pair));
        kept.map(|pair| pair.speedup).collect::<Vec<_>>()
    };
    let all = speedups(&|_| true);
    let baseline_first_median = median(&speedups(&|pair| pair.baseline_first));
    let target_first_median = median(&speedups(&|pair| !pair.baseline_first));
    summary.interval = (!all.is_empty() && all.len() >= config.min_pairs as usize)
        .then(|| bootstrap(&summary.pairs, config));
    summary.median_speedup = median(&all);
    summary.mad = median_absolute_deviation(&all);
    summary.baseline_first_median = baseline_first_median;
    summary.target_first_median = target_first_median;
    Ok(summary)
}

fn bootstrap(pairs: &[Pair], config: &PairedConfig) -> Interval {
    let rounds = pairs
        .chunk_by(|a, b| a.round == b.round)
        .collect::<Vec<_>>();
    // SplitMix64: the interval must be the same on every platform.
    let mut state = config.seed;
    let mut choose = |length: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((u128::from(value ^ (value >> 31)) * length as u128) >> 64) as usize
    };
    let mut medians = (0..config.resamples)
        .map(|_| {
            let mut drawn = Vec::with_capacity(pairs.len());
            for _ in 0..rounds.len() {
                let round = rounds[choose(rounds.len())];
                drawn.extend((0..round.len()).map(|_| round[choose(round.len())].speedup));
            }
            median(&drawn).expect("rounds are not empty")
        })
        .collect::<Vec<_>>();
    medians.sort_by(f64::total_cmp);
    let last = (medians.len() - 1) as f64;
    let tail = (1.0 - config.confidence) / 2.0;
    Interval {
        low: medians[(tail * last).floor() as usize],
        high: medians[((1.0 - tail) * last).ceil() as usize],
    }
}
