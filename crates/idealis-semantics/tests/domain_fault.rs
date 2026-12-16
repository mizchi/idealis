//! A parameter's domain (#321) that fails to evaluate in a state where its
//! behavior is disabled. The search lists the domain's tuples as instances
//! there, so the failure belongs to the domain and not to a check the
//! search evaluates after it.
use idealis_semantics::reference::{SearchBudget, StopReason, analyze_instances_with_budget};

#[test]
fn a_domain_that_fails_while_its_behavior_is_disabled_stops_the_search() {
    let model = idealis_syntax::parse(
        "model Fault
sig Job { J1, J2 }
var idle: set Job
init { no idle }
behavior bad(x: {choose(y: Job | y in idle)}) {
  guard { some idle }
  update { idle = idle - x }
}
deadlock Stuck
",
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
