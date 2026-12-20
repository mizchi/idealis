//! The argument bindings the reference search reads from parameter
//! domains (#321).
use idealis_semantics::reference::{
    SearchBudget, StopReason, analyze_actions_with_budget, analyze_instances_with_budget,
};

/// The search lists the domain's tuples as instances where its behavior is
/// disabled, so a failure there belongs to the domain and not to a check
/// the search evaluates after it.

#[test]
fn a_domain_that_fails_while_its_behavior_is_disabled_stops_the_search() {
    let model = idealis_syntax::parse(
        "model Fault {
  entity Job { J1, J2 }
  var idle: set Job
  init { no idle }
  behavior bad(x: {choose(y: Job | y in idle)}) {
    guard { some idle }
    update { idle = idle - x }
  }
  deadlock Stuck
}\n",
    )
    .unwrap();
    let (report, _) =
        analyze_instances_with_budget(&model, "bad", SearchBudget::for_states(100), 16).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        report.stop,
        Some(StopReason::Evaluation {
            message: "choose from an empty set of Job".to_owned()
        })
    );
}

/// 2^32 bindings, which the search would never finish building.
#[test]
fn the_argument_budget_stops_a_product_of_domains_as_it_is_read() {
    let model = idealis_syntax::parse(
        "model Budget {
  var u: one Int
  init { u = 0 }
  behavior f(a: 0..255, b: 0..255, c: 0..255, d: 0..255) {
    guard { a < 0 }
    update { u = 1 }
  }
  reachable One { u = 1 }
  scope Int = 0..255
}\n",
    )
    .unwrap();
    let budget = SearchBudget {
        states: 100,
        arguments: 1_000,
    };
    let report = analyze_actions_with_budget(&model, budget);
    assert_eq!(report.stop, Some(StopReason::ArgumentBudget));
}
