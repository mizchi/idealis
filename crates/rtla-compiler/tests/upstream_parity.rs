use rtla_compiler::{CompileOptions, IrVersion, compile_modules_with_options};
use rtlc::{SafetyBounds, SafetyResult};

const OPTIONS: CompileOptions = CompileOptions {
    irVersion: IrVersion::V2,
};

fn check(source: &str, config: &str, auxiliary: &[&str]) -> SafetyResult {
    let module = rtla::parse_module(source).unwrap();
    let config = rtla::parse_config(config).unwrap();
    let modules = auxiliary
        .iter()
        .map(|source| rtla::parse_module(source).unwrap())
        .collect::<Vec<_>>();
    compile_modules_with_options(&module, &config, &modules, OPTIONS)
        .unwrap()
        .check(SafetyBounds {
            max_depth: 100,
            max_states: 1_000,
            max_work: 2_000_000,
            max_temporal_nodes: None,
        })
        .unwrap()
}

macro_rules! fixture {
    ($file:literal) => {
        include_str!(concat!("../../../fixtures/tlc-upstream-parity/", $file))
    };
}

#[test]
fn primed_action_formal_assigns_the_actual_variable() {
    let result = check(
        fixture!("AssignmentNext.tla"),
        fixture!("AssignmentNext.cfg"),
        &[],
    );
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 2, 3)
    );
}

#[test]
fn disjunction_after_completing_an_initial_state_is_a_predicate() {
    let result = check(
        fixture!("MinimalSetOfInitStates.tla"),
        fixture!("MinimalSetOfInitStates.cfg"),
        &[],
    );
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 6, 14)
    );
}

#[test]
fn disjunction_after_completing_a_successor_is_a_predicate() {
    let result = check(
        fixture!("MinimalSetOfNextStates.tla"),
        fixture!("MinimalSetOfNextStates.cfg"),
        &[],
    );
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 7, 57)
    );
}

#[test]
fn enabled_binds_distinct_variables_from_the_instantiated_module() {
    let result = check(
        fixture!("suite/test55.tla"),
        fixture!("suite/test55.cfg"),
        &[fixture!("suite/test55a.tla")],
    );
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 2, 3)
    );
}

#[test]
fn forwarding_keeps_assignable_and_expression_actuals_distinct() {
    let result = check(
        r"---- MODULE FormalTargets ----
EXTENDS Integers
VARIABLE x
Init == x = 0
Assign(v) == v' = 1
Forward(v) == Assign(v)
Confirm(v) == v' = 2
Next == Forward(x) /\ Confirm(x + 1)
====",
        "INIT Init
NEXT Next",
        &[],
    );
    assert_eq!(
        (result.status.as_str(), result.states, result.generated),
        ("complete", 2, 3)
    );
}
