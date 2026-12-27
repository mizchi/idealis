use roracle::{Observation, Status};
use roracle_cli::process::{FaultKind, Program, RunReport, Suite, replay, run};
use serde_json::json;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Compile the child once. Cargo offers no path to a helper that is not a published binary.
fn child() -> &'static str {
    static CHILD: OnceLock<PathBuf> = OnceLock::new();
    CHILD
        .get_or_init(|| {
            let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
            let source = directory.join("child.rs");
            std::fs::write(&source, include_str!("child.rs.txt")).unwrap();
            let output = directory.join(format!("child-{}", std::process::id()));
            let rustc = std::env::var_os("RUSTC").unwrap_or("rustc".into());
            let status = Command::new(rustc)
                .args(["--edition", "2024", "-o"])
                .args([&output, &source])
                .status()
                .unwrap();
            assert!(status.success());
            // macOS checks a new executable on its first start, which can exceed a short time limit.
            let warm = Command::new(&output)
                .arg("good")
                .stdin(Stdio::null())
                .output();
            assert!(warm.unwrap().status.success());
            output
        })
        .to_str()
        .unwrap()
}

fn program(id: &str, mode: &str) -> Program {
    Program {
        id: id.into(),
        command: child().into(),
        args: vec![mode.into()],
        ready: mode == "ready",
    }
}

fn suite(modes: &[&str]) -> Suite {
    let cases =
        json!([{"id": "one", "input": 1}, {"id": "two", "input": 2}, {"id": "three", "input": 3}]);
    Suite {
        group: "square".into(),
        reference: program("reference", "good"),
        implementations: modes.iter().map(|mode| program(mode, mode)).collect(),
        cases: serde_json::from_value(cases).unwrap(),
        timeout_ms: 5000,
    }
}

fn statuses(report: &RunReport, target: usize) -> Vec<Status> {
    let cases = report.check.cases.iter();
    cases.map(|case| case.comparisons[target].status).collect()
}

fn faults(report: &RunReport, process: usize) -> Vec<(FaultKind, Option<&str>)> {
    let faults = report.processes[process].faults.iter();
    faults
        .map(|fault| (fault.kind, fault.case.as_deref()))
        .collect()
}

#[test]
fn compares_two_programs_and_keeps_three_times_apart() {
    let report = run(&suite(&["good", "ready"])).unwrap();
    report.check.assert_matched();
    assert_eq!(report.status, Status::Matched);
    let [_, good, ready] = &report.processes[..] else {
        panic!("three processes")
    };
    assert_eq!(good.startup_ns, None);
    assert!(ready.startup_ns.unwrap() >= 50_000_000);
    assert_eq!(ready.calls.len(), 3);
    for call in &ready.calls {
        assert_eq!(call.reported_ns, Some(7));
        assert!(call.round_trip_ns > 7 && call.round_trip_ns < ready.startup_ns.unwrap());
    }
    assert!(good.stderr.contains("diagnostics from good"));
}

#[test]
fn a_mismatch_is_reported_and_replayed_without_the_reference() {
    let mut suite = suite(&["wrong"]);
    let report = run(&suite).unwrap();
    assert_eq!(report.status, Status::Mismatch);
    assert_eq!(
        statuses(&report, 0),
        [Status::Matched, Status::Mismatch, Status::Matched]
    );
    let text = serde_json::to_string(&report).unwrap();
    let saved: RunReport = serde_json::from_str(&text).unwrap();

    suite.reference.command = "/does/not/exist".into();
    suite.cases.clear();
    assert_eq!(replay(&suite, &saved).unwrap().check, saved.check);
    suite.implementations[0].args = vec!["good".into()];
    let fixed = replay(&suite, &saved).unwrap();
    assert_eq!(fixed.status, Status::Matched);
    assert_eq!(fixed.processes.len(), 1);

    let mut edited = saved;
    edited.check.cases[0].reference = Observation::value(json!(9));
    suite.implementations[0].command = "/does/not/exist".into();
    assert!(replay(&suite, &edited).is_err());
}

#[test]
fn protocol_faults_are_told_apart_and_never_succeed() {
    use FaultKind::*;
    type Expected<'a> = (&'a str, &'a [(FaultKind, Option<&'a str>)], [Status; 3]);
    let expected: [Expected; 6] = [
        (
            "crash",
            &[(Missing, Some("two")), (ExitStatus, None)],
            [Status::Matched, Status::Error, Status::Error],
        ),
        (
            "quit",
            &[(Missing, Some("two"))],
            [Status::Matched, Status::Error, Status::Error],
        ),
        (
            "garbage",
            &[(InvalidJson, Some("two"))],
            [Status::Matched, Status::Error, Status::Matched],
        ),
        (
            "other-id",
            &[(UnknownId, Some("elsewhere"))],
            [Status::Matched; 3],
        ),
        (
            "twice",
            &[(Duplicate, Some("one"))],
            [Status::Error, Status::Matched, Status::Matched],
        ),
        ("bad-exit", &[(ExitStatus, None)], [Status::Matched; 3]),
    ];
    let modes: Vec<_> = expected.iter().map(|(mode, _, _)| *mode).collect();
    let report = run(&suite(&modes)).unwrap();
    assert_eq!(report.status, Status::Error);
    for (index, (mode, kinds, results)) in expected.iter().enumerate() {
        assert_eq!(faults(&report, index + 1), *kinds, "{mode}");
        assert_eq!(statuses(&report, index), results, "{mode}");
    }
    // A fault alone fails the run, even when every observation matched.
    let only = run(&suite(&["bad-exit"])).unwrap();
    assert_eq!(
        (only.check.status, only.status),
        (Status::Matched, Status::Error)
    );
}

#[test]
fn a_hanging_program_is_stopped() {
    let mut suite = suite(&["hang"]);
    suite.timeout_ms = 3000;
    let start = Instant::now();
    let report = run(&suite).unwrap();
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(faults(&report, 1), [(FaultKind::Timeout, Some("two"))]);
    assert_eq!(
        statuses(&report, 0),
        [Status::Matched, Status::Error, Status::Error]
    );
}

#[test]
fn a_large_standard_error_output_neither_blocks_nor_accumulates() {
    let report = run(&suite(&["flood"])).unwrap();
    assert_eq!(report.status, Status::Matched);
    assert!(report.processes[1].stderr.len() <= 4096);
}

#[test]
fn a_program_that_does_not_start_and_an_empty_suite_are_failures() {
    let mut missing = suite(&["good"]);
    missing.implementations[0].command = "/does/not/exist".into();
    let report = run(&missing).unwrap();
    assert_eq!(faults(&report, 1), [(FaultKind::StartFailed, None)]);
    assert_eq!(report.status, Status::Error);
    let mut empty = suite(&["good"]);
    empty.cases.clear();
    assert!(run(&empty).is_err());
}
