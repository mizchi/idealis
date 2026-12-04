use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const UNREACHABLE: &str = include_str!("fixtures/entry_instances/ReviewInstanceUnreachable.json");
const REACHABLE: &str = include_str!("fixtures/entry_instances/ReviewInstanceReachable.json");

fn profile(property: &str) -> Options {
    Options {
        invariants: vec![property.into()],
        ..Options::default()
    }
}

fn refusal(ir: &str, expected: &str) {
    let error = translate_entry(ir, &profile("safe")).unwrap_err();
    assert!(error.0.contains(expected), "{error}");
}

#[test]
fn unreachable_ordinary_import_keeps_the_main_instance_state_and_override() {
    for (property, expected) in [("safe", "complete"), ("broken", "invariant-violation")] {
        let linked = translate_entry(UNREACHABLE, &profile(property)).unwrap();
        let state = linked
            .source
            .lines()
            .find(|line| line.starts_with("VARIABLES "))
            .unwrap();
        assert!(state.ends_with("slot") && !state.contains(','), "{state}");
        let verdict = idealis_core::compile_tla_with_options(
            &linked.source,
            &linked.config,
            idealis_core::CompileOptions {
                irVersion: idealis_core::IrVersion::V2,
            },
        )
        .unwrap()
        .check(idealis_core::SafetyBounds {
            max_depth: 8,
            max_states: 16,
            max_work: 1000,
            max_temporal_nodes: None,
        })
        .unwrap();
        assert_eq!((verdict.status.as_str(), verdict.states), (expected, 1));
    }
}

#[test]
fn transitive_ordinary_imports_of_the_instantiated_prototype_still_refuse() {
    let expected = "another import or export of the instance prototype";
    refusal(REACHABLE, expected);

    let mut wildcard: Value = serde_json::from_str(REACHABLE).unwrap();
    let edge = wildcard["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["name"] == "Side")
        .unwrap()["declarations"][0]
        .as_object_mut()
        .unwrap();
    edge.remove("qualifiedName");
    edge.insert("defName".into(), json!("*"));
    refusal(&wildcard.to_string(), expected);
}

#[test]
fn instance_prototype_cannot_be_masked_by_a_foreign_alias() {
    let mut ir: Value = serde_json::from_str(REACHABLE).unwrap();
    let bridge = ir["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["name"] == "Bridge")
        .unwrap();
    bridge["declarations"][0]["qualifiedName"] = json!("Base");
    refusal(
        &ir.to_string(),
        "module Base may be masked by a foreign import",
    );
}

#[test]
fn ordinary_import_metadata_cannot_supply_an_instance_binding() {
    let mut ir: Value = serde_json::from_str(UNREACHABLE).unwrap();
    let side = ir["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["name"] == "Side")
        .unwrap()["declarations"][0]
        .clone();
    let row = ir["table"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .find(|row| row["name"] == "setup" && row["importedFrom"]["kind"] == "instance")
        .unwrap();
    row["importedFrom"] = side;
    refusal(&ir.to_string(), "inconsistent instance binding for setup");
}
