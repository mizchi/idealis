use rquint::{Options, translate_entry};
use serde_json::{Value, json};

const IR: &str = include_str!("fixtures/main-export.json");
const DOCUMENTED: &str = include_str!("fixtures/ReviewExportDocumented.json");
const ALIAS: &str = include_str!("fixtures/ReviewExportAlias.json");

fn profile(property: &str) -> Options {
    Options {
        invariants: vec![property.into()],
        ..Default::default()
    }
}

#[test]
fn the_main_reexports_its_imported_state_without_changing_the_checked_action() {
    check_two_states(IR);
}

fn check_two_states(ir: &str) {
    for (property, verdict) in [("good", "complete"), ("broken", "invariant-violation")] {
        let linked = translate_entry(ir, &profile(property)).unwrap();
        let r = idealis_core::compile_tla_with_options(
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
        assert_eq!((r.status.as_str(), r.states), (verdict, 2));
        if property == "broken" {
            assert_eq!(r.violation.unwrap().name, "broken");
        }
    }
}

#[test]
fn export_rows_need_the_declared_reexport_not_an_unrelated_module_or_edge() {
    for field in ["id", "protoName"] {
        let mut ir: Value = serde_json::from_str(IR).unwrap();
        for row in ir["table"].as_object_mut().unwrap().values_mut() {
            if row["importedFrom"]["kind"] == "export" {
                row["importedFrom"][field] = if field == "id" {
                    99999.into()
                } else {
                    "Elsewhere".into()
                };
            }
        }
        let error = translate_entry(&ir.to_string(), &profile("good")).unwrap_err();
        assert!(error.0.contains("inconsistent Quint binding"), "{error}");
    }
}

#[test]
fn documented_wildcard_exports_preserve_the_checked_actions() {
    check_two_states(DOCUMENTED);
}

#[test]
fn qualified_alias_and_wildcard_reexport_keep_both_spellings() {
    check_two_states(ALIAS);
}

fn main_declarations(ir: &mut Value) -> &mut Vec<Value> {
    let main = ir["main"].clone();
    ir["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["name"] == main)
        .unwrap()["declarations"]
        .as_array_mut()
        .unwrap()
}

fn refusal(ir: &Value, expected: &str) {
    let error = translate_entry(&ir.to_string(), &profile("good")).unwrap_err();
    assert!(error.0.contains(expected), "{error}");
}

#[test]
fn documented_export_identity_and_resolver_metadata_must_match() {
    let official: Value = serde_json::from_str(DOCUMENTED).unwrap();
    for (field, value) in [
        ("doc", json!(false)),
        ("defName", json!("begin")),
        ("qualifiedName", json!("Wheel")),
        ("fromSource", json!("./Wheel")),
    ] {
        let mut ir = official.clone();
        let export = main_declarations(&mut ir)
            .iter_mut()
            .find(|declaration| declaration["kind"] == "export")
            .unwrap();
        export[field] = value;
        refusal(&ir, "declaration export");
    }

    for (field, value) in [
        ("doc", json!("Different documentation")),
        ("protoName", json!("Elsewhere")),
        ("id", json!(99999)),
    ] {
        let mut ir = official.clone();
        let row = ir["table"]
            .as_object_mut()
            .unwrap()
            .values_mut()
            .find(|row| row["importedFrom"]["kind"] == "export" && row["name"] == "begin")
            .unwrap();
        row["importedFrom"][field] = value;
        refusal(&ir, "inconsistent Quint binding for begin");
    }
}

#[test]
fn qualified_alias_cannot_supply_a_missing_duplicate_or_masked_wildcard() {
    let mut official: Value = serde_json::from_str(ALIAS).unwrap();
    let declarations = main_declarations(&mut official);
    let wildcard = declarations
        .iter()
        .position(|decl| decl["kind"] == "import" && decl["defName"] == "*")
        .unwrap();
    let alias = declarations
        .iter()
        .position(|decl| decl["kind"] == "import" && decl["qualifiedName"] == "W")
        .unwrap();

    let mut missing = official.clone();
    main_declarations(&mut missing).remove(wildcard);
    refusal(&missing, "main reexport without preceding wildcard import");

    let mut wrong_source = official.clone();
    main_declarations(&mut wrong_source)[wildcard]["protoName"] = json!("OtherWheel");
    refusal(
        &wrong_source,
        "main reexport without preceding wildcard import",
    );

    let mut duplicate = official.clone();
    let declarations = main_declarations(&mut duplicate);
    let mut edge = declarations[wildcard].clone();
    edge["id"] = json!(99999);
    declarations.insert(wildcard, edge);
    refusal(&duplicate, "main reexport without a unique wildcard import");

    for before_wildcard in [false, true] {
        let mut masked = official.clone();
        let declarations = main_declarations(&mut masked);
        declarations[alias]["protoName"] = json!("OtherWheel");
        declarations[alias]["qualifiedName"] = json!("Wheel");
        if before_wildcard {
            declarations.swap(wildcard, alias);
        }
        refusal(&masked, "main reexport");
    }
}
