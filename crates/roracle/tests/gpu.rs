//! Device timings with fixed timestamps. Real devices run in evals/experiments/roracle-gpu.
use roracle::{
    CheckedOutput, Measured, MeasuredConfig, MeasuredReport, Observation, OracleGroup, Span,
    Status, TimingBasis, covered_ns,
};

fn span(name: &str, clock: &str, start_ns: u64, end_ns: u64) -> Span {
    Span {
        name: name.into(),
        clock: clock.into(),
        start_ns,
        end_ns,
    }
}

/// Submission, waiting and readback overlap the device work.
fn run(device_ns: Option<u64>, lost: bool) -> MeasuredReport<u32, u32> {
    let mut group = OracleGroup::new("gpu");
    let kernel = move |scale: u64, device: Option<u64>, lost: bool| {
        move |input: &u32, iterations: u32| {
            let n = u64::from(iterations);
            let mut spans = vec![
                span("submit", "host", 0, 10),
                span("wait", "host", 10, 500 * n),
                span("readback", "host", 400 * n, 600 * n),
                span("total", "host", 0, 600 * n),
            ];
            if let Some(device) = device {
                spans.push(span("device", "gpu", 7_000, 7_000 + device * scale * n));
            }
            Measured {
                observation: if lost {
                    Observation::Error {
                        message: "device lost".into(),
                    }
                } else {
                    Observation::value(input * 2)
                },
                spans,
                ..Measured::new(Observation::value(0), 600 * n, n, CheckedOutput::Last)
            }
        }
    };
    group
        .case("one", 1)
        .reference("oracle", |input| Observation::value(input * 2))
        .measured_function("slow", kernel(2, Some(100), false))
        .measured_function("fast", kernel(1, device_ns, lost));
    let mut now = 0;
    group
        .bench_measured_with_clock(
            MeasuredConfig {
                baseline: "slow".into(),
                basis: TimingBasis::Span("device".into()),
                samples: 2,
                target_sample_ns: 1000,
                ..MeasuredConfig::default()
            },
            || {
                now += 1;
                now
            },
        )
        .unwrap()
}

#[test]
fn the_device_span_alone_decides_the_ratio() {
    let report = run(Some(100), false);
    report.assert_matched();
    let fast = &report.cases[0].measurements[1];
    assert_eq!(fast.speedup, Some(2.0));
    assert_eq!(fast.statistics.as_ref().unwrap().median_ns, 100.0);
    assert_eq!(fast.samples[0].spans.len(), 5);
    let text = serde_json::to_string(&report).unwrap();
    let decoded: MeasuredReport<u32, u32> = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded.config.basis, TimingBasis::Span("device".into()));
}

#[test]
fn a_missing_timestamp_is_not_replaced_by_host_time() {
    let report = run(None, false);
    assert_eq!(report.status, Status::Unknown);
    let failure = report.failures().next().unwrap();
    assert_eq!((failure.phase, failure.implementation), ("clock", "fast"));
    assert!(
        report.cases[0]
            .measurements
            .iter()
            .all(|one| one.speedup.is_none())
    );
}

#[test]
fn a_lost_device_gives_no_ratio() {
    let report = run(Some(100), true);
    assert_eq!(report.status, Status::Error);
    assert!(
        report.cases[0]
            .measurements
            .iter()
            .all(|one| one.speedup.is_none())
    );
}

#[test]
fn overlapping_spans_are_counted_once_and_clocks_are_not_mixed() {
    let spans = [
        span("submit", "host", 0, 10),
        span("wait", "host", 5, 50),
        span("readback", "host", 60, 70),
        span("device", "gpu", 0, 1000),
    ];
    assert_eq!(covered_ns(&spans, "host"), Some(60));
    assert_eq!(covered_ns(&spans, "gpu"), Some(1000));
    assert_eq!(covered_ns(&spans, "other"), None);
    assert_eq!(covered_ns(&[span("bad", "host", 5, 1)], "host"), None);
}
