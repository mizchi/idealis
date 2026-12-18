//! A condition written as a Bool value (#323) answers as the same
//! condition inside `bool { … }`, under every checker.
#[path = "support/same_answers.rs"]
mod same_answers;
use same_answers::{answer, run, same_answers};

#[test]
fn conditions_as_values_answer_as_bool_blocks() {
    let found = same_answers("bool-values.ideal", "bool-values-block.ideal");
    for checker in ["reference", "explicit", "rprob"] {
        assert_eq!(
            answer(&found, "Done", checker),
            ("reachable".into(), "complete".into(), Some(1))
        );
        assert_eq!(answer(&found, "FlagIsPinned", checker).0, "holds");
    }
}

#[test]
fn conditions_over_atoms_answer_as_bool_blocks_under_sat_too() {
    let found = same_answers("door.ideal", "door-block.ideal");
    for checker in ["reference", "explicit", "sat", "rprob"] {
        assert_eq!(answer(&found, "LockedIsClosed", checker).0, "holds");
        assert_eq!(answer(&found, "ClosedInEmergency", checker).0, "violated");
        assert_eq!(answer(&found, "Alarmed", checker).0, "reachable");
    }
    assert!(found.1.is_empty(), "{:?}", found.1);
}

#[test]
fn a_bare_equality_in_a_value_is_a_syntax_error_at_the_equality() {
    let directory =
        std::env::temp_dir().join(format!("idealis-bool-values-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("bare.ideal");
    std::fs::write(
        &path,
        "model Bare {
  enum Stage = Run | Done
  var stage: one Stage
  var flag: one Bool
  init { stage = Run, flag = false }
  behavior t() { update { flag = stage = Done } }
  scope steps = 1
}\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains(":6:40:"), "{stderr}");
    assert!(stderr.contains("(a = b) or bool { a = b }"), "{stderr}");
}

#[test]
fn an_equality_of_bools_beside_or_is_an_error_at_the_equality() {
    let directory =
        std::env::temp_dir().join(format!("idealis-bool-beside-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("beside.ideal");
    std::fs::write(
        &path,
        "model Beside {
  var flag: one Bool
  var other: one Bool
  init { flag = false, other = false }
  behavior t() { update { flag = not flag } }
  invariant I { flag = other or flag }
  scope steps = 1
}\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains(":6:22:"), "{stderr}");
    assert!(stderr.contains("(a = b) or c and a = (b or c)"), "{stderr}");
}

#[test]
fn a_connective_after_the_else_arm_of_a_value_if_is_an_error_at_the_connective() {
    let directory =
        std::env::temp_dir().join(format!("idealis-bool-else-arm-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("arm.ideal");
    std::fs::write(
        &path,
        "model Arm {
  var flag: one Bool
  var other: one Bool
  init { flag = false, other = false }
  behavior t() { update { flag = not flag } }
  invariant I { if { flag } then other else flag or other }
  scope steps = 1
}\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains(":6:50:"), "{stderr}");
    assert!(stderr.contains("(if ... else a) or b"), "{stderr}");
}
