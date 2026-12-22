use idealis_core::{CompileOptions, IrVersion, SafetyBounds, Value as Checked};
use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const DIRECT: &str = include_str!("fixtures/entry_instances/SetOverride.json");

const LOCAL: &str = include_str!("fixtures/entry_instances/AliasRange.json");

fn entry(invariant: &str) -> Options {
    Options {
        init: "q::init".into(),
        step: "q::step".into(),
        invariants: vec![invariant.into()],
    }
}

fn explore(bundle: &str, invariant: &str) -> idealis_core::SafetyResult {
    let translation = translate_entry(bundle, &entry(invariant)).unwrap();
    idealis_core::compile_tla_with_options(
        &translation.source,
        &translation.config,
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
    .unwrap()
}

fn choices(bundle: &str, broken_name: &str) {
    let complete = explore(bundle, "q::inv");
    assert_eq!(complete.status, "complete");
    assert_eq!((complete.states, complete.generated), (3, 7));
    let broken = explore(bundle, "broken");
    assert_eq!(broken.status, "invariant-violation");
    let violation = broken.violation.unwrap();
    assert_eq!(violation.name, broken_name);
    let trace = violation.trace;
    assert_eq!(trace.len(), 2);
    assert_eq!(trace[0].values, [Checked::Int("0".into())]);
    assert_eq!(trace[1].values, [Checked::Int("2".into())]);
}

#[test]
fn set_override_reaches_exactly_the_two_choices_and_the_initial_state() {
    choices(DIRECT, "Proto_broken");
}

fn refuse(bundle: &Value, expected: &str) {
    let error = translate_entry(&bundle.to_string(), &entry("q::inv")).unwrap_err();
    assert!(error.0.contains(expected), "{error}");
}

#[test]
fn set_members_are_closed_distinct_occurrences_of_the_required_type() {
    let original: Value = serde_json::from_str(DIRECT).unwrap();
    for (case, reason) in [
        (0, "override type mismatch"),
        (1, "closed literal"),
        (2, "override ids"),
        (3, "override ids"),
        (4, "closed literal"),
        (5, "closed literal"),
        (6, "override ids"),
        (7, "closed literal"),
    ] {
        let mut bundle = original.clone();
        let pair = &mut bundle["modules"][1]["declarations"][0]["overrides"][0];
        let item = pair[1]["args"][0]["id"].clone();
        match case {
            0 => pair[1]["args"][0] = json!({"id":item,"kind":"bool","value":true}),
            1 => pair[1]["args"][0] = json!({"id":item,"kind":"name","name":"x"}),
            2 => pair[1]["args"][1]["id"] = item,
            3 => pair[1]["args"][0]["id"] = pair[0]["id"].clone(),
            4 => pair[1]["opcode"] = json!("List"),
            5 => pair[1]["args"][0]["args"] = json!([]),
            6 => pair[1]["args"][0]["id"] = pair[1]["id"].clone(),
            _ => pair[1]["args"][0] = json!({"id":item,"kind":"app","opcode":"Set","args":[]}),
        }
        let declaration = bundle["modules"][1]["declarations"][0].clone();
        for row in bundle["table"].as_object_mut().unwrap().values_mut() {
            if row["importedFrom"]["id"] == declaration["id"] {
                row["importedFrom"] = declaration.clone();
            }
        }
        refuse(&bundle, reason);
    }
}

#[test]
fn a_prototype_local_alias_keeps_choices_and_discards_duplicate_values() {
    choices(LOCAL, "Grid_broken");
}

#[test]
fn element_type_must_be_the_declared_local_scalar() {
    let original: Value = serde_json::from_str(LOCAL).unwrap();
    let alias = original["modules"][0]["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "const")
        .unwrap()["typeAnnotation"]["elem"]["id"]
        .to_string();
    let mut missing = original.clone();
    assert!(
        missing["table"]
            .as_object_mut()
            .unwrap()
            .remove(&alias)
            .is_some()
    );
    refuse(&missing, "inconsistent element alias");
    for (field, value) in [
        ("type", json!({"id":1,"kind":"bool"})),
        ("id", json!(555)),
        ("name", json!("Other")),
        ("depth", json!(1)),
        ("importedFrom", json!({})),
        ("hidden", json!(true)),
        ("namespaces", json!(["Elsewhere"])),
    ] {
        let mut bundle = original.clone();
        bundle["table"][&alias][field] = value;
        refuse(&bundle, "inconsistent element alias");
    }
}

#[test]
fn agreeing_records_cannot_hide_the_origin_or_scope_of_the_alias() {
    let original: Value = serde_json::from_str(LOCAL).unwrap();
    let declarations = original["modules"][0]["declarations"].as_array().unwrap();
    let elem = &declarations
        .iter()
        .find(|row| row["kind"] == "const")
        .unwrap()["typeAnnotation"]["elem"];
    let key = elem["id"].to_string();
    let alias = &original["table"][&key];
    let index = declarations.iter().position(|row| row == alias).unwrap();
    for (field, changed) in [
        ("name", json!("Another")),
        ("depth", json!(1)),
        ("hidden", json!(true)),
        ("importedFrom", json!({})),
        ("namespaces", json!(["Imported"])),
    ] {
        let mut ir = original.clone();
        let mut declaration = alias.clone();
        declaration[field] = changed;
        ir["modules"][0]["declarations"][index] = declaration.clone();
        ir["table"][&key] = declaration;
        refuse(&ir, "inconsistent element alias");
    }
}
