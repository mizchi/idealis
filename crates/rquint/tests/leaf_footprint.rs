use rquint::{Options, translate_entry};
use serde_json::Value;

const PURE: &str = include_str!("fixtures/leaf-footprint.json");
const DORMANT: &str = include_str!("fixtures/dormant-read.json");
const NAME_COLLISION: &str = include_str!("fixtures/footprint-name-collision.json");

fn opts(inv: &str) -> Options {
    Options {
        invariants: vec![inv.into()],
        ..Default::default()
    }
}

#[test]
fn a_qualified_library_without_contributed_state_keeps_only_its_selected_definitions() {
    for (ir, inv, expected) in [
        (PURE, "good", "complete"),
        (PURE, "bad", "invariant-violation"),
        (NAME_COLLISION, "good", "complete"),
    ] {
        let out = translate_entry(ir, &opts(inv)).unwrap();
        assert_eq!(
            out.source.lines().find(|s| s.starts_with("VARIABLES ")),
            Some("VARIABLES visible")
        );
        assert!(!out.source.contains("dormant"));
        assert!(
            out.source
                .lines()
                .any(|line| line.starts_with("Tools_bump("))
        );
        assert!(
            !out.source
                .lines()
                .any(|line| line.starts_with("Tools_bump =="))
        );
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
fn selecting_a_definition_still_reserves_its_emitted_name() {
    let error = translate_entry(NAME_COLLISION, &opts("Tools_bump")).unwrap_err();
    assert!(error.0.contains("collide as Tools_bump"), "{error}");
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

#[test]
fn dormant_bodies_still_validate_import_provenance_and_supported_expressions() {
    let mut ir: Value = serde_json::from_str(NAME_COLLISION).unwrap();
    let definitions = ir["modules"][1]["declarations"].as_array().unwrap();
    let index = definitions
        .iter()
        .position(|d| d["name"] == "Tools_bump")
        .unwrap();
    let occurrence = definitions[index]["expr"]["id"]
        .as_u64()
        .unwrap()
        .to_string();
    let mut bad_import = ir.clone();
    bad_import["table"][&occurrence]["importedFrom"]["qualifiedName"] = "Other".into();
    let error = translate_entry(&bad_import.to_string(), &opts("good")).unwrap_err();
    assert!(
        error
            .0
            .contains("inconsistent Quint binding for Tools::bump"),
        "{error}"
    );

    ir["modules"][1]["declarations"][index]["expr"]["kind"] = "unsupported".into();
    let error = translate_entry(&ir.to_string(), &opts("good")).unwrap_err();
    assert!(error.0.contains("expression unsupported"), "{error}");
}
