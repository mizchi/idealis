use idealis_core::{CompileOptions, IrVersion, SafetyBounds, SafetyResult, Value as Checked};
use rquint::{Options, Translation, translate_entry};
use serde_json::Value;

const PAIR: &str = include_str!("fixtures/callbacks/Pair.json");
const INLINE: &str = include_str!("fixtures/callbacks/InlinePair.json");

fn entry(invariant: &str) -> Options {
    Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec![invariant.into()],
    }
}

fn check(out: Translation) -> SafetyResult {
    idealis_core::compile_tla_with_options(
        &out.source,
        &out.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
    .check(SafetyBounds {
        max_depth: 8,
        max_states: 16,
        max_work: 100_000,
        max_temporal_nodes: None,
    })
    .unwrap()
}

fn cycle(ir: &str) {
    let ok = check(translate_entry(ir, &entry("q::inv")).unwrap());
    assert_eq!(ok.status, "complete");
    assert_eq!((ok.states, ok.generated), (3, 4));
    let bad = check(translate_entry(ir, &entry("broken")).unwrap());
    assert_eq!(bad.status, "invariant-violation");
    let counterexample = bad.violation.unwrap();
    assert_eq!(counterexample.name, "broken");
    assert_eq!(counterexample.trace.len(), 3);
    for (n, state) in counterexample.trace.iter().enumerate() {
        assert_eq!(state.values, [Checked::Int(n.to_string())]);
    }
}

#[test]
fn a_binary_parameter_accepts_a_named_operator() {
    cycle(PAIR);
}

#[test]
fn an_inline_operator_captures_the_enclosing_parameter() {
    cycle(INLINE);
}

fn declaration<'a>(ir: &'a mut Value, name: &str) -> &'a mut Value {
    ir["modules"][0]["declarations"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["name"] == name)
        .unwrap()
}

#[test]
fn an_inline_operator_requires_a_matching_parameter() {
    let mut ir: Value = serde_json::from_str(INLINE).unwrap();
    let args = declaration(&mut ir, "evaluate")["expr"]["params"][0]["typeAnnotation"]["args"]
        .as_array_mut()
        .unwrap();
    assert_eq!(args.len(), 2);
    args.pop();
    let error = translate_entry(&ir.to_string(), &entry("q::inv")).unwrap_err();
    assert!(
        error.0.contains("operator argument arity mismatch"),
        "{error}"
    );
}

const SEED: &str = include_str!("fixtures/callbacks/SeedAction.json");

fn action_cycle(
    translate: impl Fn(&str, &Options) -> Result<Translation, rquint::Error>,
    init: &str,
    step: &str,
    broken: &str,
    trace: [i32; 2],
) {
    let run = |invariant: &str| {
        let options = Options {
            init: init.into(),
            step: step.into(),
            invariants: vec![invariant.into()],
        };
        check(translate(SEED, &options).unwrap())
    };
    let ok = run("safe");
    assert_eq!(ok.status, "complete");
    assert_eq!((ok.states, ok.generated), (5, 6));
    let bad = run(broken);
    assert_eq!(bad.status, "invariant-violation");
    let counterexample = bad.violation.unwrap();
    assert_eq!(counterexample.name, broken);
    assert_eq!(counterexample.trace.len(), trace.len());
    for (state, expected) in counterexample.trace.iter().zip(trace) {
        assert_eq!(state.values, [Checked::Int(expected.to_string())]);
    }
}

#[test]
fn entry_initializes_with_an_inline_operator() {
    action_cycle(translate_entry, "init", "step", "beforeFour", [3, 4]);
}

#[test]
fn module_initializes_with_an_inline_operator() {
    action_cycle(rquint::translate, "init", "step", "beforeFour", [3, 4]);
}

#[test]
fn entry_initializes_with_a_named_operator() {
    action_cycle(translate_entry, "fromName", "step", "beforeThree", [2, 3]);
}

#[test]
fn module_initializes_with_a_named_operator() {
    action_cycle(rquint::translate, "fromName", "step", "beforeThree", [2, 3]);
}

#[test]
fn an_inline_operator_in_a_step_assigns_the_next_state() {
    action_cycle(
        translate_entry,
        "fromZero",
        "inlineStep",
        "beforeOne",
        [0, 1],
    );
}

fn action_parameter(
    translate: impl Fn(&str, &Options) -> Result<Translation, rquint::Error>,
    init: &str,
    step: &str,
) {
    let ir = include_str!("fixtures/callbacks/ActionValue.json");
    let run = |invariant: &str| {
        let options = Options {
            init: init.into(),
            step: step.into(),
            invariants: vec![invariant.into()],
        };
        check(translate(ir, &options).unwrap())
    };
    let ok = run("safe");
    assert_eq!(ok.status, "complete");
    assert_eq!((ok.states, ok.generated), (5, 6));
    let bad = run("beforeThree");
    assert_eq!(bad.status, "invariant-violation");
    let counterexample = bad.violation.unwrap();
    assert_eq!(counterexample.name, "beforeThree");
    assert_eq!(counterexample.trace.len(), 2);
    for (state, expected) in counterexample.trace.iter().zip([2, 3]) {
        assert_eq!(state.values, [Checked::Int(expected.to_string())]);
    }
}

#[test]
fn entry_initializes_through_a_named_action_parameter() {
    action_parameter(translate_entry, "init", "step");
}

#[test]
fn module_initializes_through_a_named_action_parameter() {
    action_parameter(rquint::translate, "init", "step");
}

#[test]
fn entry_steps_through_a_named_action_parameter() {
    action_parameter(translate_entry, "directInit", "relayStep");
}

#[test]
fn module_steps_through_a_named_action_parameter() {
    action_parameter(rquint::translate, "directInit", "relayStep");
}
