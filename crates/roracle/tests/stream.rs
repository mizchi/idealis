use roracle::{Case, Observation, OracleGroup, Retention, Status, StreamConfig};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn cases(count: u32) -> impl Iterator<Item = Case<u32>> {
    (0..count).map(|input| Case {
        id: input.to_string(),
        input,
    })
}

/// Fails on multiples of 10: an error on multiples of 20, a mismatch otherwise.
fn group<'a>() -> OracleGroup<'a, u32, u32> {
    let mut group = OracleGroup::new("stream");
    group
        .reference("oracle", |input| Observation::value(*input))
        .test_function("good", |input| Observation::value(*input))
        .test_function("bad", |input| match input {
            input if input % 20 == 0 => Observation::Error {
                message: "crash".into(),
            },
            input if input % 10 == 0 => Observation::value(input + 1),
            input => Observation::value(*input),
        });
    group
}

fn keep(retain: Retention) -> StreamConfig {
    StreamConfig {
        retain,
        ..StreamConfig::default()
    }
}

#[test]
fn every_retention_policy_aggregates_like_the_full_check() {
    let mut full = group();
    for case in cases(100) {
        full.case(case.id, case.input);
    }
    let full = full.check().unwrap();
    for (retain, retained) in [
        (Retention::All, 100),
        (Retention::Failures(usize::MAX), 10),
        (Retention::Failures(3), 3),
        (Retention::FIRST_FAILURE, 1),
        (Retention::Summary, 0),
    ] {
        let report = group().check_stream(cases(100), keep(retain)).unwrap();
        assert_eq!(report.status, full.status);
        assert_eq!((report.executed, report.failed_cases), (100, 10));
        assert_eq!(
            (
                report.counts.matched,
                report.counts.mismatch,
                report.counts.error
            ),
            (190, 5, 5)
        );
        assert!(!report.stopped);
        assert_eq!(report.retained.len(), retained);
        // Only a record of every case can become replay data.
        match report.into_check_report() {
            Ok(complete) => assert_eq!((retain, complete), (Retention::All, full.clone())),
            Err(_) => assert_ne!(retain, Retention::All),
        }
    }
}

#[test]
fn stopping_is_separate_from_the_retention_limit() {
    let stop = |count, limit| {
        group()
            .check_stream(
                cases(count),
                StreamConfig {
                    retain: Retention::All,
                    stop_after_failed_cases: Some(limit),
                },
            )
            .unwrap()
    };
    let report = stop(100, 2);
    assert_eq!((report.executed, report.failed_cases), (11, 2));
    assert!(report.stopped);
    assert!(report.into_check_report().is_err());
    // The limit is reached on the last case, so nothing was skipped.
    assert!(!stop(11, 2).stopped);
}

#[test]
fn empty_duplicate_and_registered_cases_are_errors() {
    assert!(
        group()
            .check_stream(cases(0), keep(Retention::All))
            .is_err()
    );
    let twice = cases(2).chain(cases(1));
    assert!(
        group()
            .check_stream(twice, keep(Retention::Summary))
            .is_err()
    );
    let mut registered = group();
    registered.case("ignored", 1);
    assert!(
        registered
            .check_stream(cases(2), keep(Retention::Summary))
            .is_err()
    );
    let zero = StreamConfig {
        retain: Retention::All,
        stop_after_failed_cases: Some(0),
    };
    assert!(group().check_stream(cases(2), zero).is_err());
}

#[test]
fn a_summary_still_fails_the_assertion() {
    let report = group()
        .check_stream(cases(100), keep(Retention::Summary))
        .unwrap();
    assert_eq!(report.status, Status::Error);
    assert!(std::panic::catch_unwind(|| report.assert_matched()).is_err());
}

#[derive(Clone)]
struct Tracked(Rc<Live>);
#[derive(Default)]
struct Live {
    now: Cell<usize>,
    peak: Cell<usize>,
}
impl Tracked {
    fn new(live: &Rc<Live>) -> Self {
        live.now.set(live.now.get() + 1);
        live.peak.set(live.peak.get().max(live.now.get()));
        Self(live.clone())
    }
}
impl PartialEq for Tracked {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Drop for Tracked {
    fn drop(&mut self) {
        self.0.now.set(self.0.now.get() - 1);
    }
}

#[test]
fn matched_outputs_are_released_before_the_next_case() {
    let live = Rc::new(Live::default());
    let mut group = OracleGroup::new("live");
    group
        .reference("oracle", |_| Observation::value(Tracked::new(&live)))
        .test_function("target", |_| Observation::value(Tracked::new(&live)));
    group
        .check_stream(cases(50), keep(Retention::Failures(usize::MAX)))
        .unwrap();
    assert_eq!(live.peak.get(), 2);
    group.check_stream(cases(50), keep(Retention::All)).unwrap();
    assert_eq!(live.peak.get(), 100);
}

#[test]
fn cases_are_pulled_one_at_a_time() {
    let log = RefCell::new(vec![]);
    let mut group = OracleGroup::new("lazy");
    group
        .reference("oracle", |_| Observation::value(()))
        .test_function("target", |input: &u32| {
            log.borrow_mut().push(format!("run {input}"));
            Observation::value(())
        });
    let source = cases(2).inspect(|case| log.borrow_mut().push(format!("make {}", case.id)));
    group
        .check_stream(source, keep(Retention::Summary))
        .unwrap();
    drop(group);
    assert_eq!(log.into_inner(), ["make 0", "run 0", "make 1", "run 1"]);
}
