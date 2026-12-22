use idealis_core::{CompileOptions, IrVersion, SafetyBounds};
use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const PIECES: &str = include_str!("fixtures/named/Pieces.json");
const SINGLE: &str = include_str!("fixtures/named/OneName.json");
const LEAF: &str = include_str!("fixtures/named/SharedLeaf.json");
const ROOT_READ: &str = include_str!("fixtures/named/DormantRoot.json");
const RELAY_READ: &str = include_str!("fixtures/named/DormantRelay.json");

fn options(invariant: &str) -> Options {
    Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec![invariant.into()],
    }
}

fn outcomes(bundle: &str, state: &str, counts: (usize, u64), steps: usize) {
    for invariant in ["q::inv", "broken"] {
        let out = translate_entry(bundle, &options(invariant)).unwrap();
        let variables = out
            .source
            .lines()
            .find(|line| line.starts_with("VARIABLES "));
        assert_eq!(variables, Some(state));
        let result = idealis_core::compile_tla_with_options(
            &out.source,
            &out.config,
            CompileOptions {
                irVersion: IrVersion::V2,
            },
        )
        .unwrap()
        .check(SafetyBounds {
            max_depth: 8,
            max_states: 16,
            max_work: 100_000,
            max_temporal_nodes: None,
        })
        .unwrap();
        if invariant == "broken" {
            assert_eq!(result.status, "invariant-violation");
            let counterexample = result.violation.unwrap();
            assert_eq!(counterexample.name, invariant);
            assert_eq!(counterexample.trace.len(), steps + 1);
        } else {
            assert_eq!(result.status, "complete");
            assert_eq!((result.states, result.generated), counts);
        }
    }
}

fn refuse(input: &Value, reason: &str) {
    let error = translate_entry(&input.to_string(), &options("q::inv")).unwrap_err();
    assert!(error.0.contains(reason), "{error}");
}

fn named(module: &mut Value) -> &mut Value {
    module["declarations"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["kind"] == "import" && d.get("defName").is_some())
        .unwrap()
}

#[test]
fn imported_constructors_and_their_match_share_a_type() {
    outcomes(PIECES, "VARIABLES s", (4, 5), 2);
}

#[test]
fn a_private_dependency_and_a_same_named_caller_definition_stay_distinct() {
    outcomes(SINGLE, "VARIABLES x", (3, 4), 2);
    let error = translate_entry(SINGLE, &options("hiddenOnly")).unwrap_err();
    assert_eq!(
        error.0,
        "definition hiddenOnly not found in the main module"
    );
}

#[test]
fn a_named_import_keeps_wildcard_dependencies_private_across_shared_paths() {
    fn wildcard(id: u64, module: &str) -> Value {
        json!({"kind": "import", "id": id, "protoName": module, "defName": "*"})
    }

    let mut ir: Value = serde_json::from_str(SINGLE).unwrap();
    let math = ir["modules"][0]["declarations"].as_array_mut().unwrap();
    let position = math.iter().position(|d| d["name"] == "limit").unwrap();
    let limit = math.remove(position);
    let advance = math.iter().find(|d| d["name"] == "advance").unwrap();
    let call = advance["expr"]["expr"]["id"].to_string();
    math.insert(1, wildcard(901, "Helpers"));
    let arg = limit["expr"]["expr"]["args"][0]["id"].to_string();
    ir["table"][&arg]
        .as_object_mut()
        .unwrap()
        .remove("shadowing");
    ir["table"][&call]["importedFrom"] = wildcard(901, "Helpers");
    ir["table"][&call]["hidden"] = json!(true);
    ir["modules"].as_array_mut().unwrap().insert(
        0,
        json!({"id": 900, "name": "Helpers", "declarations": [limit]}),
    );
    outcomes(&ir.to_string(), "VARIABLES x", (3, 4), 2);

    let modules = ir["modules"].as_array_mut().unwrap();
    modules[2]["declarations"]
        .as_array_mut()
        .unwrap()
        .insert(1, wildcard(904, "Relay"));
    modules.insert(
        1,
        json!({"id": 903, "name": "Relay", "declarations": [wildcard(902, "Helpers")]}),
    );
    outcomes(&ir.to_string(), "VARIABLES x", (3, 4), 2);
    ir["modules"][3]["declarations"]
        .as_array_mut()
        .unwrap()
        .swap(1, 2);
    outcomes(&ir.to_string(), "VARIABLES x", (3, 4), 2);
}

#[test]
fn missing_and_ambiguous_selections_are_refused_before_emission() {
    for (spelling, reason) in [
        ("absent", "missing import of absent"),
        ("limit", "ambiguous Quint binding for limit"),
    ] {
        let mut ir: Value = serde_json::from_str(SINGLE).unwrap();
        named(&mut ir["modules"][1])["defName"] = json!(spelling);
        refuse(&ir, reason);
    }
}

#[test]
fn a_binding_has_to_match_the_import_and_the_unqualified_name() {
    for (path, other) in [
        ("/importedFrom/defName", json!("limit")),
        ("/importedFrom/id", json!(999)),
        ("/name", json!("limit")),
        ("/id", json!(987)),
        ("/namespaces", json!(["Math"])),
    ] {
        let mut ir: Value = serde_json::from_str(SINGLE).unwrap();
        let row = ir["table"]
            .as_object_mut()
            .unwrap()
            .values_mut()
            .find(|row| row["importedFrom"]["defName"] == "advance")
            .unwrap();
        if path == "/namespaces" {
            row["namespaces"] = other;
        } else {
            *row.pointer_mut(path).unwrap() = other;
        }
        refuse(&ir, "inconsistent Quint binding");
    }
}

#[test]
fn repeated_selection_uses_the_last_header_for_each_declaration() {
    for wildcard_first in [true, false] {
        let mut ir: Value = serde_json::from_str(PIECES).unwrap();
        let wildcard = json!({"kind": "import", "id": 999, "protoName": "Shapes", "defName": "*"});
        let declarations = ir["modules"][1]["declarations"].as_array_mut().unwrap();
        let end = declarations.partition_point(|d| d["kind"] == "import");
        declarations.insert(if wildcard_first { 0 } else { end }, wildcard.clone());
        let mut with_wildcard = ir.clone();
        for row in with_wildcard["table"].as_object_mut().unwrap().values_mut() {
            if row["importedFrom"]["protoName"] == "Shapes" {
                row["importedFrom"] = wildcard.clone();
            }
        }
        let (valid, stale) = if wildcard_first {
            (ir, with_wildcard)
        } else {
            (with_wildcard, ir)
        };
        outcomes(&valid.to_string(), "VARIABLES s", (4, 5), 2);
        refuse(&stale, "inconsistent Quint binding");
    }
}

#[test]
fn a_direct_named_import_cannot_expose_state() {
    for spelling in ["hidden", "indirect"] {
        let mut ir: Value = serde_json::from_str(LEAF).unwrap();
        let main = &mut ir["modules"][2];
        main["declarations"]
            .as_array_mut()
            .unwrap()
            .retain(|d| d["protoName"] != "Relay");
        named(main)["defName"] = json!(spelling);
        refuse(&ir, "from a stateful module");
    }
}

#[test]
fn a_stateful_named_import_is_refused_in_a_dependency() {
    let mut ir: Value = serde_json::from_str(LEAF).unwrap();
    ir["modules"][2]["declarations"]
        .as_array_mut()
        .unwrap()
        .retain(|d| d["defName"] != "Count");
    named(&mut ir["modules"][1])["defName"] = json!("indirect");
    refuse(&ir, "from a stateful module");
}

#[test]
fn a_type_next_to_a_qualified_leaf_adds_no_hidden_state() {
    outcomes(LEAF, "VARIABLES visible", (2, 3), 1);
}

#[test]
fn unselected_definitions_in_the_root_and_relay_cannot_hide_state_reads() {
    for input in [ROOT_READ, RELAY_READ] {
        let ir: Value = serde_json::from_str(input).unwrap();
        refuse(&ir, "declared variables");
    }
}

#[test]
fn a_missing_binding_in_an_unselected_relay_definition_is_an_error() {
    let mut ir: Value = serde_json::from_str(RELAY_READ).unwrap();
    let skipped = ir["modules"][1]["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|decl| decl["name"] == "skipped")
        .unwrap();
    let key = skipped["expr"]["id"].to_string();
    assert!(ir["table"].as_object_mut().unwrap().remove(&key).is_some());
    refuse(&ir, "missing Quint binding");
}

#[test]
fn another_modules_qualified_import_cannot_cover_a_local_type_import() {
    let mut ir: Value = serde_json::from_str(LEAF).unwrap();
    let main = ir["modules"][2]["declarations"].as_array_mut().unwrap();
    let count = main.len();
    main.retain(|declaration| {
        declaration["qualifiedName"] != "Tools"
            && declaration["name"] != "safe"
            && declaration["name"] != "q::inv"
    });
    assert_eq!(main.len() + 3, count);
    let error = translate_entry(&ir.to_string(), &options("broken")).unwrap_err();
    assert!(
        error.0.contains("omitted import of stateful module"),
        "{error}"
    );
}
