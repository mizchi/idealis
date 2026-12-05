//! Past operators `once`, `historically` and `before` on a lasso trace.
//!
//! A state of the loop is visited again and again, and each visit has a
//! longer past. The properties below hold only when the past at the loop
//! target, after the last state, is the whole trace so far and not the
//! states before the target.
use ralloy::{CheckStatus, Instance, Model, Status};
use std::collections::BTreeMap;

/// SAT (the only backend of temporal models) gives `status` for command
/// `index`; a trace it finds is checked again by the evaluator, which walks
/// the concrete lasso.
fn both(source: &str, index: usize, status: Status) {
    let model = Model::parse(source).unwrap();
    let result = model
        .analyze_backend(index, 50_000_000, true)
        .unwrap()
        .unwrap_or_else(|| panic!("command {index}: no answer from SAT"));
    assert_eq!(result.status, status, "command {index}");
    if let Some(instance) = result.instance {
        let expected = if status == Status::Instance {
            CheckStatus::Matched
        } else {
            CheckStatus::Mismatch
        };
        let check = model.check_instance(index, &instance, 50_000_000).unwrap();
        assert_eq!(
            check.status, expected,
            "command {index}: {:?}",
            check.reason
        );
    }
}

const SWITCH: &str = "
sig A {}
one sig F { var x: set A }
check { always (some F.x implies once some F.x) } for 2 but 0 Int, 4 steps
check { always ((after before some F.x) iff some F.x) } for 2 but 0 Int, 4 steps
check { always ((once some F.x or after some F.x) implies after once some F.x) } for 2 but 0 Int, 4 steps
check { always ((after historically some F.x) implies historically some F.x) } for 2 but 0 Int, 4 steps
check { always (some F.x implies once no F.x) } for 2 but 0 Int, 4 steps
check { always before some F.x } for 2 but 0 Int, 4 steps
run { no F.x and eventually historically no F.x and always eventually some F.x } for 2 but 0 Int, 4 steps
run { always (some F.x implies before no F.x) and eventually some F.x } for 2 but 0 Int, 4 steps
";

#[test]
fn past_operators_see_the_whole_trace_after_the_loop() {
    both(SWITCH, 0, Status::NoCounterexample);
    both(SWITCH, 1, Status::NoCounterexample);
    both(SWITCH, 2, Status::NoCounterexample);
    both(SWITCH, 3, Status::NoCounterexample);
}

#[test]
fn past_operators_find_counterexamples_and_instances() {
    both(SWITCH, 4, Status::Counterexample);
    both(SWITCH, 5, Status::Counterexample);
    both(SWITCH, 6, Status::Instance);
    both(SWITCH, 7, Status::Instance);
}

const NESTED: &str = "
sig A {}
one sig F { var x: set A }
fact { no F.x }
check { always (once (some F.x and before no F.x) implies once some F.x) } for 2 but 0 Int, 5 steps
check { always ((after once (some F.x and once no F.x)) iff (once (some F.x and once no F.x) or after some F.x)) } for 2 but 0 Int, 5 steps
check { always (some {a: A | once a in F.x} implies once some F.x) } for 2 but 0 Int, 5 steps
check { always ({a: A | once a in F.x} = {a: A | once a in F.x}') } for 2 but 0 Int, 5 steps
";

#[test]
fn nested_past_operators_and_comprehensions() {
    both(NESTED, 0, Status::NoCounterexample);
    both(NESTED, 1, Status::NoCounterexample);
    both(NESTED, 2, Status::NoCounterexample);
    both(NESTED, 3, Status::Counterexample);
}

/// A lasso of `F.x` over one `A` atom: each state either holds it or not.
fn lasso(states: &[bool], back: usize) -> Instance {
    Instance {
        signatures: BTreeMap::from([
            ("A".into(), vec!["a".into()]),
            ("F".into(), vec!["f".into()]),
        ]),
        trace: states
            .iter()
            .map(|&holds| {
                let tuples = if holds {
                    vec![vec!["f".to_owned(), "a".to_owned()]]
                } else {
                    Vec::new()
                };
                BTreeMap::from([("x".to_owned(), tuples)])
            })
            .collect(),
        back: Some(back),
        ..Instance::default()
    }
}

#[test]
fn the_evaluator_walks_the_laps_of_a_given_lasso() {
    let model = Model::parse(SWITCH).unwrap();
    // After the last state comes state 1, whose state before is then the
    // last state, not state 0.
    let check = model
        .check_instance(1, &lasso(&[false, false, true], 1), 1_000_000)
        .unwrap();
    assert_eq!(check.status, CheckStatus::Matched, "{:?}", check.reason);
    // The second visit of state 0 has the gap of state 1 in its past.
    let check = model
        .check_instance(3, &lasso(&[true, false, true], 0), 1_000_000)
        .unwrap();
    assert_eq!(check.status, CheckStatus::Matched, "{:?}", check.reason);
    // And a property that fails on this lasso still fails.
    let check = model
        .check_instance(4, &lasso(&[true, false, true], 0), 1_000_000)
        .unwrap();
    assert_eq!(check.status, CheckStatus::Mismatch, "{:?}", check.reason);
}
