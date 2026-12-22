use idealis_core::{CompileOptions, IrVersion, SafetyBounds, SafetyResult, Value};
use rquint::{FoldOperators, Options, Translation, translate_entry, translate_entry_with_folds};

const PAIRS: &str = include_str!("fixtures/digit-pairs.json");

fn check(out: &Translation) -> (SafetyResult, bool) {
    let program = idealis_core::compile_tla_with_options(
        &out.source,
        &out.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap();
    assert_eq!(program.next.len(), 1);
    let tail = serde_json::to_value(program.next[0].steps.last().unwrap()).unwrap();
    let shared = matches!(tail["kind"].as_str(), Some("frame" | "call"))
        && tail["arguments"] == serde_json::json!([{"op":"bound","slot":1}]);
    let result = program
        .check(SafetyBounds {
            max_depth: 8,
            max_states: 16,
            max_work: 1_000_000,
            max_temporal_nodes: None,
        })
        .unwrap();
    (result, shared)
}

fn compare(step: &str, share: bool) {
    for invariant in ["q::inv", "broken"] {
        let roots = Options {
            init: "q::init".into(),
            step: step.into(),
            invariants: vec![invariant.into()],
        };
        let ordinary = translate_entry(PAIRS, &roots).unwrap();
        let linked = translate_entry_with_folds(PAIRS, &roots, FoldOperators::Apalache).unwrap();
        assert_eq!(ordinary.config, linked.config);
        let (before, original) = check(&ordinary);
        let (after, shared) = check(&linked);
        assert!(!original);
        assert_eq!(before.status, after.status);
        assert_eq!(before.reason, after.reason);
        assert_eq!(before.violation, after.violation);
        assert_eq!(before.states, after.states);
        assert_eq!(before.generated, after.generated);
        assert_eq!(before.depth, after.depth);
        if invariant == "broken" {
            assert_eq!(after.status, "invariant-violation");
            let witness = after.violation.unwrap();
            assert_eq!(witness.name, invariant);
            assert_eq!(witness.trace.len(), 2);
            let pair = |x: &str, y: &str| [Value::Int(x.into()), Value::Int(y.into())];
            assert_eq!(witness.trace[0].values, pair("0", "0"));
            assert_eq!(witness.trace[1].values, pair("2", "0"));
        } else {
            assert_eq!(after.status, "complete");
            assert_eq!((after.states, after.generated), (4, 25));
            assert!(after.violation.is_none());
        }
        assert_eq!(shared, share, "unexpected sharing of the second choice");
    }
}

#[test]
fn dependent_assignments_share_the_chosen_argument() {
    compare("q::step", true);
}

#[test]
fn a_guard_keeps_the_original_bindings() {
    compare("guarded", false);
}

#[test]
fn independent_values_keep_the_original_bindings() {
    compare("independent", false);
}

#[test]
fn a_single_value_keeps_the_original_binding() {
    compare("single", false);
}
