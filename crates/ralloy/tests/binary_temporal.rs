//! Binary temporal operators `until`, `releases`, `since` and `triggered` on
//! a lasso trace.
//!
//! Each operator is checked against its one-step expansion inside `always`,
//! so the value at the loop target after the last state, and in later laps
//! of the past, must agree with the value one state away.
use ralloy::{CheckStatus, Model, Status};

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

const FUTURE: &str = "
sig A {}
one sig F { var x, y: set A }
pred p { some F.x }
pred q { some F.y }
check { always ((p until q) iff (q or (p and after (p until q)))) } for 2 but 0 Int, 4 steps
check { always ((p until q) implies eventually q) } for 2 but 0 Int, 4 steps
check { always ((p releases q) iff (q and (p or after (p releases q)))) } for 2 but 0 Int, 4 steps
check { always ((always q) implies (p releases q)) } for 2 but 0 Int, 4 steps
check { always ((p releases q) iff not (not p until not q)) } for 2 but 0 Int, 4 steps
check { eventually q implies (p until q) } for 2 but 0 Int, 4 steps
check { (p releases q) implies always q } for 2 but 0 Int, 4 steps
run { (not q until q) and after after (p until q) and eventually always not q } for 2 but 0 Int, 4 steps
";

#[test]
fn until_and_releases_unfold_one_state_at_a_time() {
    both(FUTURE, 0, Status::NoCounterexample);
    both(FUTURE, 1, Status::NoCounterexample);
    both(FUTURE, 2, Status::NoCounterexample);
    both(FUTURE, 3, Status::NoCounterexample);
    both(FUTURE, 4, Status::NoCounterexample);
}

#[test]
fn until_and_releases_find_counterexamples_and_instances() {
    both(FUTURE, 5, Status::Counterexample);
    both(FUTURE, 6, Status::Counterexample);
    both(FUTURE, 7, Status::Instance);
}

const PAST: &str = "
sig A {}
one sig F { var x, y: set A }
pred p { some F.x }
pred q { some F.y }
check { always ((p since q) iff (q or (p and before (p since q)))) } for 2 but 0 Int, 4 steps
check { always ((p since q) implies once q) } for 2 but 0 Int, 4 steps
check { always ((p triggered q) iff (q and (p or not before not (p triggered q)))) } for 2 but 0 Int, 4 steps
check { always ((historically q) implies (p triggered q)) } for 2 but 0 Int, 4 steps
check { always ((p triggered q) iff not (not p since not q)) } for 2 but 0 Int, 4 steps
check { always (once q implies (p since q)) } for 2 but 0 Int, 4 steps
check { always ((p triggered q) implies historically q) } for 2 but 0 Int, 4 steps
run { always (q iff not before q) and eventually always (p since (q and not p)) } for 2 but 0 Int, 4 steps
";

#[test]
fn since_and_triggered_unfold_one_state_at_a_time() {
    both(PAST, 0, Status::NoCounterexample);
    both(PAST, 1, Status::NoCounterexample);
    both(PAST, 2, Status::NoCounterexample);
    both(PAST, 3, Status::NoCounterexample);
    both(PAST, 4, Status::NoCounterexample);
}

#[test]
fn since_and_triggered_find_counterexamples_and_instances() {
    both(PAST, 5, Status::Counterexample);
    both(PAST, 6, Status::Counterexample);
    both(PAST, 7, Status::Instance);
}

/// The binary temporal operators bind tighter than `and` and looser than
/// `not` and the unary temporal operators.
const PRECEDENCE: &str = "
sig A {}
one sig F { var x, y, z: set A }
pred p { some F.x }
pred q { some F.y }
pred r { some F.z }
check { (p until q and r) iff ((p until q) and r) } for 2 but 0 Int, 3 steps
check { (not p until q) iff ((not p) until q) } for 2 but 0 Int, 3 steps
check { (always p until q) iff ((always p) until q) } for 2 but 0 Int, 3 steps
check { (p until q and r) iff (p until (q and r)) } for 2 but 0 Int, 3 steps
check { (not p until q) iff not (p until q) } for 2 but 0 Int, 3 steps
";

#[test]
fn binary_temporal_operators_sit_between_and_and_not() {
    both(PRECEDENCE, 0, Status::NoCounterexample);
    both(PRECEDENCE, 1, Status::NoCounterexample);
    both(PRECEDENCE, 2, Status::NoCounterexample);
    both(PRECEDENCE, 3, Status::Counterexample);
    both(PRECEDENCE, 4, Status::Counterexample);
}

#[test]
fn binary_temporal_operators_need_formulas() {
    for body in ["F.x until q", "p since F.y"] {
        let source = format!(
            "sig A {{}} one sig F {{ var x, y: set A }} pred q {{ some F.y }} pred p {{ some F.x }} run {{ {body} }} for 2"
        );
        assert!(Model::parse(&source).is_err(), "{body}");
    }
}

/// A past operator inside `until` unrolls the loop: `until` must follow the
/// trace from one lap into the next.
const MIXED: &str = "
sig A {}
one sig F { var x, y: set A }
pred p { some F.x }
pred q { some F.y }
check { always ((p until (q since p)) iff ((q since p) or (p and after (p until (q since p))))) } for 2 but 0 Int, 4 steps
check { always ((once p releases historically q) iff (historically q and (once p or after (once p releases historically q)))) } for 2 but 0 Int, 4 steps
check { always ((p until (q since p)) implies eventually once p) } for 2 but 0 Int, 4 steps
check { always (p until (q since p)) } for 2 but 0 Int, 4 steps
run { no F.x and eventually p and always (q iff before q) and after always (not p until (q since p)) } for 2 but 0 Int, 4 steps
";

#[test]
fn until_follows_the_laps_a_past_operator_unrolls() {
    both(MIXED, 0, Status::NoCounterexample);
    both(MIXED, 1, Status::NoCounterexample);
    both(MIXED, 2, Status::NoCounterexample);
    both(MIXED, 3, Status::Counterexample);
}

#[test]
fn until_over_laps_finds_instances() {
    both(MIXED, 4, Status::Instance);
}

/// `before q` at the loop target of a later lap is `q` in the last state, not
/// the state before the target: `until` over it must read the next lap.
/// `since` and `triggered` alone, with no other past operator, still unroll
/// the loop: their value at a loop state can change from one lap to the next.
const LAPS: &str = "
sig A {}
one sig F { var x, y: set A }
pred p { some F.x }
pred q { some F.y }
check { always ((p until before q) iff (before q or (p and after (p until before q)))) } for 2 but 0 Int, 4 steps
check { (always p and always eventually q) implies eventually always (p since q) } for 2 but 0 Int, 4 steps
check { (always p and always eventually not q) implies eventually always not (not p triggered q) } for 2 but 0 Int, 4 steps
";

#[test]
fn the_laps_a_binary_operator_reads_are_unrolled() {
    both(LAPS, 0, Status::NoCounterexample);
    both(LAPS, 1, Status::NoCounterexample);
    both(LAPS, 2, Status::NoCounterexample);
}
