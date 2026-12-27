use roracle::{
    CheckedOutput, Measured, MeasuredConfig, MeasuredReport, Observation, OracleGroup, Status,
    TimingBasis,
};
use std::cell::Cell;

fn config(basis: TimingBasis) -> MeasuredConfig {
    MeasuredConfig {
        baseline: "slow".into(),
        basis,
        samples: 3,
        warmup: 1,
        target_sample_ns: 1000,
        max_iterations: 1 << 20,
        ..MeasuredConfig::default()
    }
}

/// A kernel that takes `per_ns` for each iteration.
fn kernel(per_ns: u64) -> impl FnMut(&u32, u32) -> Measured<u32> {
    move |input, iterations| Measured {
        observation: Observation::value(input + 1),
        elapsed_ns: per_ns * u64::from(iterations),
        iterations: iterations.into(),
        checked: CheckedOutput::Last,
    }
}

fn group<'a>(target: impl FnMut(&u32, u32) -> Measured<u32> + 'a) -> OracleGroup<'a, u32, u32> {
    let mut group = OracleGroup::new("measured");
    group
        .case("one", 1)
        .reference("oracle", |input| Observation::value(input + 1))
        .measured_function("slow", kernel(100))
        .measured_function("target", target);
    group
}

fn ticking(step: u64) -> impl FnMut() -> u64 {
    let mut now = 0;
    move || {
        now += step;
        now
    }
}

fn failed(report: &MeasuredReport<u32, u32>, phase: &str, status: Status) {
    assert_eq!(report.status, status);
    let failure = report.failures().next().unwrap();
    assert_eq!((failure.phase, failure.status), (phase, status));
    assert!(
        report
            .cases
            .iter()
            .flat_map(|case| &case.measurements)
            .all(|measurement| measurement.speedup.is_none())
    );
}

#[test]
fn different_iteration_counts_are_compared_per_iteration() {
    let report = group(kernel(5))
        .bench_measured_with_clock(config(TimingBasis::Kernel), ticking(1))
        .unwrap();
    report.assert_matched();
    let [slow, target] = &report.cases[0].measurements[..] else {
        panic!("two targets")
    };
    assert!(target.iterations > slow.iterations);
    for (measurement, per_ns) in [(slow, 100), (target, 5)] {
        assert_eq!(measurement.samples.len(), 3);
        for sample in &measurement.samples {
            assert_eq!(sample.iterations, u64::from(measurement.iterations));
            assert_eq!(sample.kernel_ns, Some(per_ns * sample.iterations));
            assert!(sample.kernel_ns.unwrap() >= 1000);
            assert_eq!(sample.call_ns, 1);
            assert_eq!(sample.checked, CheckedOutput::Last);
        }
        assert_eq!(
            measurement.statistics.as_ref().unwrap().median_ns,
            per_ns as f64
        );
    }
    assert_eq!(target.speedup, Some(20.0));
    let text = serde_json::to_string(&report).unwrap();
    let decoded: MeasuredReport<u32, u32> = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded.config.basis, TimingBasis::Kernel);
}

#[test]
fn averages_below_one_nanosecond_are_kept() {
    let report = group(|input, iterations| Measured {
        observation: Observation::value(input + 1),
        elapsed_ns: u64::from(iterations / 4),
        iterations: iterations.into(),
        checked: CheckedOutput::Last,
    })
    .bench_measured_with_clock(config(TimingBasis::Kernel), ticking(1))
    .unwrap();
    report.assert_matched();
    let median = report.cases[0].measurements[1]
        .statistics
        .as_ref()
        .unwrap()
        .median_ns;
    assert!((0.2..0.3).contains(&median), "{median}");
}

#[test]
fn call_basis_times_plain_and_measured_functions_with_the_host_clock() {
    let mut group = group(kernel(5));
    group.test_function("plain", |input| Observation::value(input + 1));
    assert!(
        group
            .bench_measured_with_clock(config(TimingBasis::Kernel), || panic!("must not time"))
            .is_err()
    );
    let report = group
        .bench_measured_with_clock(config(TimingBasis::Call), ticking(400))
        .unwrap();
    report.assert_matched();
    let plain = &report.cases[0].measurements[2];
    assert_eq!(plain.statistics.as_ref().unwrap().median_ns, 400.0);
    assert!(plain.samples.iter().all(|sample| {
        sample.kernel_ns.is_none()
            && sample.checked == CheckedOutput::Every
            && sample.call_ns == 400 * sample.iterations
    }));
}

#[test]
fn the_iteration_cap_holds_for_a_fixed_duration() {
    let mut limited = config(TimingBasis::Kernel);
    limited.max_iterations = 50;
    let seen = Cell::new(0);
    let report = group(|input, iterations| {
        seen.set(seen.get().max(iterations));
        Measured {
            observation: Observation::value(input + 1),
            elapsed_ns: 7,
            iterations: iterations.into(),
            checked: CheckedOutput::Last,
        }
    })
    .bench_measured_with_clock(limited, ticking(1))
    .unwrap();
    report.assert_matched();
    assert_eq!(seen.get(), 50);
    assert_eq!(report.cases[0].measurements[1].iterations, 50);
}

#[test]
fn zero_time_zero_iterations_and_overflow_give_no_ratio() {
    for (elapsed_ns, reported, phase) in [
        (0, None, "clock"),
        (10, Some(0), "iterations"),
        (10, Some(u64::MAX), "budget"),
    ] {
        let mut limited = config(TimingBasis::Kernel);
        limited.max_iterations = 100;
        let report = group(move |input, iterations| Measured {
            observation: Observation::value(input + 1),
            elapsed_ns,
            iterations: reported.unwrap_or(iterations.into()),
            checked: CheckedOutput::Last,
        })
        .bench_measured_with_clock(limited, ticking(1))
        .unwrap();
        failed(&report, phase, Status::Unknown);
    }
}

#[test]
fn a_backwards_host_clock_is_unknown() {
    let mut now = 1000;
    let report = group(kernel(5))
        .bench_measured_with_clock(config(TimingBasis::Kernel), || {
            now -= 1;
            now
        })
        .unwrap();
    failed(&report, "clock", Status::Unknown);
}

#[test]
fn the_budget_counts_inner_iterations() {
    let mut limited = config(TimingBasis::Kernel);
    limited.max_evaluations = 60;
    let report = group(kernel(5))
        .bench_measured_with_clock(limited.clone(), ticking(1))
        .unwrap();
    failed(&report, "budget", Status::Unknown);
    assert!(report.evaluations <= 60);
    limited.max_evaluations = 5;
    let mut never = OracleGroup::new("never");
    never
        .case("one", 1)
        .reference("oracle", |_| panic!("must not run"))
        .measured_function("slow", kernel(1));
    assert!(
        never
            .bench_measured_with_clock(limited, || panic!("must not time"))
            .is_err()
    );
}

#[test]
fn a_mismatch_in_any_phase_keeps_the_failing_value() {
    // Calls: 1 preflight, 2 warmup, 3.. calibration; later ones are samples.
    let run = |bad_from: u32| {
        let calls = Cell::new(0);
        group(move |input, iterations| {
            calls.set(calls.get() + 1);
            Measured {
                observation: Observation::value(input + if calls.get() < bad_from { 1 } else { 2 }),
                elapsed_ns: 2000,
                iterations: iterations.into(),
                checked: CheckedOutput::Last,
            }
        })
        .bench_measured_with_clock(config(TimingBasis::Kernel), ticking(1))
        .unwrap()
    };
    for (bad_from, phase) in [
        (1, "preflight"),
        (2, "warmup"),
        (3, "calibration"),
        (5, "sample"),
    ] {
        let report = run(bad_from);
        failed(&report, phase, Status::Mismatch);
        let failure = report.failures().next().unwrap();
        assert_eq!(failure.implementation, "target");
        assert_eq!(failure.expected, &Observation::value(2));
        assert_eq!(failure.actual, &Observation::value(3));
    }
}

#[test]
fn measured_functions_also_work_with_check_replay_and_the_fixed_bench() {
    let mut group = group(kernel(5));
    let saved = group.check().unwrap();
    group.replay(&saved).unwrap().assert_matched();
    let config = roracle::BenchConfig {
        baseline: "slow".into(),
        ..Default::default()
    };
    group
        .bench_with_clock(config, ticking(1))
        .unwrap()
        .assert_matched();
}
