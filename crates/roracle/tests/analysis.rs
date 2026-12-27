//! Workloads, paired statistics, provenance and regression checks on fixed durations.
use roracle::{
    BenchConfig, BenchReport, ConditionState, Observation, OracleGroup, PairedConfig, Provenance,
    Purpose, Recorded, RegressionConfig, RegressionStatus, Status, Timings, Verdict, Versioned,
    Workload, compare_performance, paired, scaling,
};

type Report = BenchReport<u64, u64>;

/// Bench two targets whose sample durations come from the given tables.
fn bench(cases: &[(&str, u64, Option<Workload>)], a: &[u64], b: &[u64]) -> Report {
    let turn = std::cell::Cell::new(0);
    let mut group = OracleGroup::new("g");
    for (id, input, workload) in cases {
        match workload {
            Some(workload) => group.sized_case(*id, *input, workload.clone()),
            None => group.case(*id, *input),
        };
    }
    group
        .reference("oracle", |input| Observation::value(*input))
        .test_function("a", |input| {
            turn.set(0);
            Observation::value(*input)
        })
        .test_function("b", |input| {
            turn.set(1);
            Observation::value(*input)
        });
    let samples = a.len();
    let (mut now, mut reads) = (0, 0_usize);
    let mut used = [0_usize; 2];
    let config = BenchConfig {
        baseline: "a".into(),
        samples: samples as u32,
        warmup: 0,
        ..BenchConfig::default()
    };
    group
        .bench_with_clock(config, || {
            reads += 1;
            if reads.is_multiple_of(2) {
                let target = turn.get();
                let table = [a, b][target];
                now += table[used[target] % samples];
                used[target] += 1;
            }
            now
        })
        .unwrap()
}

fn timings(a: &[u64], b: &[u64]) -> Timings {
    bench(&[("one", 1, None)], a, b).timings()
}

#[test]
fn pairs_use_the_same_sample_and_keep_the_order() {
    let summary = paired(
        &[timings(&[100, 200, 300, 400], &[50, 100, 100, 100])],
        "one",
        "b",
        &PairedConfig::default(),
    )
    .unwrap();
    let speedups: Vec<_> = summary.pairs.iter().map(|pair| pair.speedup).collect();
    assert_eq!(speedups, [2.0, 2.0, 3.0, 4.0]);
    let first: Vec<_> = summary
        .pairs
        .iter()
        .map(|pair| pair.baseline_first)
        .collect();
    assert_eq!(first, [true, false, false, true]);
    assert_eq!(summary.median_speedup, Some(2.5));
    // Deviations 0.5, 0.5, 0.5 and 1.5.
    assert_eq!(summary.mad, Some(0.5));
    assert_eq!(summary.baseline_first_median, Some(3.0));
    assert_eq!(summary.target_first_median, Some(2.5));
    // Four pairs are below min_pairs.
    assert!(summary.interval.is_none());
}

#[test]
fn an_outlier_and_a_slow_round_do_not_move_the_paired_median() {
    let quiet = timings(&[100; 10], &[50; 10]);
    // The machine is three times slower in this round, for both.
    let loaded = timings(&[300; 10], &[150; 10]);
    let mut spike = [50; 10];
    spike[4] = 50_000;
    let outlier = timings(&[100; 10], &spike);
    let rounds = [quiet, loaded, outlier];
    let config = PairedConfig::default();
    let summary = paired(&rounds, "one", "b", &config).unwrap();
    assert_eq!(summary.pairs.len(), 30);
    assert_eq!(summary.median_speedup, Some(2.0));
    let interval = summary.interval.as_ref().unwrap();
    assert!(interval.low <= 2.0 && interval.high >= 2.0);
    assert_eq!(paired(&rounds, "one", "b", &config).unwrap(), summary);
}

#[test]
fn the_interval_covers_the_spread_and_depends_only_on_the_seed() {
    let b: Vec<u64> = (0..20).map(|index| 40 + index).collect();
    let rounds = [timings(&[100; 20], &b)];
    let run = |seed| {
        let config = PairedConfig {
            seed,
            ..PairedConfig::default()
        };
        paired(&rounds, "one", "b", &config)
            .unwrap()
            .interval
            .unwrap()
    };
    let interval = run(1);
    assert!(interval.low < interval.high);
    assert!(interval.low > 100.0 / 59.0 && interval.high < 100.0 / 40.0);
    assert_eq!(run(1), interval);
}

#[test]
fn failed_or_different_rounds_and_missing_samples_are_excluded() {
    let good = timings(&[100; 10], &[50; 10]);
    let mut failed = good.clone();
    failed.status = Status::Mismatch;
    let mut other_input = good.clone();
    other_input.cases[0].input = "other".into();
    let mut missing = good.clone();
    missing.cases[0].targets[1].samples_ns.truncate(7);
    let summary = paired(
        &[failed, good.clone(), other_input, missing],
        "one",
        "b",
        &PairedConfig::default(),
    )
    .unwrap();
    assert_eq!(summary.pairs.len(), 17);
    assert_eq!(summary.excluded_pairs, 3);
    let rounds: Vec<_> = summary
        .excluded_rounds
        .iter()
        .map(|one| one.round)
        .collect();
    assert_eq!(rounds, [0, 2]);
    let mut only_failed = good;
    only_failed.status = Status::Error;
    let none = paired(&[only_failed], "one", "b", &PairedConfig::default()).unwrap();
    assert_eq!((none.median_speedup, none.interval), (None, None));
    assert!(paired(&[], "one", "b", &PairedConfig::default()).is_err());
}

#[test]
fn throughput_and_growth_follow_the_declared_workload() {
    let report = bench(
        &[
            ("large", 3, Some(Workload::bytes(4000))),
            ("empty", 0, Some(Workload::bytes(0))),
            ("small", 1, Some(Workload::bytes(1000))),
            ("matrix", 4, Some(Workload::square_matrix(8))),
            ("plain", 5, None),
        ],
        &[1000],
        &[500],
    );
    let rows = scaling(&report.timings()).unwrap();
    let b: Vec<_> = rows.iter().filter(|row| row.target == "b").collect();
    let ids: Vec<_> = b.iter().map(|row| &*row.case).collect();
    // Grouped by unit and sorted by size. The case without a workload is left out.
    assert_eq!(ids, ["empty", "small", "large", "matrix"]);
    assert_eq!(b[0].amount_per_second, None);
    assert_eq!(b[1].amount_per_second, Some(2e9));
    assert_eq!(b[1].speedup, Some(2.0));
    assert!(b[1].growth.is_none(), "no ratio from an empty input");
    let growth = b[2].growth.as_ref().unwrap();
    assert_eq!((growth.size_ratio, growth.time_ratio), (4.0, 1.0));
    assert_eq!(growth.exponent, 0.0);
    assert_eq!(
        (b[3].workload.amount, &*b[3].workload.amount_unit),
        (64, "element")
    );
    let mut failed = report.timings();
    failed.status = Status::Mismatch;
    assert!(scaling(&failed).is_err());
}

#[test]
fn growth_reports_the_observed_exponent_and_a_crossover() {
    let mut timings = bench(
        &[
            ("n10", 1, Some(Workload::elements(10))),
            ("n100", 2, Some(Workload::elements(100))),
        ],
        &[100],
        &[100],
    )
    .timings();
    // a grows with the square of the size; b starts slower and ends faster.
    timings.cases[0].targets[0].samples_ns = vec![100.0];
    timings.cases[1].targets[0].samples_ns = vec![10_000.0];
    timings.cases[0].targets[1].samples_ns = vec![200.0];
    timings.cases[1].targets[1].samples_ns = vec![2_000.0];
    let rows = scaling(&timings).unwrap();
    let growth = |target: &str| {
        let row = rows
            .iter()
            .find(|row| row.target == target && row.case == "n100")
            .unwrap();
        row.growth.clone().unwrap()
    };
    assert!((growth("a").exponent - 2.0).abs() < 1e-12);
    assert!((growth("b").exponent - 1.0).abs() < 1e-12);
    assert!(growth("b").crossed_baseline && !growth("a").crossed_baseline);
}

#[test]
fn workloads_stay_out_of_reports_that_do_not_use_them() {
    let plain = serde_json::to_string(&bench(&[("one", 1, None)], &[1], &[1])).unwrap();
    assert!(!plain.contains("workload"));
    let sized = bench(&[("one", 1, Some(Workload::elements(3)))], &[1], &[1]);
    let text = serde_json::to_string(&sized).unwrap();
    let decoded: Report = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded.cases[0].workload, Some(Workload::elements(3)));
}

fn provenance() -> Provenance {
    Provenance {
        seed: Some("7".into()),
        generator: Some(Versioned::new("maps", "1")),
        inputs: Some(Versioned::new("corpus", "3")),
        git_sha: Some("abc".into()),
        os: Some("linux".into()),
        cpu: Some("cpu-1".into()),
        compiler: Some("rustc 1".into()),
        ..Provenance::default()
    }
}

#[test]
fn old_reports_load_without_provenance_and_new_ones_round_trip() {
    let report = bench(&[("one", 1, None)], &[1], &[1]);
    let bare = serde_json::to_string(&report).unwrap();
    let old: Recorded<Report> = Recorded::from_json(&bare).unwrap();
    assert_eq!(old.provenance, Provenance::default());
    let recorded = Recorded::new(provenance(), report);
    let text = serde_json::to_string(&recorded).unwrap();
    assert!(!text.contains("driver"), "unrecorded fields are left out");
    let new: Recorded<Report> = Recorded::from_json(&text).unwrap();
    assert_eq!(new.provenance, provenance());
    let future = text.replacen("\"version\":1", "\"version\":9", 1);
    assert!(Recorded::<Report>::from_json(&future).is_err());
}

#[test]
fn input_and_performance_conditions_differ() {
    let mut other = provenance();
    other.cpu = Some("cpu-2".into());
    other.git_sha = Some("def".into());
    other.os = None;
    let fields = |purpose, state| -> Vec<_> {
        provenance()
            .differences(&other, purpose)
            .into_iter()
            .filter(|one| one.state == state)
            .map(|one| one.field)
            .collect()
    };
    assert!(fields(Purpose::SameInputs, ConditionState::Different).is_empty());
    assert_eq!(
        fields(Purpose::SamePerformance, ConditionState::Different),
        ["cpu"]
    );
    assert_eq!(
        fields(Purpose::SamePerformance, ConditionState::Missing),
        ["os"]
    );
    assert!(
        fields(Purpose::SamePerformance, ConditionState::Unrecorded).contains(&"runtime".into())
    );
    assert_eq!(
        fields(Purpose::Everything, ConditionState::Different),
        ["git_sha", "cpu"]
    );
}

fn record(timings: Timings) -> Vec<Recorded<Timings>> {
    vec![Recorded::new(provenance(), timings)]
}
fn check(before: Timings, after: Timings) -> (RegressionStatus, Vec<Verdict>, Vec<String>) {
    let report = compare_performance(
        &record(before),
        &record(after),
        &RegressionConfig::default(),
    )
    .unwrap();
    let verdicts = report.rows.iter().map(|row| row.verdict).collect();
    (report.status, verdicts, report.slower_overall)
}

#[test]
fn separates_improvement_regression_and_a_slowdown_of_both() {
    let base = || timings(&[1000; 10], &[500; 10]);
    let same = check(base(), base());
    assert_eq!(same.0, RegressionStatus::Passed);
    let faster = check(base(), timings(&[1000; 10], &[300; 10]));
    assert_eq!(
        (faster.0, faster.1),
        (
            RegressionStatus::Passed,
            vec![Verdict::Unchanged, Verdict::Improved]
        )
    );
    let slower = check(base(), timings(&[1000; 10], &[800; 10]));
    assert_eq!(
        (slower.0, slower.1),
        (
            RegressionStatus::Regressed,
            vec![Verdict::Unchanged, Verdict::Regressed]
        )
    );
    assert!(slower.2.is_empty());
    // The speedup is still 2, but both targets are twice as slow.
    let both = check(base(), timings(&[2000; 10], &[1000; 10]));
    assert_eq!(both.0, RegressionStatus::Regressed);
    assert_eq!(both.2, ["g/one"]);
}

#[test]
fn a_change_must_pass_both_thresholds() {
    let config = RegressionConfig {
        relative: 0.1,
        absolute_ns: 100.0,
        ..RegressionConfig::default()
    };
    let verdict = |before: u64, after: u64| {
        let one = |ns| record(timings(&[ns; 10], &[ns; 10]));
        compare_performance(&one(before), &one(after), &config)
            .unwrap()
            .rows[0]
            .verdict
    };
    assert_eq!(verdict(100, 150), Verdict::Unchanged);
    assert_eq!(verdict(10_000, 10_500), Verdict::Unchanged);
    assert_eq!(verdict(1000, 1100), Verdict::Regressed);
}

#[test]
fn noise_few_samples_and_other_conditions_are_undecided() {
    let base = || timings(&[1000; 10], &[500; 10]);
    let noisy: Vec<u64> = (0..10)
        .map(|index| if index % 2 == 0 { 500 } else { 5000 })
        .collect();
    let (status, verdicts, _) = check(base(), timings(&[1000; 10], &noisy));
    assert_eq!(
        (status, verdicts[1]),
        (RegressionStatus::Undecided, Verdict::Undecided)
    );
    assert_eq!(
        check(timings(&[1; 3], &[1; 3]), base()).0,
        RegressionStatus::Undecided
    );
    let mut other = record(base());
    other[0].provenance.cpu = Some("cpu-2".into());
    let report =
        compare_performance(&record(base()), &other, &RegressionConfig::default()).unwrap();
    assert_eq!(report.status, RegressionStatus::Undecided);
    assert!(
        report.rows[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("cpu"))
    );
    let mut other_input = base();
    other_input.cases[0].input = "x".into();
    assert_eq!(check(base(), other_input).1[0], Verdict::Incomparable);
}

#[test]
fn wrong_results_and_missing_cases_are_not_regressions() {
    let base = || timings(&[1000; 10], &[500; 10]);
    let mut failed = base();
    failed.status = Status::Mismatch;
    let (status, verdicts, _) = check(base(), failed);
    assert_eq!(
        (status, verdicts[0]),
        (RegressionStatus::Failed, Verdict::Failed)
    );
    let mut fewer = base();
    fewer.cases[0].targets.pop();
    assert_eq!(
        check(base(), fewer.clone()).1,
        [Verdict::Unchanged, Verdict::Removed]
    );
    assert_eq!(check(fewer, base()).1, [Verdict::Unchanged, Verdict::Added]);
    // Rows are matched by identity, not by position.
    let mut reordered = base();
    reordered.cases[0].targets.reverse();
    assert_eq!(check(base(), reordered).0, RegressionStatus::Passed);
    let empty = compare_performance(&[], &[], &RegressionConfig::default()).unwrap();
    assert_eq!(empty.status, RegressionStatus::Undecided);
    let twice = [record(base()), record(base())].concat();
    assert!(compare_performance(&twice, &record(base()), &RegressionConfig::default()).is_err());
}
