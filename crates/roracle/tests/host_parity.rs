//! Reports that the TypeScript adapter must reproduce on the same clock.
//! tests/roracle-js/fixture.ts in the repository defines the same group.
use roracle::{
    CheckedOutput, Measured, MeasuredConfig, MeasuredReport, Observation, OracleGroup, Span,
    TimingBasis, Workload,
};
use serde_json::{Value, json};
use std::cell::Cell;

const SCENARIOS: [&str; 6] = [
    "matched",
    "mismatch",
    "zero",
    "backwards",
    "budget",
    "missing-span",
];

fn run(scenario: &str) -> MeasuredReport<u64, (f64, String)> {
    let now = Cell::new(0_u64);
    let calls = Cell::new(0);
    let value = |half: f64| Observation::value((half, "é".to_string()));
    let target = |id: &'static str, cost: u64| {
        let (now, calls) = (&now, &calls);
        move |input: &u64, iterations: u32| {
            calls.set(calls.get() + 1);
            let start = now.get();
            let kernel = start + 5;
            let end = match scenario {
                "zero" => kernel,
                _ => kernel + cost * input * u64::from(iterations),
            };
            now.set(end + 3);
            let span = |name: &str, start_ns, end_ns| Span {
                name: name.into(),
                clock: "host".into(),
                start_ns,
                end_ns,
            };
            let mut spans = vec![span("copy", start, kernel)];
            if scenario != "missing-span" || id != "fast" {
                spans.push(span("kernel", kernel, end));
            }
            spans.push(span("total", start, end + 3));
            let wrong = scenario == "mismatch" && id == "fast" && calls.get() > 14;
            let half = if wrong { -1.0 } else { *input as f64 * 0.5 };
            Measured {
                spans,
                ..Measured::new(
                    value(half),
                    end - kernel,
                    iterations.into(),
                    CheckedOutput::Last,
                )
            }
        }
    };
    let mut group = OracleGroup::new("host-parity");
    group
        .sized_case("one", 1, Workload::elements(1))
        .sized_case("three", 3, Workload::elements(3))
        .reference("oracle", |input: &u64| value(*input as f64 * 0.5))
        .measured_function("slow", target("slow", 100))
        .measured_function("fast", target("fast", 40));
    let config = MeasuredConfig {
        baseline: "slow".into(),
        basis: match scenario {
            "missing-span" => TimingBasis::Span("kernel".into()),
            _ => TimingBasis::Kernel,
        },
        samples: 3,
        target_sample_ns: 1000,
        max_iterations: 64,
        max_evaluations: if scenario == "budget" { 90 } else { 10_000 },
        ..MeasuredConfig::default()
    };
    group
        .bench_measured_with_clock(config, || {
            let read = now.get();
            now.set(if scenario == "backwards" && calls.get() > 6 {
                read - 1
            } else {
                read + 1
            });
            read
        })
        .unwrap()
}

/// Set RORACLE_WRITE_FIXTURE to write the file again after an intended change.
#[test]
fn reports_equal_the_fixture_that_the_typescript_adapter_reads() {
    let mut reports = serde_json::Map::new();
    for scenario in SCENARIOS {
        reports.insert(scenario.into(), json!(run(scenario)));
    }
    let reports = Value::Object(reports);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/host-parity.json"
    );
    if std::env::var_os("RORACLE_WRITE_FIXTURE").is_some() {
        std::fs::write(path, format!("{reports:#}\n")).unwrap();
    }
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(reports, expected);
    let statuses = SCENARIOS.map(|scenario| {
        let phase = &expected[scenario]["failure"]["phase"];
        phase.as_str().unwrap_or("none").to_string()
    });
    assert_eq!(
        statuses,
        ["none", "sample", "clock", "clock", "budget", "clock"]
    );
}
