use rquint::{Options, Translation, translate_entry};
use serde_json::{Value, json};

const TRANSITIVE: &str = include_str!("fixtures/wildcards/transitive.json");
const SHARED: &str = include_str!("fixtures/wildcards/shared.json");
const VISIBILITY: &str = include_str!("fixtures/wildcards/visibility.json");
const DISTINCT: &str = include_str!("fixtures/wildcards/distinct.json");
const ORDER: &str = include_str!("fixtures/wildcards/order.json");
const ALIAS_DIAMOND: &str = include_str!("fixtures/wildcards/alias-diamond.json");
const ALIAS_DIAMOND_SEPARATE: &str = include_str!("fixtures/wildcards/alias-diamond-separate.json");
const ENTRY_NAME_COLLISION: &str = include_str!("fixtures/wildcards/entry-name-collision.json");

fn options(init: &str, step: &str, invariant: &str) -> Options {
    Options {
        init: init.into(),
        step: step.into(),
        invariants: vec![invariant.into()],
    }
}

fn check(out: Translation) -> Result<idealis_core::SafetyResult, idealis_core::CoreError> {
    idealis_core::compile_tla_with_options(
        &out.source,
        &out.config,
        idealis_core::CompileOptions {
            irVersion: idealis_core::IrVersion::V2,
        },
    )
    .unwrap()
    .check(idealis_core::SafetyBounds {
        max_depth: 8,
        max_states: 32,
        max_work: 100_000,
        max_temporal_nodes: None,
    })
}

fn assert_complete(out: Translation, states: usize) {
    let result = check(out).unwrap();
    assert_eq!(result.status, "complete");
    assert_eq!(result.states, states);
}

fn main_declarations(ir: &mut Value) -> &mut Vec<Value> {
    ir["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["name"] == "Main")
        .unwrap()["declarations"]
        .as_array_mut()
        .unwrap()
}

#[test]
fn transitive_dependencies_link_from_direct_and_compiled_command_roots() {
    for selected in [
        options("start", "advance", "good"),
        options("q::init", "q::step", "q::inv"),
    ] {
        let out = translate_entry(TRANSITIVE, &selected).unwrap();
        assert!(out.source.lines().any(|line| line == "VARIABLES x, spare"));
        assert_complete(out, 2);
    }

    let out = translate_entry(TRANSITIVE, &options("start", "advance", "bad")).unwrap();
    assert_eq!(check(out).unwrap().status, "invariant-violation");
    let error = translate_entry(TRANSITIVE, &options("start", "advance", "safe")).unwrap_err();
    assert!(error.0.contains("definition safe not found"));
}

#[test]
fn wildcard_reimports_share_state_and_dependencies_in_a_diamond() {
    let out = translate_entry(SHARED, &options("init", "step", "safe")).unwrap();
    assert!(out.source.lines().any(|line| line == "VARIABLES x"));
    assert_eq!(
        out.source
            .lines()
            .filter(|line| line.starts_with("setTo("))
            .count(),
        1
    );
    assert_complete(out, 2);
    let out = translate_entry(SHARED, &options("init", "step", "broken")).unwrap();
    assert_eq!(check(out).unwrap().status, "invariant-violation");
}

#[test]
fn the_same_qualified_alias_under_wildcards_shares_state() {
    let out = translate_entry(ALIAS_DIAMOND, &options("init", "step", "shared")).unwrap();
    assert!(out.source.lines().any(|line| line == "VARIABLES View_x"));
    assert_complete(out, 2);

    let out = translate_entry(ALIAS_DIAMOND, &options("init", "step", "broken")).unwrap();
    let result = check(out).unwrap();
    assert_eq!(
        (result.status.as_str(), result.states),
        ("invariant-violation", 2)
    );
}

#[test]
fn the_same_alias_under_a_different_qualification_keeps_its_own_state() {
    let out =
        translate_entry(ALIAS_DIAMOND_SEPARATE, &options("init", "step", "separate")).unwrap();
    assert!(
        out.source
            .lines()
            .any(|line| line == "VARIABLES View_x, Other_View_x")
    );
    let error = check(out).unwrap_err();
    assert!(error.message.starts_with("Incomplete safety state"));
    assert!(error.message.ends_with("unassigned: Other_View_x"));
}

#[test]
fn generated_init_avoids_a_transitive_wildcard_definition_reached_later() {
    let out = translate_entry(
        ENTRY_NAME_COLLISION,
        &options("q::init", "q::step", "q::inv"),
    )
    .unwrap();
    assert!(out.source.lines().any(|line| line == "qentry0 == 1"));
    assert!(out.source.lines().any(|line| line == "qentry1 == init"));
    assert_complete(out, 2);

    let out = translate_entry(
        ENTRY_NAME_COLLISION,
        &options("q::init", "q::step", "initialOnly"),
    )
    .unwrap();
    let result = check(out).unwrap();
    assert_eq!(
        (result.status.as_str(), result.states),
        ("invariant-violation", 2)
    );
}

#[test]
fn wildcard_dependencies_under_qualified_copies_have_separate_state() {
    let out = translate_entry(DISTINCT, &options("init", "step", "safe")).unwrap();
    assert!(
        out.source
            .lines()
            .any(|line| line == "VARIABLES x, Other_x")
    );
    assert_eq!(
        check(out).unwrap_err().message,
        "Incomplete safety state in action q_entryInit0; unassigned: Other_x"
    );
}

#[test]
fn unreached_wildcard_variables_are_still_part_of_initial_state() {
    let out = translate_entry(VISIBILITY, &options("init", "setX", "safe")).unwrap();
    assert!(out.source.lines().any(|line| line == "VARIABLES x, spare"));
    assert_eq!(
        check(out).unwrap_err().message,
        "Incomplete safety state in action q_entryInit0; unassigned: spare"
    );
    let out = translate_entry(VISIBILITY, &options("setAll", "setAll", "safe")).unwrap();
    assert_complete(out, 1);
}

#[test]
fn wildcard_alias_chains_follow_declaration_order() {
    let selected = options("init", "step", "safe");
    assert_complete(translate_entry(ORDER, &selected).unwrap(), 1);

    let mut ir: Value = serde_json::from_str(ORDER).unwrap();
    main_declarations(&mut ir).swap(1, 2);
    let error = translate_entry(&ir.to_string(), &selected).unwrap_err();
    assert!(error.0.contains("inconsistent Quint binding for amount"));
}

#[test]
fn reached_wildcard_rows_must_match_the_resolved_binding() {
    let selected = options("init", "step", "broken");
    let mut ir: Value = serde_json::from_str(SHARED).unwrap();
    let declarations = main_declarations(&mut ir);
    let occurrence = declarations
        .iter()
        .find(|declaration| declaration["name"] == "broken")
        .unwrap()["expr"]["args"][0]["id"]
        .to_string();
    let prior_import = declarations
        .iter()
        .find(|declaration| declaration["protoName"] == "Cell")
        .unwrap()
        .clone();
    let foreign_import = ir["modules"][1]["declarations"][0].clone();
    let mut mismatched_header = ir["table"][&occurrence]["importedFrom"].clone();
    mismatched_header["fromSource"] = json!("unrelated");
    for (field, change) in [
        ("id", ir["modules"][0]["declarations"][0]["id"].clone()),
        ("kind", json!("var")),
        ("depth", json!(1)),
        ("hidden", json!(false)),
        ("namespaces", json!(["Cell"])),
        ("importedFrom", prior_import),
        ("importedFrom", foreign_import),
        ("importedFrom", mismatched_header),
    ] {
        let mut corrupt = ir.clone();
        corrupt["table"][&occurrence][field] = change;
        let error = translate_entry(&corrupt.to_string(), &selected).unwrap_err();
        assert!(
            error.0.contains("inconsistent Quint binding for current"),
            "{field}: {error}"
        );
    }

    let first = ir["modules"][1]["declarations"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|declaration| declaration["name"] == "first")
        .unwrap();
    first["name"] = json!("second");
    let error = translate_entry(&ir.to_string(), &selected).unwrap_err();
    assert!(error.0.contains("ambiguous Quint binding for second"));
}
