use roracle::{
    Case, Counterexample, FailureSignature, Observation, OracleGroup, Origin, Reproduction,
    ShrinkState, Shrinking, Status, Versioned,
};
use std::cell::Cell;

/// The defective sum drops the third element and crashes on an empty input.
fn group<'a>(references: &'a Cell<u32>, fixed: bool) -> OracleGroup<'a, Vec<i64>, i64> {
    let mut group = OracleGroup::new("sum");
    group
        .reference("oracle", |input: &Vec<i64>| {
            references.set(references.get() + 1);
            if input.contains(&-1) {
                return Observation::Error {
                    message: "reference panics".into(),
                };
            }
            Observation::value(input.iter().sum())
        })
        .test_function("other", |input| Observation::value(input.iter().sum()))
        .test_function("port", move |input| {
            if input.is_empty() && !fixed {
                return Observation::Error {
                    message: "index out of bounds".into(),
                };
            }
            let sum: i64 = input.iter().sum();
            Observation::value(
                sum - if fixed {
                    0
                } else {
                    *input.get(2).unwrap_or(&0)
                },
            )
        });
    group
}

fn original() -> Case<Vec<i64>> {
    Case {
        id: "seed-7/3".into(),
        input: vec![5, 0, 9, 4],
    }
}

fn signature(group: &mut OracleGroup<'_, Vec<i64>, i64>) -> FailureSignature {
    let report = group
        .check_stream([original()], Default::default())
        .unwrap();
    let failure = report.failures().next().unwrap();
    FailureSignature::of(&failure).unwrap()
}

#[test]
fn a_candidate_must_reproduce_the_same_failure() {
    let references = Cell::new(0);
    let mut group = group(&references, false);
    let mismatch = signature(&mut group);
    assert_eq!(
        (&*mismatch.implementation, mismatch.status),
        ("port", Status::Mismatch)
    );
    let mut run = |input: &[i64]| group.reproduce(&input.to_vec(), &mismatch).unwrap();
    assert!(matches!(
        run(&[0, 0, 9]),
        Reproduction::Same {
            expected: Observation::Value { value: 9 },
            actual: Observation::Value { value: 0 }
        }
    ));
    assert_eq!(run(&[1]), Reproduction::Matched);
    assert!(matches!(
        run(&[]),
        Reproduction::Different {
            status: Status::Error,
            ..
        }
    ));
    assert_eq!(
        run(&[-1, 0, 9]),
        Reproduction::ReferenceFailed {
            status: Status::Error
        }
    );
    let crash = FailureSignature {
        status: Status::Error,
        message: Some("another cause".into()),
        ..mismatch
    };
    assert!(matches!(
        group.reproduce(&vec![], &crash).unwrap(),
        Reproduction::Different { .. }
    ));
    assert!(matches!(
        group.reproduce(&vec![], &crash.any_message()).unwrap(),
        Reproduction::Same { .. }
    ));
}

fn minimal() -> Shrinking {
    Shrinking {
        state: ShrinkState::Minimal,
        reason: None,
        checks: 12,
    }
}

#[test]
fn a_saved_counterexample_fails_before_the_fix_and_passes_after_it() {
    let references = Cell::new(0);
    let mut broken = group(&references, false);
    let signature = signature(&mut broken);
    let origin = Origin {
        seed: Some("7".into()),
        generator: Some(Versioned::new("lists", "1")),
        index: Some(3),
    };
    let saved = broken
        .capture(
            signature.clone(),
            original(),
            Some(vec![0, 0, 9]),
            Some(origin),
            minimal(),
        )
        .unwrap();
    assert_eq!(saved.original, original());
    assert_eq!(saved.case.input, [0, 0, 9]);
    assert_eq!(saved.expected, Observation::value(9));
    assert_eq!(saved.actual, Observation::value(0));
    let text = serde_json::to_string(&saved).unwrap();
    let saved: Counterexample<Vec<i64>, i64> = serde_json::from_str(&text).unwrap();

    references.set(0);
    let report = broken.replay_counterexample(&saved).unwrap();
    let again = FailureSignature::of(&report.failures().next().unwrap()).unwrap();
    assert_eq!(again, signature);
    group(&references, true)
        .replay_counterexample(&saved)
        .unwrap()
        .assert_matched();
    assert_eq!(references.get(), 0);

    let mut edited = saved.clone();
    edited.actual = Observation::value(9);
    assert!(broken.replay_counterexample(&edited).is_err());
    let mut unknown = saved;
    unknown.signature.implementation = "missing".into();
    assert!(broken.replay_counterexample(&unknown).is_err());
}

#[test]
fn a_lost_or_missing_candidate_keeps_the_original() {
    let references = Cell::new(0);
    let mut group = group(&references, false);
    let signature = signature(&mut group);
    let lost = group
        .capture(
            signature.clone(),
            original(),
            Some(vec![1]),
            None,
            minimal(),
        )
        .unwrap();
    assert_eq!(lost.case, original());
    assert_eq!(lost.shrinking.state, ShrinkState::NotMinimized);
    assert!(lost.shrinking.reason.is_some());
    let budget = Shrinking {
        state: ShrinkState::Bounded,
        reason: Some("checks".into()),
        checks: 5,
    };
    let bounded = group
        .capture(signature.clone(), original(), None, None, budget)
        .unwrap();
    assert_eq!(bounded.case, original());
    assert_eq!(bounded.shrinking.state, ShrinkState::Bounded);
    let harmless = Case {
        id: "ok".into(),
        input: vec![1],
    };
    assert!(
        group
            .capture(signature, harmless, None, None, minimal())
            .is_err()
    );
}
