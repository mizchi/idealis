use idealis_core::{CompileOptions, CoreError, IrVersion, SafetyBounds, SafetyResult};
use rquint::{Options, Translation, translate, translate_entry};

fn check(property: &str) -> Result<SafetyResult, CoreError> {
    let linked = translate_entry(
        include_str!("fixtures/collection-ops.json"),
        &Options {
            invariants: vec![property.to_owned()],
            ..Default::default()
        },
    )
    .unwrap();
    check_translation(linked)
}

fn check_translation(linked: Translation) -> Result<SafetyResult, CoreError> {
    idealis_core::compile_tla_with_options(
        &linked.source,
        &linked.config,
        CompileOptions {
            irVersion: IrVersion::V2,
        },
    )
    .unwrap()
    .check(SafetyBounds {
        max_depth: 8,
        max_states: 10,
        max_work: 100_000,
        max_temporal_nodes: None,
    })
}

#[test]
fn collection_values_preserve_domains_order_and_boundaries() {
    for property in [
        "product",
        "nested",
        "repeatedKey",
        "interval",
        "positions",
        "segment",
        "update",
        "mapping",
        "mapUpdate",
        "mapInsert",
    ] {
        let result = check(property).unwrap();
        assert_eq!(
            (result.status.as_str(), result.states),
            ("complete", 2),
            "{property}"
        );
    }
    let violation = check("wrong").unwrap();
    assert_eq!(violation.status, "invariant-violation");
    assert_eq!(violation.depth, 1);
}

#[test]
fn setting_an_absent_map_key_is_an_evaluation_error() {
    let error = check("missingMapKey").unwrap_err();
    assert!(error.message.contains("non-existing key"), "{error}");
}

#[test]
fn range_end_reads_the_namespaced_state_variable() {
    let linked = translate(
        include_str!("fixtures/range-capture-flat.json"),
        &Options {
            invariants: vec!["aSafe".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let r = check_translation(linked).unwrap();
    assert_eq!(
        (r.status.as_str(), r.states, r.depth),
        ("invariant-violation", 1, 0)
    );
    assert_eq!(r.violation.unwrap().name, "aSafe");
}

#[test]
fn invalid_collection_bounds_do_not_succeed_as_empty_or_unchanged_values() {
    for (property, op) in [
        ("invalidSlice", "slice"),
        ("invalidUpdate", "replaceAt"),
        ("invalidRange", "range"),
    ] {
        let error = check(property).unwrap_err();
        assert!(
            error
                .message
                .contains(&format!("invalid Quint {op} bounds")),
            "{property}: {error:?}"
        );
    }
}

#[test]
fn products_with_fewer_than_two_factors_are_not_silently_coerced() {
    for property in ["oneFactor", "noFactors"] {
        let error = translate_entry(
            include_str!("fixtures/collection-ops.json"),
            &Options {
                invariants: vec![property.to_owned()],
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(
            error.0,
            "unsupported Quint construct: tuples requires at least two factors"
        );
    }
}
