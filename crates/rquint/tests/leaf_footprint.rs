use rquint::{Options, translate_entry};
use serde_json::Value;

const PURE: &str = include_str!("fixtures/leaf-footprint.json");
const DORMANT: &str = include_str!("fixtures/dormant-read.json");

fn opts(inv: &str) -> Options {
    Options {
        invariants: vec![inv.into()],
        ..Default::default()
    }
}

#[test]
fn a_qualified_library_without_contributed_state_keeps_only_its_selected_definitions() {
    for (inv, expected) in [("good", "complete"), ("bad", "invariant-violation")] {
        let out = translate_entry(PURE, &opts(inv)).unwrap();
        assert_eq!(
            out.source.lines().find(|s| s.starts_with("VARIABLES ")),
            Some("VARIABLES visible")
        );
        assert!(!out.source.contains("dormant"));
        let result = idealis_core::compile_tla_with_options(
            &out.source,
            &out.config,
            idealis_core::CompileOptions {
                irVersion: idealis_core::IrVersion::V2,
            },
        )
        .unwrap()
        .check(idealis_core::SafetyBounds {
            max_depth: 5,
            max_states: 10,
            max_work: 10_000,
            max_temporal_nodes: None,
        })
        .unwrap();
        assert_eq!((result.status.as_str(), result.states), (expected, 2));
    }
}

#[test]
fn an_unselected_main_definition_can_pull_state_into_the_flattened_module() {
    let error = translate_entry(DORMANT, &opts("safe")).unwrap_err();
    assert!(error.0.contains("declared variables"), "{error}");
}

#[test]
fn absent_lookup_in_a_dormant_body_is_not_evidence_of_statelessness() {
    let mut ir: Value = serde_json::from_str(PURE).unwrap();
    let dormant = ir["modules"][1]["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "dormant")
        .unwrap();
    let occurrence = dormant["expr"]["expr"]["id"].as_u64().unwrap().to_string();
    assert!(
        ir["table"]
            .as_object_mut()
            .unwrap()
            .remove(&occurrence)
            .is_some()
    );
    let error = translate_entry(&ir.to_string(), &opts("good")).unwrap_err();
    assert!(
        error.0.contains("missing Quint binding for Tools::bump"),
        "{error}"
    );
}
