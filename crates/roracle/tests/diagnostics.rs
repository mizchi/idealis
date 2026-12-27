use roracle::{BenchConfig, Locate, Observation, OracleGroup, Status};
use std::cell::Cell;

fn config() -> BenchConfig {
    BenchConfig {
        baseline: "a".into(),
        samples: 2,
        warmup: 1,
        iterations: 2,
        ..BenchConfig::default()
    }
}

/// `b` returns "good" until its `bad_from`-th call.
fn drifting<'a>(calls: &'a Cell<u32>, bad_from: u32) -> OracleGroup<'a, u8, String> {
    let mut group = OracleGroup::new("drift");
    group
        .case("only", 9)
        .reference("oracle", |_| Observation::value("good".to_string()))
        .test_function("a", |_| Observation::value("good".to_string()))
        .test_function("b", move |_| {
            calls.set(calls.get() + 1);
            Observation::value(
                if calls.get() < bad_from {
                    "good"
                } else {
                    "goal"
                }
                .to_string(),
            )
        });
    group
}

#[test]
fn preflight_reports_every_failing_implementation() {
    let mut group = OracleGroup::new("many");
    group
        .case("ok", 1)
        .case("bad", 2)
        .reference("oracle", |input| Observation::value(*input))
        .test_function("a", |_| Observation::value(1))
        .test_function("b", |input| {
            if *input == 1 {
                Observation::value(1)
            } else {
                Observation::Error {
                    message: "crash".into(),
                }
            }
        });
    let report = group
        .bench_with_clock(config(), || panic!("must not time"))
        .unwrap();
    let failures: Vec<_> = report
        .failures()
        .map(|failure| {
            (
                failure.phase,
                failure.case,
                failure.implementation,
                failure.status,
            )
        })
        .collect();
    assert_eq!(
        failures,
        [
            ("preflight", "bad", "a", Status::Mismatch),
            ("preflight", "bad", "b", Status::Error)
        ]
    );
}

#[test]
fn a_change_after_preflight_reports_the_observation_that_failed() {
    // Calls of b: 1 preflight, 2 warmup, 3 and 4 the first sample.
    for (bad_from, phase, sample, iteration) in [
        (2, "warmup", None, Some(0)),
        (4, "sample", Some(0), Some(1)),
    ] {
        let calls = Cell::new(0);
        let mut ticks = 0;
        let report = drifting(&calls, bad_from)
            .bench_with_clock(config(), || {
                ticks += 1;
                ticks
            })
            .unwrap();
        let failures: Vec<_> = report.failures().collect();
        assert_eq!(failures.len(), 1);
        let failure = &failures[0];
        assert_eq!(
            (failure.phase, failure.case, failure.implementation),
            (phase, "only", "b")
        );
        assert_eq!((failure.sample, failure.iteration), (sample, iteration));
        assert_eq!(failure.input, &9);
        assert_eq!(failure.expected, &Observation::value("good".to_string()));
        assert_eq!(failure.actual, &Observation::value("goal".to_string()));
        assert_eq!(failure.difference().unwrap().offset, 2);
        assert!(
            report
                .cases
                .iter()
                .flat_map(|case| &case.measurements)
                .all(|measurement| measurement.speedup.is_none())
        );
    }
}

#[test]
fn a_clock_fault_is_not_an_output_difference() {
    let calls = Cell::new(0);
    let report = drifting(&calls, 99)
        .bench_with_clock(config(), || 7)
        .unwrap();
    let failure = report.failures().next().unwrap();
    assert_eq!((failure.phase, failure.status), ("clock", Status::Unknown));
    assert!(failure.difference().is_none());
}

#[test]
fn a_replay_mismatch_is_located_in_the_new_report() {
    let calls = Cell::new(0);
    let mut group = drifting(&calls, 2);
    let saved = group.check().unwrap();
    assert_eq!(saved.failures().count(), 0);
    let replayed = group.replay(&saved).unwrap();
    let failure = replayed.failures().next().unwrap();
    assert_eq!((failure.case, failure.implementation), ("only", "b"));
    assert_eq!(failure.difference().unwrap().offset, 2);
}

#[test]
fn locates_text_and_bytes_with_short_excerpts() {
    let text = "あい".locate("あう").unwrap();
    assert_eq!((text.offset, text.expected_len, text.actual_len), (3, 6, 6));
    assert!(text.expected.contains('い') && text.actual.contains('う'));

    let longer = b"abc"[..].locate(&b"abcd"[..]).unwrap();
    assert_eq!(
        (longer.offset, longer.expected_len, longer.actual_len),
        (3, 3, 4)
    );
    assert_eq!((&*longer.expected, &*longer.actual), ("abc", "abcd"));

    let binary = vec![0xff_u8, 1].locate(&vec![0xff, 2]).unwrap();
    assert_eq!(
        (&*binary.expected, &*binary.actual),
        ("\\xff\\x01", "\\xff\\x02")
    );

    let mut large = vec![b'x'; 8 << 20];
    let original = large.clone();
    large[5 << 20] = b'y';
    let difference = original.locate(&large).unwrap();
    assert_eq!(difference.offset, 5 << 20);
    assert!(difference.actual.contains('y') && difference.actual.len() < 100);
    assert!("same".locate("same").is_none());
}

#[test]
fn an_allowed_set_is_located_against_its_closest_value() {
    let mut group = OracleGroup::new("allowed");
    group
        .case("only", ())
        .reference("oracle", |_| Observation::Allowed {
            values: vec!["zzz".to_string(), "abcd".into()],
        })
        .test_function("a", |_| Observation::value("abcx".to_string()));
    let report = group.check().unwrap();
    assert_eq!(
        report
            .failures()
            .next()
            .unwrap()
            .difference()
            .unwrap()
            .offset,
        3
    );
}

#[test]
fn assertion_message_names_the_failure_without_dumping_large_outputs() {
    let mut group = OracleGroup::new("message");
    group
        .case("big", 42)
        .reference("oracle", |_| Observation::value("x".repeat(1 << 20)))
        .test_function("target", |_| {
            Observation::value(format!("{}y", "x".repeat(1000)))
        });
    let report = group.check().unwrap();
    let panic = std::panic::catch_unwind(|| report.assert_matched()).unwrap_err();
    let message = panic.downcast_ref::<String>().unwrap();
    for part in ["big", "target", "mismatch", "42", "xy"] {
        assert!(message.contains(part), "{part} missing from {message}");
    }
    assert!(message.len() < 2000, "{} bytes", message.len());
}

#[test]
fn cli_diagnostics_leave_the_response_unchanged() {
    let request = br#"{"version":1,"group":"g","reference":"r","implementations":["t"],"cases":[{"id":"c","input":null,"reference":{"kind":"value","value":"abc"},"actual":[{"kind":"value","value":"abd"}]}]}"#;
    let (response, diagnostics) = roracle::dispatch_json_diagnosed(request);
    assert_eq!(response, roracle::dispatch_json(request));
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].contains("byte 2"), "{}", diagnostics[0]);
    assert!(roracle::dispatch_json_diagnosed(b"broken").1.is_empty());
}
