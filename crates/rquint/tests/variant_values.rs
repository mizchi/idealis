use idealis_core::{CompileOptions, IrVersion, SafetyBounds, SafetyResult, Value};
use rquint::{Options, Translation, translate, translate_entry};

const ENTRY: &str = include_str!("fixtures/variants/entry.json");
const FLAT: &str = include_str!("fixtures/variants/flat.json");

fn check(translation: Translation, invariant: &str) -> SafetyResult {
    let program = idealis_core::compile_tla_with_options(
        &translation.source,
        &translation.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap_or_else(|error| panic!("{invariant}: compile: {}", error.message));
    program
        .check(SafetyBounds {
            max_depth: 8,
            max_states: 32,
            max_work: 100_000,
            max_temporal_nodes: None,
        })
        .unwrap_or_else(|error| panic!("{invariant}: check: {}", error.message))
}

fn entry_check(invariant: &str, init: &str, step: &str) -> SafetyResult {
    let translation = translate_entry(
        ENTRY,
        &Options {
            init: init.into(),
            step: step.into(),
            invariants: vec![invariant.into()],
        },
    )
    .unwrap_or_else(|error| panic!("{invariant}: translate: {error}"));
    check(translation, invariant)
}

fn assert_complete(result: SafetyResult) {
    assert_eq!((result.status.as_str(), result.states), ("complete", 3));
    assert!(result.violation.is_none());
}

fn assert_late_violation(result: SafetyResult) {
    assert_eq!(
        (result.status.as_str(), result.states),
        ("invariant-violation", 3)
    );
    let violation = result.violation.unwrap();
    assert_eq!(violation.name, "broken");
    assert_eq!(violation.trace.len(), 3);
    for (phase, state) in violation.trace.iter().enumerate() {
        assert!(state.values.contains(&Value::Int(phase.to_string())));
    }
}

#[test]
fn same_payload_type_control() {
    assert_complete(entry_check("controlSafe", "controlInit", "controlStep"));
    assert_late_violation(entry_check("broken", "controlInit", "controlStep"));
}

#[test]
fn unlike_payloads_in_a_two_constructor_set() {
    assert_complete(entry_check(
        "minimalMixedSafe",
        "controlInit",
        "controlStep",
    ));
}

#[test]
fn variant_set_state_and_later_counterexample() {
    assert_complete(entry_check("collectionSafe", "init", "step"));
    assert_late_violation(entry_check("broken", "init", "step"));
}

#[test]
fn nested_values_and_pattern_bindings() {
    assert_complete(entry_check("nestedSafe", "init", "step"));
}

#[test]
fn flat_translation_checks_the_same_values() {
    for invariant in ["collectionSafe", "nestedSafe", "broken"] {
        let translation = translate(
            FLAT,
            &Options {
                invariants: vec![invariant.into()],
                ..Options::default()
            },
        )
        .unwrap_or_else(|error| panic!("{invariant}: translate: {error}"));
        let result = check(translation, invariant);
        if invariant == "broken" {
            assert_late_violation(result);
        } else {
            assert_complete(result);
        }
    }
}

#[test]
fn flat_variant_bindings_avoid_lowered_global_names() {
    let translation = translate(
        include_str!("fixtures/variants/capture.json"),
        &Options {
            invariants: vec!["aSafe".into()],
            ..Options::default()
        },
    )
    .unwrap();
    assert_complete(check(translation.clone(), "aSafe"));
    assert!(!translation.source.contains("LET q_variant_1 =="));
    for name in ["q_variantKey_2", "q_variantKey_3"] {
        assert!(!translation.source.contains(&format!("CHOOSE {name} \\in")));
    }
}

#[test]
fn duplicate_variant_arms_use_the_first_match() {
    let entry = include_str!("fixtures/variants/arm-order-entry.json");
    let flat = include_str!("fixtures/variants/arm-order-flat.json");
    for invariant in ["selectionSafe", "broken"] {
        let options = Options {
            invariants: vec![invariant.into()],
            ..Options::default()
        };
        for translation in [translate_entry(entry, &options), translate(flat, &options)] {
            let result = check(translation.unwrap(), invariant);
            if invariant == "broken" {
                assert_late_violation(result);
            } else {
                assert_complete(result);
            }
        }
    }
}
