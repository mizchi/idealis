use idealis_core::{CompileOptions, IrVersion, SafetyBounds};
use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const PIECES: &str = include_str!("fixtures/named/Pieces.json");
const SINGLE: &str = include_str!("fixtures/named/OneName.json");
const LEAF: &str = include_str!("fixtures/named/SharedLeaf.json");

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
fn dependencies_resolve_at_the_source_without_exposing_siblings() {
    outcomes(SINGLE, "VARIABLES x", (3, 4), 2);
    let error = translate_entry(SINGLE, &options("hiddenOnly")).unwrap_err();
    assert_eq!(
        error.0,
        "definition hiddenOnly not found in the main module"
    );
}

#[test]
fn missing_and_ambiguous_selections_are_refused_before_emission() {
    for (spelling, reason) in [
        ("absent", "missing import of absent"),
        ("unused", "ambiguous Quint binding for unused"),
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
fn a_named_import_cannot_expose_a_stateful_leaf_value() {
    for spelling in ["hidden", "indirect"] {
        let mut ir: Value = serde_json::from_str(LEAF).unwrap();
        for module in &mut ir["modules"].as_array_mut().unwrap()[1..] {
            named(module)["defName"] = json!(spelling);
        }
        refuse(&ir, "from a stateful module");
    }
}
