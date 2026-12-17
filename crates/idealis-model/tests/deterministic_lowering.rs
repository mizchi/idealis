//! The TLA+ lowering of a model and question is the same text on every run
//! (issue #331). A LET of an action defines its repeated subexpressions in
//! one order with one set of names, whatever order a hash map visits them
//! in: rtlc's work and the order of the explored states follow the text,
//! and a digest of the lowering tells which models a change affects.

const MODELS: [(&str, &str); 3] = [
    (
        "abort-composition",
        include_str!("../../../examples/model-patterns/cancellation/abort-composition.ideal"),
    ),
    (
        "merge",
        include_str!("../../../examples/model-patterns/offline-merge/merge.ideal"),
    ),
    (
        "savepoint-named",
        include_str!("../../../examples/model-patterns/sqlite-transactions/savepoint-named.ideal"),
    ),
];

/// Each lowering builds new hash maps, and std seeds each map differently,
/// so lowering again in the same process visits shared expressions in
/// another order whenever the order follows the map.
const RUNS: usize = 20;

#[test]
fn lowering_a_model_again_gives_the_same_text() {
    for (file, source) in MODELS {
        let model = idealis_model::parse(source).unwrap_or_else(|error| panic!("{file}: {error}"));
        let checks: Vec<&str> = model
            .checks
            .iter()
            .map(|check| check.name.as_str())
            .chain(model.temporal.iter().map(|check| check.name.as_str()))
            .chain(model.transitions.iter().map(|check| check.name.as_str()))
            .collect();
        assert!(!checks.is_empty(), "{file}: no question to lower");
        let mut shared = false;
        for check in checks {
            let first = idealis_model::to_tla(&model, check)
                .unwrap_or_else(|error| panic!("{file} {check}: {error}"));
            shared |= first.0.contains("LET h");
            for run in 1..RUNS {
                let again = idealis_model::to_tla(&model, check).unwrap();
                assert!(
                    again == first,
                    "{file} {check}: run {run} lowered differently\n--- first\n{}\n--- run {run}\n{}",
                    first.0,
                    again.0
                );
            }
        }
        // The question is the order of shared definitions: a model without
        // any would pass without testing it.
        assert!(shared, "{file}: no action defines a shared expression");
    }
}
