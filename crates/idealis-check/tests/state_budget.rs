//! The explicit checker's state budget stops its search (issue #293). A
//! lowering whose closure levels cost work exponential in their number
//! (#287) spent the whole work budget on the successors of the first few
//! states: under `--max-states 1000` the search answered `unknown` with the
//! work budget, not the state one, and took longer than under 5000.
use idealis_check::{Budget, Coverage, Diagnostic, Selection, Verdict};
use std::path::PathBuf;

fn receipt_frontier() -> idealis_model::Model {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/model-patterns/crash-recovery/receipt-frontier.ideal");
    idealis_model::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn explicit(model: &idealis_model::Model, budget: Budget) -> idealis_check::Answer {
    let report = idealis_check::check(
        model,
        "RemovedReceiptsAreFenced",
        &Selection::Named("explicit".to_owned()),
        budget,
    )
    .unwrap();
    let [answer] = <[_; 1]>::try_from(report.answers).unwrap();
    answer
}

/// The work budget is about twenty times what 1,000 states of this model
/// cost (2,804,094 work), and the state space has 1,940 states: each
/// budget below it stops the search at the states. The lowering before #287
/// spent all of 500,000,000 work before reaching 100.
const WORK: u64 = 50_000_000;

#[test]
fn a_state_budget_below_the_state_space_stops_the_search_at_the_states() {
    let model = receipt_frontier();
    for states in [10, 100, 1_000] {
        let answer = explicit(
            &model,
            Budget {
                states,
                work: WORK,
                ..Budget::default()
            },
        );
        assert_eq!(answer.verdict, Verdict::Unknown, "{states}: {answer:?}");
        assert_eq!(
            answer.diagnostics,
            [Diagnostic::Budget {
                resource: "states".to_owned()
            }],
            "{states}: {answer:?}"
        );
    }
}

#[test]
fn a_state_budget_over_the_state_space_answers_completely() {
    let answer = explicit(
        &receipt_frontier(),
        Budget {
            states: 5_000,
            work: WORK,
            ..Budget::default()
        },
    );
    assert_eq!(answer.verdict, Verdict::Holds, "{answer:?}");
    assert_eq!(answer.coverage, Coverage::Complete, "{answer:?}");
    assert!(answer.diagnostics.is_empty(), "{answer:?}");
}
