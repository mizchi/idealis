#![cfg(feature = "roracle")]
use idealis_connect::oracle::{case_id, check_property, shrink_input};
use idealis_connect::{Case, Generator, Plan, TestStatus};
use roracle::{Counterexample, FailureSignature, Observation, OracleGroup, ShrinkState, Status};
use serde_json::json;

fn plan() -> Plan {
    let generator: Generator = serde_json::from_value(json!({
        "id": "numbers", "version": "2", "initial": ["any"], "minLength": 0, "maxLength": 12,
        "states": {"any": (0..8).map(|n| json!({"action": n, "target": "any"})).collect::<Vec<_>>()}
    }))
    .unwrap();
    Plan {
        generator,
        seed: 0x36a1,
        cases: 200,
        max_attempts: 400,
        max_shrink_checks: 200,
        max_work: 1_000_000,
        limits: Default::default(),
    }
}

fn decode(case: &Case) -> Vec<i64> {
    case.actions
        .iter()
        .map(|action| action.as_i64().unwrap())
        .collect()
}

/// Wrong when a 7 follows a 3. Crashes on a single 7, which is smaller but another defect.
fn defective(input: &[i64]) -> Observation<i64> {
    if input == [7] {
        return Observation::Error {
            message: "index out of bounds".into(),
        };
    }
    let three = input.iter().position(|n| *n == 3);
    let wrong = three.is_some_and(|at| input[at..].contains(&7));
    Observation::value(input.iter().sum::<i64>() + i64::from(wrong))
}

fn group<'a>(target: impl Fn(&[i64]) -> Observation<i64> + 'a) -> OracleGroup<'a, Vec<i64>, i64> {
    let mut group = OracleGroup::new("sum");
    group
        .reference("oracle", |input: &Vec<i64>| {
            Observation::value(input.iter().sum())
        })
        .test_function("port", move |input| target(input));
    group
}

/// Skip the crash so that the first failure is the wrong sum.
fn wrong_sum(input: &[i64]) -> Observation<i64> {
    match defective(input) {
        Observation::Error { .. } => Observation::value(7),
        other => other,
    }
}

#[test]
fn a_fixed_seed_finds_shrinks_and_replays_the_same_failure() {
    let run = check_property(&mut group(wrong_sum), plan(), decode).unwrap();
    assert_eq!(run.result.status, TestStatus::Failed);
    let found = run.counterexample.unwrap();
    assert_eq!(found.case.input, [3, 7]);
    assert_eq!(found.shrinking.state, ShrinkState::Minimal);
    let origin = found.origin.clone().unwrap();
    assert_eq!(origin.seed.as_deref(), Some("13985"));
    assert_eq!(origin.generator.unwrap().version, "2");
    assert_eq!(
        found.original.id,
        format!("seed-13985/case-{}", origin.index.unwrap())
    );
    let again = check_property(&mut group(wrong_sum), plan(), decode).unwrap();
    assert_eq!(again.counterexample.unwrap(), found);

    // The saved input replays without the generator.
    let text = serde_json::to_string(&found).unwrap();
    let saved: Counterexample<Vec<i64>, i64> = serde_json::from_str(&text).unwrap();
    let broken = group(wrong_sum).replay_counterexample(&saved).unwrap();
    assert_eq!(broken.status, Status::Mismatch);
    let sum = |input: &[i64]| Observation::value(input.iter().sum());
    group(sum)
        .replay_counterexample(&saved)
        .unwrap()
        .assert_matched();
    let fixed = check_property(&mut group(sum), plan(), decode).unwrap();
    assert_eq!(fixed.result.status, TestStatus::Passed);
    assert!(fixed.counterexample.is_none());
}

#[test]
fn a_small_budget_keeps_a_valid_counterexample() {
    let mut small = plan();
    small.max_shrink_checks = 2;
    let run = check_property(&mut group(wrong_sum), small, decode).unwrap();
    let found = run.counterexample.unwrap();
    assert_eq!(found.shrinking.state, ShrinkState::Bounded);
    assert_eq!(found.shrinking.reason.as_deref(), Some("checks"));
    assert_eq!(
        group(wrong_sum)
            .replay_counterexample(&found)
            .unwrap()
            .status,
        Status::Mismatch
    );
}

#[test]
fn an_unusable_reference_is_not_a_failure_of_the_implementation() {
    let mut group = OracleGroup::new("broken-reference");
    group
        .reference("oracle", |_: &Vec<i64>| Observation::<i64>::Error {
            message: String::new(),
        })
        .test_function("port", |_| Observation::value(1));
    let run = check_property(&mut group, plan(), decode).unwrap();
    assert_eq!(run.result.status, TestStatus::Error);
    assert!(run.counterexample.is_none());
}

fn original() -> roracle::Case<Vec<i64>> {
    roracle::Case {
        id: "big".into(),
        input: vec![1, 3, 5, 7, 2, 7],
    }
}
fn mismatch() -> FailureSignature {
    FailureSignature {
        implementation: "port".into(),
        status: Status::Mismatch,
        message: None,
    }
}
fn without_one(input: &[i64]) -> Vec<Vec<i64>> {
    // The tempting candidate [7] comes first every time.
    let mut all = vec![vec![7]];
    all.extend((0..input.len()).map(|at| {
        let mut shorter = input.to_vec();
        shorter.remove(at);
        shorter
    }));
    all
}

#[test]
fn a_smaller_input_with_another_failure_is_rejected() {
    let shrunk = shrink_input(
        &mut group(defective),
        mismatch(),
        original(),
        None,
        |input| without_one(input),
        1000,
    )
    .unwrap();
    assert_eq!(shrunk.counterexample.case.input, [3, 7]);
    assert_eq!(shrunk.counterexample.signature, mismatch());
    assert_eq!(shrunk.counterexample.shrinking.state, ShrinkState::Minimal);
    assert!(shrunk.rejections.different >= 4);
    assert!(shrunk.rejections.matched > 0);
}

#[test]
fn an_exhausted_budget_returns_the_last_reproduced_input() {
    let shrunk = shrink_input(
        &mut group(defective),
        mismatch(),
        original(),
        None,
        |input| without_one(input),
        2,
    )
    .unwrap();
    assert_eq!(shrunk.counterexample.case.input, [3, 5, 7, 2, 7]);
    assert_eq!(shrunk.counterexample.shrinking.state, ShrinkState::Bounded);
}

#[test]
fn case_ids_name_the_seed_and_the_index() {
    let case: Case = serde_json::from_value(json!({
        "format": "idealis.test-case", "version": 1, "rng": "xorshift32-v1", "generatorId": "g",
        "generatorVersion": "1", "seed": 9, "index": 4, "actions": []
    }))
    .unwrap();
    assert_eq!(case_id(&case), "seed-9/case-4");
}
